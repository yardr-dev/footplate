//! A person's own Lines view (design footplate-0xz4, section 3): the `draw`
//! of their JavaScript file says what stands in the pane, and this paints it
//! and answers each lines-v1 request as a view does (docs/line-views.md).
//! `draw` gets the pane in points, whether the look is dark, the seconds since
//! the view opened and the request's data, and returns rects, sprites made of
//! letters and labels. The camera is applied here, so `draw` never hears of
//! it.
//!
//! The engine is QuickJS inside rquickjs. It is given no module loader, no
//! `std` or `os` module and no timers, so a script reaches nothing but what it
//! is handed. It is still an engine in C that reads a file somebody wrote, so
//! it is made only from a [`Held`], which says that the process is in a cage.
//!
//! `footplate --view-draw` is that process ([`dispatch`]). Anybody can type the
//! flag, so it does not trust whoever started it: it gets its `Held` from
//! [`hold`] alone, before it reads a byte, and ends with an error where it is
//! not held. No variable and no other flag changes that, in a debug build
//! either. The host's side is `plugins::launch_draw`, which nothing in the
//! window calls yet; `--view-draw-proof` runs it for the proofs
//! (scripts/test-view-cage-mac.py, scripts/proof-view-linux.sh).

use crate::plugins;
use crate::theme::{Look, Palette};
use crate::window::renderer::Screen;
use gpui::WindowAppearance;
use rquickjs::context::EvalOptions;
use rquickjs::{Array, Coerced, Context, Ctx, Exception, Function, Object, Runtime, Value};
use serde_json::{Value as Json, json};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    ffi::OsStr,
    fs::File,
    io::{self, BufRead, Read, Write},
    os::fd::AsFd,
    rc::Rc,
    time::{Duration, Instant},
};

/// What the file's own evaluation, or one call of `draw`, may take. The
/// engine's interrupt handler holds it to that between its own steps alone,
/// so one long built-in, or code that goes on after a promise caught the
/// interruption, can run past it: the window's 15 s stand behind.
const TURN: Duration = Duration::from_secs(1);
/// What the pane says after the engine's `interrupted`.
const LATE: &str = " (a call may take 1 s)";
/// What the engine may hold: its built-ins and the script's values.
const MEMORY: usize = 64 * 1024 * 1024;
/// The most shapes one picture is painted from. A list that ran away would
/// otherwise be painted until the host gave the view up, with no word why.
const MAX_SHAPES: usize = 65_536;
/// The bounds the window holds a reply to (`read_header`).
const MAX_ENTRIES: usize = 8192;
const MAX_HEADER: usize = 1024 * 1024;
const MAX_NAME: usize = 1024;
const MAX_ERROR: usize = 1024;
const MAX_COORD: f64 = 1e6;

/// The most of one line that is read: the window sends less (`write_request`).
const MAX_LINE: u64 = 8 * 1024 * 1024;

/// The child that draws, and what the proofs start in its place: the host.
pub(crate) const DRAW: &str = "--view-draw";
const PROOF: &str = "--view-draw-proof";

/// The file's name in an error. The window knows the real one.
const NAME: &str = "view.js";

/// Says that this process is in a cage. The engine is made from nothing else,
/// and the field is private, so only this module can say so. In a program
/// only [`hold`] does.
pub(crate) struct Held(());

/// Puts this process in its cage: whoever started it, it can open, reach and
/// start nothing from here on.
#[cfg(target_os = "macos")]
fn hold() -> plugins::Result<Held> {
    crate::view_cage::hold()?;
    Ok(Held(()))
}

/// Makes sure that this process is in the cage bubblewrap builds
/// (`plugins::linux::draw_command`), which holds it from outside.
#[cfg(target_os = "linux")]
fn hold() -> plugins::Result<Held> {
    let list = |dir: &str| {
        std::fs::read_dir(dir)?
            .map(|item| Ok(item?.file_name().to_string_lossy().into_owned()))
            .collect()
    };
    look(&interfaces()?, list)?;
    Ok(Held(()))
}

/// The network interfaces this process has, asked of the kernel and not read
/// from a file, which whoever started it could have put there.
#[cfg(target_os = "linux")]
fn interfaces() -> io::Result<Vec<String>> {
    // SAFETY: the list ends at an entry of zeros, each name before it is a C
    // string, and the list is freed once, after the names are copied.
    unsafe {
        let list = libc::if_nameindex();
        if list.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut names = vec![];
        let mut at = list;
        while (*at).if_index != 0 && !(*at).if_name.is_null() {
            let name = std::ffi::CStr::from_ptr((*at).if_name);
            names.push(name.to_string_lossy().into_owned());
            at = at.add(1);
        }
        libc::if_freenameindex(list);
        Ok(names)
    }
}

/// Whether a place is the cage: no interface but `lo`, and nothing at `/` but
/// what the bubblewrap call puts there. What cannot be listed is not it.
#[cfg(any(target_os = "linux", test))]
fn look(
    interfaces: &[String],
    list: impl Fn(&str) -> io::Result<Vec<String>>,
) -> Result<(), String> {
    const ROOT: [&str; 8] = ["dev", "home", "lib", "lib64", "proc", "tmp", "usr", "view"];
    let refused = |what: String| Err(format!("Not in a cage: {what}."));
    if interfaces != ["lo"] {
        return refused(format!("the network interfaces are {interfaces:?}"));
    }
    let list = |dir| list(dir).map_err(|why| format!("Not in a cage: cannot list {dir}: {why}."));
    if let Some(name) = list("/")?
        .iter()
        .find(|name| !ROOT.contains(&name.as_str()))
    {
        return refused(format!("/ has {name:?}"));
    }
    if list("/home")? != ["view"] || !list("/home/view")?.is_empty() {
        return refused("/home has more than an empty view".into());
    }
    Ok(())
}

/// Runs the program as the child, or as the host for the proofs, where its
/// first argument asks for either, and then ends it. It must come before any
/// thread starts.
pub(crate) fn dispatch() {
    let mut args = std::env::args_os().skip(1);
    let flag = args.next();
    let ended = if flag.as_deref() == Some(OsStr::new(DRAW)) {
        child()
    } else {
        // Every other start may launch the child later, from this same file.
        plugins::note_program();
        if flag.as_deref() != Some(OsStr::new(PROOF)) {
            return;
        }
        match (args.next(), args.next()) {
            (Some(file), None) => proof(&file),
            _ => Err("Expected the script's file.".into()),
        }
    };
    if let Err(why) = ended {
        eprintln!("footplate: {why}");
        std::process::exit(1);
    }
    std::process::exit(0);
}

fn child() -> plugins::Result<()> {
    let held = hold()?;
    serve(held, &mut io::stdin().lock(), &mut io::stdout().lock())
}

/// Reads the script, a JSON string on a line of its own, then answers each
/// request after it until the input ends.
fn serve(held: Held, input: &mut impl BufRead, out: &mut impl Write) -> plugins::Result<()> {
    let mut line = vec![];
    if !next(input, &mut line)? {
        return Ok(());
    }
    let source: String =
        serde_json::from_slice(&line).map_err(|_| "The first line is not a script.")?;
    let mut view = View::new(held, NAME, &source, Box::new(Instant::now))?;
    while next(input, &mut line)? {
        view.answer(&line, out)?;
    }
    Ok(())
}

/// Reads one line, or says that there is none left. One cut short, by its
/// length or by the end of the input, is an error.
fn next(input: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<bool> {
    line.clear();
    input.take(MAX_LINE).read_until(b'\n', line)?;
    match line.last() {
        None => Ok(false),
        Some(b'\n') => Ok(true),
        Some(_) => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// The host as the window will be it, for the proofs: starts the child for the
/// script in `file`, passes this process's input on as the requests, and
/// writes the answers out.
fn proof(file: &OsStr) -> plugins::Result<()> {
    let script = Json::from(std::fs::read_to_string(file)?);
    let mut view = plugins::launch_draw()?;
    let mut requests = view.child.stdin.take().unwrap();
    let mut answers = view.child.stdout.take().unwrap();
    // A child that ends early breaks this pipe. How it ended says why.
    std::thread::spawn(move || {
        writeln!(requests, "{script}")?;
        io::copy(&mut io::stdin(), &mut requests)
    });
    // Not through `io::stdout`, which would keep the end of a frame until a
    // line of it is whole.
    let mut out = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    io::copy(&mut answers, &mut out)?;
    let exit = view.child.wait()?;
    if !exit.success() {
        return Err(format!("The view stopped with {exit}.").into());
    }
    Ok(())
}

/// Where the time `draw` is told comes from, so that no test waits for it.
pub(crate) type Clock = Box<dyn Fn() -> Instant>;

/// A person's file, started.
pub(crate) struct View {
    name: String,
    context: Context,
    /// When the engine's interrupt handler stops what runs, and whether it
    /// has in this turn.
    deadline: Rc<Cell<Option<Instant>>>,
    late: Rc<Cell<bool>>,
    /// Why the file never started. Every reply says it.
    broken: Option<String>,
    /// The last data sent, which a request without any stands for.
    data: Option<Data>,
    clock: Clock,
    opened: Instant,
}

/// A request's data as the script gets it, and the beads in it: a shape stands
/// for a bead only where it names one of these, as the window checks.
struct Data {
    json: String,
    beads: HashSet<String>,
}

impl Data {
    fn new(data: &Json) -> Data {
        fn list<'a>(of: &'a Json, key: &str) -> impl Iterator<Item = &'a Json> {
            of[key].as_array().into_iter().flatten()
        }
        let beads = list(data, "depots")
            .flat_map(|depot| list(depot, "flows"))
            .flat_map(|flow| {
                list(flow, "stages")
                    .flat_map(|stage| list(stage, "beads"))
                    .chain(list(flow, "landings"))
            })
            .filter_map(|bead| bead["bead"].as_str().map(str::to_string))
            .collect();
        Data {
            json: data.to_string(),
            beads,
        }
    }
}

/// A lines-v1 request, as far as a picture takes it.
#[derive(serde::Deserialize)]
struct Asked {
    api: String,
    id: u64,
    screen: [f32; 3],
    camera: [f32; 3],
    dark: bool,
    #[serde(default)]
    data: Json,
}

/// Why a turn of the engine has no answer.
enum Fault {
    /// What `draw` returned is no picture: words without the file's name.
    Wrong(String),
    /// The engine's error. What the script threw waits in the context.
    Engine(rquickjs::Error),
}

impl From<rquickjs::Error> for Fault {
    fn from(error: rquickjs::Error) -> Fault {
        Fault::Engine(error)
    }
}

fn wrong(what: impl Into<String>) -> Fault {
    Fault::Wrong(what.into())
}

impl View {
    /// Starts `source`, the text of the file `name`, under the limits. A file
    /// that does not start says why in every reply; `Err` is an engine that
    /// could not be made.
    pub(crate) fn new(_held: Held, name: &str, source: &str, clock: Clock) -> io::Result<View> {
        let deadline: Rc<Cell<Option<Instant>>> = Rc::default();
        let late: Rc<Cell<bool>> = Rc::default();
        let runtime = Runtime::new().map_err(io::Error::other)?;
        runtime.set_memory_limit(MEMORY);
        let (until, struck) = (deadline.clone(), late.clone());
        runtime.set_interrupt_handler(Some(Box::new(move || {
            let over = until.get().is_some_and(|at| Instant::now() >= at);
            struck.set(struck.get() || over);
            over
        })));
        let mut view = View {
            name: name.to_string(),
            context: Context::full(&runtime).map_err(io::Error::other)?,
            deadline,
            late,
            broken: None,
            data: None,
            opened: clock(),
            clock,
        };
        view.broken = view.turn(|ctx| load(ctx, name, source)).err();
        Ok(view)
    }

    /// Answers one request line: a header and, where nothing went wrong, the
    /// frame's pixels. `Err` is a line that is no request, or a pipe that
    /// broke.
    pub(crate) fn answer(&mut self, line: &[u8], out: &mut impl Write) -> io::Result<()> {
        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        let asked: Asked = serde_json::from_slice(line).map_err(|_| invalid())?;
        let [w, h, k] = asked.screen;
        let screen = Screen { w, h, k };
        let size = screen.pixels().ok_or_else(invalid)?;
        if asked.api != "lines-v1" {
            return Err(invalid());
        }
        if !asked.data.is_null() {
            self.data = Some(Data::new(&asked.data));
        }
        let data = self.data.as_ref().ok_or_else(invalid)?;
        let mut picture = Picture::new(screen, size, asked.camera, asked.dark);
        let drawn = match &self.broken {
            Some(why) => Err(why.clone()),
            None => self.draw(&mut picture, data, asked.dark),
        };
        // A `motion` rectangle counts among the entries too.
        let mut drawn = drawn.and_then(|fps| {
            if picture.wagons.len() + picture.stations.len() < MAX_ENTRIES {
                return Ok(fps);
            }
            let most = MAX_ENTRIES - 1;
            Err(format!("{}: more than {most} wagons and labels", self.name))
        });
        let mut header = picture.header(asked.id, &drawn);
        if header.len() > MAX_HEADER {
            let name = &self.name;
            drawn = Err(format!(
                "{name}: the names of the wagons and labels are over 1 MiB"
            ));
            header = picture.header(asked.id, &drawn);
        }
        out.write_all(&(header.len() as u32).to_le_bytes())?;
        out.write_all(&header)?;
        if drawn.is_ok() {
            out.write_all(&picture.pixels)?;
        }
        out.flush()
    }

    /// Calls `draw` and paints what it returns. Answers the frames a second it
    /// asks for.
    fn draw(&self, picture: &mut Picture, data: &Data, dark: bool) -> Result<f64, String> {
        let time = (self.clock)()
            .saturating_duration_since(self.opened)
            .as_secs_f64();
        self.turn(|ctx| {
            let told = Object::new(ctx.clone())?;
            told.set("screen", picture.pane.to_vec())?;
            told.set("dark", dark)?;
            told.set("time", time)?;
            told.set("data", ctx.json_parse(data.json.as_str())?)?;
            let draw = draw_of(ctx)?.ok_or_else(|| wrong(NO_DRAW))?;
            let drawn: Value = draw.call((told,))?;
            picture.read(&drawn, &data.beads)
        })
    }

    /// Runs `turn` in the engine under the time limit, then the promise jobs it
    /// left, which would otherwise pile up. `Err` is what went wrong, in words
    /// for the pane.
    fn turn<T>(&self, turn: impl FnOnce(&Ctx) -> Result<T, Fault>) -> Result<T, String> {
        let name = &self.name;
        self.late.set(false);
        self.deadline.set(Some(Instant::now() + TURN));
        let done = self.context.with(|ctx| {
            let done = turn(&ctx).map_err(|fault| match fault {
                Fault::Wrong(what) => format!("{name}: {what}"),
                Fault::Engine(rquickjs::Error::Exception) => thrown(name, &ctx.catch()),
                Fault::Engine(error) => format!("{name}: {error}"),
            })?;
            match ctx.drain_jobs() {
                Ok(()) => Ok(done),
                Err(job) => Err(match job.into_value(&ctx) {
                    Ok(value) => thrown(name, &value),
                    Err(error) => format!("{name}: {error}"),
                }),
            }
        });
        self.deadline.set(None);
        // A `new Promise` makes a rejection of the interruption, and what
        // stands after it runs on: the turn was too long all the same.
        if self.late.get() && !done.as_ref().is_err_and(|why| why.ends_with(LATE)) {
            return Err(format!("{name}: interrupted{LATE}"));
        }
        done
    }
}

const NO_DRAW: &str = "there is no function `draw`";

/// Evaluates the file and finds its `draw`.
fn load(ctx: &Ctx, name: &str, source: &str) -> Result<(), Fault> {
    let mut options = EvalOptions::default();
    options.filename = Some(name.to_string());
    ctx.eval_with_options::<Value, _>(source, options)?;
    draw_of(ctx)?.ok_or_else(|| wrong(NO_DRAW))?;
    Ok(())
}

/// The function named `draw`, however the file declares it: a `const` is no
/// property of the global object, so it is looked up as a script would.
fn draw_of<'js>(ctx: &Ctx<'js>) -> Result<Option<Function<'js>>, Fault> {
    let found: Value = ctx.eval("typeof draw === 'function' ? draw : undefined")?;
    Ok(found.into_function())
}

/// The engine's words for what was thrown, with the file's name and the line.
fn thrown(name: &str, value: &Value) -> String {
    let Some(error) = value.as_object().cloned().and_then(Exception::from_object) else {
        // The engine throws a bare null where it has no memory left to make an
        // error of.
        if value.is_null() {
            return format!("{name}: out of memory, or it threw null (the script has 64 MB)");
        }
        return match value.get::<Coerced<String>>() {
            Ok(words) => format!("{name}: {}", words.0),
            Err(_) => {
                value.ctx().catch();
                format!("{name}: it threw something with no words")
            }
        };
    };
    let mut words = error.message().unwrap_or_default();
    if words.is_empty() {
        words = error
            .as_object()
            .get::<_, Coerced<String>>("name")
            .map(|name| name.0)
            .unwrap_or_default();
    }
    let limit = match words.as_str() {
        "interrupted" => LATE,
        "out of memory" => " (the script has 64 MB)",
        _ => "",
    };
    match error.stack().and_then(|stack| line_in(&stack, name)) {
        Some(line) => format!("{name}:{line}: {words}{limit}"),
        None => format!("{name}: {words}{limit}"),
    }
}

/// The line of the innermost frame of the file `name` in a stack.
fn line_in(stack: &str, name: &str) -> Option<u32> {
    let (_, rest) = stack.split_once(&format!("{name}:"))?;
    rest.split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// The first bytes of `text`, up to `most`, that end at a character.
fn cut(text: &str, most: usize) -> &str {
    &text[..text.floor_char_boundary(most)]
}

/// One frame as it is painted: opaque BGRA pixels, and what stands on them.
struct Picture {
    /// The pane in points, the device pixels a point takes, and the frame in
    /// pixels.
    pane: [f64; 2],
    k: f64,
    size: [u32; 2],
    /// The zoom about the pane's centre, then the shift in points.
    camera: [f64; 3],
    pixels: Vec<u8>,
    wagons: Vec<(String, [f64; 4])>,
    stations: Vec<(String, [f64; 2])>,
}

impl Picture {
    fn new(screen: Screen, size: [u32; 2], camera: [f32; 3], dark: bool) -> Picture {
        // The window's own ground, so that what no shape covers looks like it.
        let look = if dark { Look::Dark } else { Look::Light };
        let ground = Palette::of(look, WindowAppearance::Light).ground;
        let byte = |v: f32| (v * 255.).round() as u8;
        let ground = [byte(ground.b), byte(ground.g), byte(ground.r), 255];
        Picture {
            pane: [screen.w.into(), screen.h.into()],
            k: screen.k.into(),
            size,
            camera: camera.map(f64::from),
            pixels: ground.repeat(size[0] as usize * size[1] as usize),
            wagons: vec![],
            stations: vec![],
        }
    }

    /// The reply's header. One with an error has empty lists, and no pixels
    /// follow it.
    fn header(&self, id: u64, drawn: &Result<f64, String>) -> Vec<u8> {
        let mut header = json!({
            "api": "lines-v1", "id": id, "size": self.size,
            "wagons": [], "overflow": [], "stations": [], "lines": [],
        });
        match drawn {
            Ok(fps) => {
                header["wagons"] = json!(self.wagons);
                header["stations"] = json!(self.stations);
                if *fps > 0. {
                    let [w, h] = self.pane;
                    header["fps"] = json!(fps);
                    header["motion"] = json!([[0., 0., w, h]]);
                }
            }
            Err(why) => header["error"] = cut(why, MAX_ERROR).into(),
        }
        header.to_string().into_bytes()
    }

    /// Paints what `draw` returned, shape by shape, and answers the frames a
    /// second it asks for, 0 to 30.
    fn read(&mut self, drawn: &Value, beads: &HashSet<String>) -> Result<f64, Fault> {
        if drawn.is_promise() {
            return Err(wrong("`draw` returned a promise, not its shapes"));
        }
        let kind = drawn.type_name();
        let drawn = drawn
            .as_object()
            .ok_or_else(|| wrong(format!("`draw` returned {kind}, not {{ shapes, fps }}")))?;
        let shapes: Value = drawn.get("shapes")?;
        let shapes = shapes
            .as_array()
            .ok_or_else(|| wrong("`shapes` is not a list"))?;
        let fps: Value = drawn.get("fps")?;
        let fps = match fps.as_number() {
            Some(fps) if !fps.is_nan() => fps.clamp(0., 30.),
            Some(_) => 0.,
            None if fps.is_undefined() || fps.is_null() => 0.,
            None => return Err(wrong("`fps` is not a number")),
        };
        if shapes.len() > MAX_SHAPES {
            return Err(wrong(format!("more than {MAX_SHAPES} shapes")));
        }
        for index in 0..shapes.len() {
            let shape: Value = shapes.get(index)?;
            self.shape(&shape, beads).map_err(|fault| match fault {
                Fault::Wrong(what) => wrong(format!("shape {index}: {what}")),
                engine => engine,
            })?;
        }
        Ok(fps)
    }

    fn shape(&mut self, shape: &Value, beads: &HashSet<String>) -> Result<(), Fault> {
        let shape = shape.as_object().ok_or_else(|| wrong("not an object"))?;
        let rect: Value = shape.get("rect")?;
        if !rect.is_undefined() {
            let area =
                numbers(&rect)?.ok_or_else(|| wrong("`rect` is not [x, y, width, height]"))?;
            let fill: Value = shape.get("fill")?;
            let fill = color(&fill)?.ok_or_else(|| wrong("`fill` is not a colour \"#rrggbb\""))?;
            let bead = bead(shape, beads)?;
            self.rect(area, fill, bead);
            return Ok(());
        }
        let sprite: Value = shape.get("sprite")?;
        if !sprite.is_undefined() {
            let rows = sprite
                .as_array()
                .ok_or_else(|| wrong("`sprite` is not a list of rows"))?;
            let colors: Value = shape.get("colors")?;
            let colors = colors
                .as_object()
                .ok_or_else(|| wrong("`colors` is not a set of letters"))?;
            let mut paint = HashMap::new();
            for entry in colors.props::<String, Value>() {
                let (letter, fill) = entry?;
                let mut letters = letter.chars();
                let (Some(one), None) = (letters.next(), letters.next()) else {
                    return Err(wrong(format!(
                        "`colors` names {letter:?}, which is not one letter"
                    )));
                };
                let fill = color(&fill)?
                    .ok_or_else(|| wrong("`colors` has a colour that is not \"#rrggbb\""))?;
                paint.insert(one, fill);
            }
            let at: Value = shape.get("at")?;
            let at = numbers(&at)?.ok_or_else(|| wrong("`at` is not [x, y]"))?;
            let scale: Value = shape.get("scale")?;
            let scale = scale
                .as_number()
                .ok_or_else(|| wrong("`scale` is not a number"))?;
            let bead = bead(shape, beads)?;
            return self.sprite(rows, &paint, at, scale, bead);
        }
        let label: Value = shape.get("label")?;
        if !label.is_undefined() {
            let words = text(&label)?.ok_or_else(|| wrong("`label` is not text"))?;
            if words.len() > MAX_NAME {
                return Err(wrong(format!("`label` is over {MAX_NAME} bytes")));
            }
            let at: Value = shape.get("at")?;
            let at = numbers(&at)?.ok_or_else(|| wrong("`at` is not [x, y]"))?;
            let at = self.at(at);
            if at.iter().all(|v| v.is_finite()) {
                let at = at.map(|v| v.clamp(-MAX_COORD, MAX_COORD));
                self.stations.push((words, at));
            }
            return Ok(());
        }
        Err(wrong("not a rect, a sprite or a label"))
    }

    /// Where a point of the picture stands on the pane, in points: about the
    /// centre by the zoom, then shifted.
    fn at(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [zoom, dx, dy] = self.camera;
        let [cx, cy] = self.pane.map(|v| v / 2.);
        [cx + (x - cx) * zoom + dx, cy + (y - cy) * zoom + dy]
    }

    fn rect(&mut self, [x, y, w, h]: [f64; 4], fill: [u8; 4], bead: Option<String>) {
        let [left, top] = self.at([x, y]);
        let [right, bottom] = self.at([x + w, y + h]);
        let k = self.k;
        self.fill([left, top, right, bottom].map(|v| (v * k).round()), fill);
        self.wagon(bead, [left, top, right - left, bottom - top]);
    }

    /// Paints rows of letters, each letter one art pixel: a whole number of the
    /// frame's pixels, at least one, so that a sprite stays crisp. A letter with
    /// no colour is clear.
    fn sprite(
        &mut self,
        rows: &Array,
        paint: &HashMap<char, [u8; 4]>,
        at: [f64; 2],
        scale: f64,
        bead: Option<String>,
    ) -> Result<(), Fault> {
        let art = scale * self.camera[0] * self.k;
        if !art.is_finite() {
            return Ok(());
        }
        let art = art.round().max(1.);
        let [w, h] = self.size.map(f64::from);
        let k = self.k;
        let [left, top] = self.at(at).map(|v| (v * k).round());
        let mut widest = 0;
        for index in 0..rows.len() {
            let row: Value = rows.get(index)?;
            let letters =
                text(&row)?.ok_or_else(|| wrong("`sprite` has a row that is not text"))?;
            let y = top + index as f64 * art;
            let mut count = 0;
            for letter in letters.chars() {
                let x = left + count as f64 * art;
                if y < h
                    && x < w
                    && let Some(&fill) = paint.get(&letter)
                {
                    self.fill([x, y, x + art, y + art], fill);
                }
                count += 1;
            }
            widest = widest.max(count);
        }
        let size = [widest as f64, rows.len() as f64].map(|n| n * art / k);
        self.wagon(bead, [left / k, top / k, size[0], size[1]]);
        Ok(())
    }

    /// Fills the pixels between two corners, as far as the frame goes. The
    /// corners are held to the frame first, so a rectangle of any size costs no
    /// more than the frame, and one that is not a number fills nothing.
    fn fill(&mut self, [left, top, right, bottom]: [f64; 4], fill: [u8; 4]) {
        let [w, h] = self.size.map(f64::from);
        // `clamp` keeps a NaN, and `as` makes it 0.
        let (left, right) = (left.clamp(0., w) as usize, right.clamp(0., w) as usize);
        let (top, bottom) = (top.clamp(0., h) as usize, bottom.clamp(0., h) as usize);
        if left >= right {
            return;
        }
        let row = self.size[0] as usize * 4;
        for y in top..bottom {
            let span = &mut self.pixels[y * row + left * 4..y * row + right * 4];
            span.as_chunks_mut::<4>().0.fill(fill);
        }
    }

    /// Notes a shape that stands for a bead, where it has a place and a size.
    fn wagon(&mut self, bead: Option<String>, area: [f64; 4]) {
        if let Some(bead) = bead
            && area.iter().all(|v| v.is_finite())
            && area[2] > 0.
            && area[3] > 0.
        {
            let area = area.map(|v| v.clamp(-MAX_COORD, MAX_COORD));
            self.wagons.push((bead, area));
        }
    }
}

/// The bead a shape stands for: one the data names, since the window takes no
/// other.
fn bead(shape: &Object, beads: &HashSet<String>) -> Result<Option<String>, Fault> {
    let bead: Value = shape.get("bead")?;
    if bead.is_undefined() || bead.is_null() {
        return Ok(None);
    }
    let bead = text(&bead)?.ok_or_else(|| wrong("`bead` is not text"))?;
    Ok(Some(bead).filter(|bead| beads.contains(bead)))
}

/// The value as text, where it is a string.
fn text(value: &Value) -> Result<Option<String>, Fault> {
    let text = value.as_string().map(|text| text.to_string_lossy());
    Ok(text.transpose()?)
}

/// A colour written `#rrggbb`, as the bytes of a BGRA pixel.
fn color(value: &Value) -> Result<Option<[u8; 4]>, Fault> {
    let Some(text) = text(value)? else {
        return Ok(None);
    };
    let hex = text
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
    Ok(hex
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .map(|n| {
            let [_, r, g, b] = n.to_be_bytes();
            [b, g, r, 255]
        }))
}

/// A list of exactly `N` numbers.
fn numbers<const N: usize>(value: &Value) -> Result<Option<[f64; N]>, Fault> {
    let Some(list) = value.as_array().filter(|list| list.len() == N) else {
        return Ok(None);
    };
    let mut numbers = [0.; N];
    for (index, number) in numbers.iter_mut().enumerate() {
        let item: Value = list.get(index)?;
        let Some(item) = item.as_number() else {
            return Ok(None);
        };
        *number = item;
    }
    Ok(Some(numbers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::renderer::{Grant, Header, Request, Snapshot, read_header, write_request};
    use std::sync::Arc;

    const OFFICE: &str =
        include_str!("../docs/design/2026-12-30-footplate-0xz4-own-lines-view/office.js");
    /// The ground of a light window, where no shape is.
    const GROUND: &str = "#f7f7f6";
    const RED: &str = "#ff0000";

    fn view_told(source: &str, now: Rc<Cell<Instant>>) -> View {
        View::new(Held(()), "view.js", source, Box::new(move || now.get())).unwrap()
    }

    fn view(source: &str) -> View {
        view_told(source, Rc::new(Cell::new(Instant::now())))
    }

    /// A request of a light window for the data of one stage with these beads,
    /// each at work, at zoom 1.
    fn job(screen: [f32; 3], beads: &[&str]) -> Request {
        let listed: Vec<Json> = beads
            .iter()
            .map(|bead| json!({"bead": bead, "tone": "none", "working": true}))
            .collect();
        let data = json!({"depots": [{"name": "works", "flows": [{
            "name": "0", "label": "default", "landings": [], "stages": [{
                "stage": "build", "lamp": "none", "terminal": false, "human": false,
                "group": "builders", "limit": null, "taken": beads.len(), "beads": listed
            }]
        }]}]});
        let [w, h, k] = screen;
        Request {
            generation: 1,
            snapshot: Arc::new(Snapshot {
                data,
                beads: beads.iter().map(|bead| bead.to_string()).collect(),
            }),
            screen: Screen { w, h, k },
            dark: false,
            camera: [1., 0., 0.],
        }
    }

    /// Sends `job` as the window does and reads the reply as it does: the
    /// header, then what follows it.
    fn ask(view: &mut View, job: &Request, last: Option<u64>) -> (Header, Vec<u8>) {
        let mut line = vec![];
        write_request(&mut line, 7, job, last, Grant::Pipe).unwrap();
        let mut out = vec![];
        view.answer(&line, &mut out).unwrap();
        let mut input = out.as_slice();
        let header = read_header(&mut input, 7, job).unwrap();
        (header, input.to_vec())
    }

    /// One reply of a script at 100 by 80 points, with no data.
    fn first(source: &str) -> (Header, Vec<u8>) {
        ask(&mut view(source), &job([100., 80., 1.], &[]), None)
    }

    /// The colour of a pixel of the frame, as `#rrggbb`.
    fn pixel((header, pixels): &(Header, Vec<u8>), x: usize, y: usize) -> String {
        let at = (y * header.size[0] as usize + x) * 4;
        let [b, g, r, a] = pixels[at..at + 4].try_into().unwrap();
        assert_eq!(a, 255, "the frame is opaque");
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    fn error(source: &str) -> String {
        let reply = first(source);
        assert!(reply.1.is_empty(), "no pixels follow an error");
        reply.0.error.expect("an error")
    }

    fn station(source: &str) -> String {
        let reply = first(source);
        assert_eq!(reply.0.error, None);
        reply.0.stations[0].0.clone()
    }

    #[test]
    fn only_the_cage_s_own_place_is_held() {
        let caged = ["dev", "home", "lib", "lib64", "proc", "tmp", "usr", "view"];
        fn owned(names: &[&str]) -> Vec<String> {
            names.iter().map(|name| name.to_string()).collect()
        }
        // `own` is what /home/view holds, none where it cannot be read.
        fn place_with(
            interfaces: &[&str],
            root: &[&str],
            home: &[&str],
            own: Option<&[&str]>,
        ) -> Result<(), String> {
            look(&owned(interfaces), |dir| match dir {
                "/" => Ok(owned(root)),
                "/home" => Ok(owned(home)),
                "/home/view" => own.map(owned).ok_or(io::ErrorKind::PermissionDenied.into()),
                _ => panic!("{dir}"),
            })
        }
        fn place(interfaces: &[&str], root: &[&str], home: &[&str]) -> Result<(), String> {
            place_with(interfaces, root, home, Some(&[]))
        }
        assert_eq!(place(&["lo"], &caged, &["view"]), Ok(()));
        // A system with no lib64 has one mount fewer.
        let arm: Vec<&str> = caged.into_iter().filter(|n| *n != "lib64").collect();
        assert_eq!(place(&["lo"], &arm, &["view"]), Ok(()));
        for interfaces in [&[] as &[_], &["eth0"], &["lo", "eth0"]] {
            assert!(place(interfaces, &caged, &["view"]).is_err());
        }
        for more in ["etc", "root", "bin", ".dockerenv"] {
            let root = [&caged[..], &[more]].concat();
            let refused = place(&["lo"], &root, &["view"]).unwrap_err();
            assert!(refused.contains(more), "{refused}");
        }
        for home in [&[] as &[_], &["me"], &["me", "view"]] {
            assert!(place(&["lo"], &caged, home).is_err());
        }
        assert!(place_with(&["lo"], &caged, &["view"], Some(&[".ssh"])).is_err());
        assert!(place_with(&["lo"], &caged, &["view"], None).is_err());
    }

    #[test]
    fn the_first_line_is_the_script_and_requests_follow() {
        let serve = |input: &[u8]| {
            let mut out = vec![];
            serve(Held(()), &mut &input[..], &mut out).map(|()| out)
        };
        let script = r##"function draw({ dark }) {
            return { shapes: [{ label: `dark ${dark}`, at: [1, 2] }] }; }"##;
        let job = job([10., 10., 1.], &[]);
        let mut input = Json::from(script).to_string().into_bytes();
        input.push(b'\n');
        for (id, last) in [(7, None), (8, Some(job.generation))] {
            write_request(&mut input, id, &job, last, Grant::Pipe).unwrap();
        }
        let answers = serve(&input).unwrap();
        let mut left = &answers[..];
        for id in [7, 8] {
            let header = read_header(&mut left, id, &job).unwrap();
            assert_eq!(header.stations, [("dark false".to_string(), [1., 2.])]);
            left = &left[10 * 10 * 4..];
        }
        assert!(left.is_empty());
        // Nothing sent is nothing to do; a line cut short is no line.
        assert!(serve(b"").unwrap().is_empty());
        for bad in [
            &b"function draw() {}\n"[..],
            b"\"\"",
            &input[..input.len() - 1],
        ] {
            assert!(serve(bad).is_err());
        }
    }

    #[test]
    fn the_office_has_a_wagon_for_each_bead_at_work() {
        let beads = ["w-1", "w-2", "w-3", "w-4", "w-5", "w-6"];
        let now = Rc::new(Cell::new(Instant::now()));
        let mut view = view_told(OFFICE, now.clone());
        let job = job([800., 600., 1.], &beads);
        let walking = ask(&mut view, &job, None);
        assert_eq!(walking.0.error, None);
        assert_eq!(walking.1.len(), 800 * 600 * 4);
        assert_eq!(pixel(&walking, 0, 0), "#e8d9b8");
        let wagons: HashSet<&str> = walking.0.wagons.iter().map(|w| w.0.as_str()).collect();
        assert_eq!(walking.0.wagons.len(), 6);
        assert_eq!(wagons, beads.into_iter().collect());
        assert_eq!(walking.0.fps, Some(4.));
        assert_eq!(walking.0.motion, [[0., 0., 800., 600.]]);
        assert!(walking.0.stations.is_empty(), "no chip while walking in");
        // The data is sent once; the office remembers who sits where.
        now.set(now.get() + Duration::from_secs(2));
        let seated = ask(&mut view, &job, Some(job.generation));
        assert_eq!(seated.0.error, None);
        assert_eq!(seated.0.wagons.len(), 6);
        let chips: HashSet<&str> = seated.0.stations.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(chips, beads.into_iter().collect());
    }

    #[test]
    fn each_shape_is_painted_at_the_scale_of_the_screen() {
        let script = r##"function draw() { return { shapes: [
            { rect: [1, 2, 3, 4], fill: "#ff0000", bead: "w-1" },
            { rect: [20, 20, 1, 1], fill: "#ff0000", bead: "w-gone" },
            { sprite: ["a.", ".b"], colors: { a: "#00ff00", b: "#0000ff" }, at: [5, 6], scale: 2,
              bead: "w-1" },
            { label: "here", at: [4, 3] },
        ] }; }"##;
        for k in [1., 2.] {
            let reply = ask(&mut view(script), &job([30., 30., k], &["w-1"]), None);
            assert_eq!(reply.0.error, None);
            let n = k as usize;
            // The rect, from (1, 2) to (4, 6).
            assert_eq!(pixel(&reply, n, 2 * n), RED);
            assert_eq!(pixel(&reply, 4 * n - 1, 6 * n - 1), RED);
            assert_eq!(pixel(&reply, 4 * n, 2 * n), GROUND);
            assert_eq!(pixel(&reply, n, 6 * n), GROUND);
            // The sprite's two letters, each 2 points; a letter with no colour is clear.
            assert_eq!(pixel(&reply, 5 * n, 6 * n), "#00ff00");
            assert_eq!(pixel(&reply, 7 * n - 1, 8 * n - 1), "#00ff00");
            assert_eq!(pixel(&reply, 7 * n, 8 * n), "#0000ff");
            assert_eq!(pixel(&reply, 7 * n, 6 * n), GROUND);
            // A bead that is not in the data is painted and is no wagon.
            assert_eq!(pixel(&reply, 20 * n, 20 * n), RED);
            // Wagons and chips are in points, whatever the scale.
            assert_eq!(
                reply.0.wagons,
                [
                    ("w-1".to_string(), [1., 2., 3., 4.]),
                    ("w-1".to_string(), [5., 6., 4., 4.]),
                ]
            );
            assert_eq!(reply.0.stations, [("here".to_string(), [4., 3.])]);
        }
    }

    #[test]
    fn the_camera_zooms_about_the_centre_and_then_shifts() {
        let script = r##"function draw() { return { shapes: [
            { rect: [40, 30, 10, 10], fill: "#ff0000", bead: "w-1" },
            { label: "centre", at: [50, 40] },
        ] }; }"##;
        let mut job = job([100., 80., 1.], &["w-1"]);
        job.camera = [2., 10., -5.];
        let reply = ask(&mut view(script), &job, None);
        assert_eq!(pixel(&reply, 40, 15), RED);
        assert_eq!(pixel(&reply, 59, 34), RED);
        assert_eq!(pixel(&reply, 39, 15), GROUND);
        assert_eq!(pixel(&reply, 40, 35), GROUND);
        assert_eq!(reply.0.wagons, [("w-1".to_string(), [40., 15., 20., 20.])]);
        assert_eq!(reply.0.stations, [("centre".to_string(), [60., 35.])]);
        // An art pixel is whole: 5 points at 1.375 are 7 pixels, not 6.875.
        let script = r##"function draw() { return { shapes: [
            { sprite: ["a"], colors: { a: "#ff0000" }, at: [50, 40], scale: 5 },
        ] }; }"##;
        job.camera = [1.375, 0., 0.];
        let reply = ask(&mut view(script), &job, None);
        assert_eq!(pixel(&reply, 56, 46), RED);
        assert_eq!(pixel(&reply, 57, 40), GROUND);
        assert_eq!(pixel(&reply, 50, 47), GROUND);
    }

    #[test]
    fn draw_is_told_what_the_request_says() {
        let script = r#"function draw({ screen, dark, time, data }) {
            return { shapes: [
                { label: JSON.stringify([screen, dark, time]), at: [0, 0] },
                { label: JSON.stringify(data), at: [0, 0] },
            ] };
        }"#;
        let now = Rc::new(Cell::new(Instant::now()));
        let mut view = view_told(script, now.clone());
        let mut job = job([100.5, 80., 2.], &["w-1"]);
        let told = ask(&mut view, &job, None);
        assert_eq!(told.0.stations[0].0, "[[100.5,80],false,0]");
        assert_eq!(told.0.stations[1].0, job.snapshot.data.to_string());
        assert_eq!(told.1.len(), 201 * 160 * 4);
        // A null `data` is the last one; the time is since the view opened.
        now.set(now.get() + Duration::from_millis(1500));
        job.dark = true;
        let again = ask(&mut view, &job, Some(job.generation));
        assert_eq!(again.0.stations[0].0, "[[100.5,80],true,1.5]");
        assert_eq!(again.0.stations[1].0, told.0.stations[1].0);
        assert_eq!(pixel(&again, 0, 0), "#161718");
    }

    #[test]
    fn the_engine_is_given_no_way_out() {
        let script = r#"function draw() {
            const given = ["fetch", "require", "process", "setTimeout", "setInterval",
                "console", "std", "os"].filter((name) => typeof globalThis[name] !== "undefined");
            return { shapes: [{ label: JSON.stringify(given), at: [0, 0] }] };
        }"#;
        assert_eq!(station(script), "[]");
    }

    #[test]
    fn fps_is_held_to_thirty_and_only_then_moves() {
        for (fps, held) in [
            ("100", Some(30.)),
            ("4", Some(4.)),
            ("0", None),
            ("-1", None),
        ] {
            let reply = first(&format!(
                "function draw() {{ return {{ shapes: [], fps: {fps} }}; }}"
            ));
            assert_eq!(reply.0.fps, held, "{fps}");
            assert_eq!(reply.0.motion.len(), usize::from(held.is_some()), "{fps}");
        }
    }

    #[test]
    fn a_script_that_throws_says_where() {
        for (script, words) in [
            (
                "function draw() {\n  seats.push(1);\n}",
                "view.js:2: seats is not defined",
            ),
            (
                "const seats = [];\n\nfunction draw() { return seat; }",
                "view.js:3: seat is not defined",
            ),
            ("function draw() {}\nlet a = (;", "view.js:2: "),
            ("boom();", "view.js:1: boom is not defined"),
            ("const x = 1;", "view.js: there is no function `draw`"),
            ("function draw() { throw 'no desk'; }", "view.js: no desk"),
            (
                "async function draw() {}",
                "view.js: `draw` returned a promise",
            ),
        ] {
            let mut view = view(script);
            let job = job([100., 80., 1.], &[]);
            // Once more, and it says so again.
            for last in [None, Some(job.generation)] {
                let reply = ask(&mut view, &job, last);
                let error = reply.0.error.unwrap();
                assert!(error.starts_with(words), "{script}: {error}");
                assert!(reply.1.is_empty(), "no pixels follow an error");
                assert!(reply.0.wagons.is_empty() && reply.0.stations.is_empty());
            }
        }
        // A function that is a `const` is a `draw` too, and a long message is cut.
        let long = error("const draw = () => { throw new Error('é'.repeat(4000)); };");
        assert!(
            long.len() <= MAX_ERROR && long.starts_with("view.js:1: é"),
            "{long}"
        );
    }

    #[test]
    fn a_script_that_never_ends_is_stopped() {
        // Which line the engine names depends on where in the loop it looked.
        let error = error("function draw() {\n  for (;;) {}\n}");
        assert!(error.starts_with("view.js:"), "{error}");
        assert!(
            error.ends_with(": interrupted (a call may take 1 s)"),
            "{error}"
        );
    }

    #[test]
    fn a_file_that_never_ends_is_stopped() {
        assert_eq!(
            error("for (;;) {}\nfunction draw() {}"),
            "view.js:1: interrupted (a call may take 1 s)"
        );
    }

    #[test]
    fn a_loop_inside_a_promise_is_too_long_all_the_same() {
        // The engine's `Promise` catches the interruption and `draw` goes on.
        assert_eq!(
            error(
                "function draw() {\n  new Promise(() => { for (;;) {} });\n  \
                 return { shapes: [] };\n}"
            ),
            "view.js: interrupted (a call may take 1 s)"
        );
    }

    #[test]
    fn a_job_that_keeps_queueing_itself_is_stopped() {
        // A job that returned its `then` would hold every promise before it,
        // and run out of memory first.
        let error = error(
            "function draw() {\n  const again = () => { Promise.resolve().then(again); };\n  \
             again();\n  return { shapes: [] };\n}",
        );
        assert!(error.contains("interrupted"), "{error}");
    }

    #[test]
    fn a_script_that_takes_too_much_memory_is_stopped() {
        let script = "function draw() {\n  const all = [];\n  \
                      for (;;) all.push(new ArrayBuffer(16 << 20));\n}";
        let error = error(script);
        assert!(error.contains("out of memory"), "{error}");
        // The memory goes with the call that took it.
        let mut view = view(
            "let big = true;\nfunction draw() {\n  if (big) { big = false; \
             new ArrayBuffer(100 << 20); }\n  return { shapes: [] };\n}",
        );
        let job = job([100., 80., 1.], &[]);
        assert!(ask(&mut view, &job, None).0.error.is_some());
        assert_eq!(ask(&mut view, &job, Some(1)).0.error, None);
    }

    #[test]
    fn a_malformed_shape_is_an_error_in_words() {
        let black = "'#000000'";
        let rect = "`rect` is not [x, y, width, height]";
        let fill = "`fill` is not a colour \"#rrggbb\"";
        for (shapes, words) in [
            ("[1]", "shape 0: not an object"),
            ("[{}]", "shape 0: not a rect, a sprite or a label"),
            (
                "[{ rect: [1, 2, 3], fill: C }]",
                &format!("shape 0: {rect}"),
            ),
            (
                "[{ rect: [0, 0, 1, '1'], fill: C }]",
                &format!("shape 0: {rect}"),
            ),
            (
                "[{ rect: [0, 0, 1, 1], fill: C }, { rect: null }]",
                &format!("shape 1: {rect}"),
            ),
            (
                "[{ rect: [0, 0, 1, 1], fill: 'red' }]",
                &format!("shape 0: {fill}"),
            ),
            (
                "[{ rect: [0, 0, 1, 1], fill: '#00000g' }]",
                &format!("shape 0: {fill}"),
            ),
            (
                "[{ rect: [0, 0, 1, 1], fill: C, bead: 1 }]",
                "shape 0: `bead` is not text",
            ),
            (
                "[{ sprite: 'a', colors: {}, at: [0, 0], scale: 1 }]",
                "shape 0: `sprite` is not a list of rows",
            ),
            (
                "[{ sprite: [1], colors: {}, at: [0, 0], scale: 1 }]",
                "shape 0: `sprite` has a row that is not text",
            ),
            (
                "[{ sprite: [], at: [0, 0], scale: 1 }]",
                "shape 0: `colors` is not a set of letters",
            ),
            (
                "[{ sprite: [], colors: { ab: C }, at: [0, 0], scale: 1 }]",
                "shape 0: `colors` names \"ab\", which is not one letter",
            ),
            (
                "[{ sprite: [], colors: { a: 5 }, at: [0, 0], scale: 1 }]",
                "shape 0: `colors` has a colour that is not \"#rrggbb\"",
            ),
            (
                "[{ sprite: [], colors: {}, at: [0], scale: 1 }]",
                "shape 0: `at` is not [x, y]",
            ),
            (
                "[{ sprite: [], colors: {}, at: [0, 0] }]",
                "shape 0: `scale` is not a number",
            ),
            ("[{ label: 1, at: [0, 0] }]", "shape 0: `label` is not text"),
            ("[{ label: 'a' }]", "shape 0: `at` is not [x, y]"),
            (
                "[{ label: 'a'.repeat(1025), at: [0, 0] }]",
                "shape 0: `label` is over 1024 bytes",
            ),
            (
                "Array.from({ length: 65537 }, () => ({ label: '', at: [0, 0] }))",
                "more than 65536 shapes",
            ),
            (
                "Array.from({ length: 8192 }, () => ({ label: '', at: [0, 0] }))",
                "more than 8191 wagons and labels",
            ),
            (
                "Array.from({ length: 2000 }, () => ({ label: 'a'.repeat(1000), at: [0, 0] }))",
                "the names of the wagons and labels are over 1 MiB",
            ),
        ] {
            let shapes = shapes.replace('C', black);
            let script = format!("function draw() {{ return {{ shapes: {shapes} }}; }}");
            assert_eq!(error(&script), format!("view.js: {words}"), "{shapes}");
        }
        for (answer, words) in [
            (
                "undefined",
                "`draw` returned undefined, not { shapes, fps }",
            ),
            ("{}", "`shapes` is not a list"),
            ("{ shapes: [], fps: '4' }", "`fps` is not a number"),
        ] {
            let script = format!("function draw() {{ return {answer}; }}");
            assert_eq!(error(&script), format!("view.js: {words}"), "{answer}");
        }
    }

    #[test]
    fn a_shape_far_outside_the_frame_costs_nothing() {
        let script = r##"function draw() { const red = "#ff0000"; return { shapes: [
            { rect: [1e300, -1e300, 1e300, 1e300], fill: red, bead: "w-1" },
            { rect: [NaN, 0, 5, 5], fill: red, bead: "w-1" },
            { rect: [0, 0, -4, 4], fill: red, bead: "w-1" },
            { rect: [-Infinity, 0, Infinity, 5], fill: red, bead: "w-1" },
            { sprite: ["aaa"], colors: { a: red }, at: [1e300, 0], scale: 1e300, bead: "w-1" },
            { sprite: ["a"], colors: { a: red }, at: [0, 0], scale: NaN, bead: "w-1" },
            { label: "far", at: [Infinity, 0] },
            { label: "near", at: [1e300, 1] },
        ] }; }"##;
        let job = job([100., 80., 1.], &["w-1"]);
        let reply = ask(&mut view(script), &job, None);
        assert_eq!(reply.0.error, None);
        assert!(reply.1.chunks(4).all(|p| p == [0xf6, 0xf7, 0xf7, 255]));
        assert_eq!(reply.0.stations, [("near".to_string(), [1e6, 1.])]);
        // Those with a place and a size stand as far out as the window takes.
        assert_eq!(reply.0.wagons.len(), 2);
        assert!(reply.0.wagons.iter().all(|w| w.1[0] == 1e6));
        // One that holds the whole frame fills it and no more.
        let all = r##"function draw() { return { shapes: [
            { rect: [-1e300, -1e300, 2e300, 2e300], fill: "#ff0000" }] }; }"##;
        let reply = first(all);
        assert_eq!(pixel(&reply, 0, 0), RED);
        assert_eq!(pixel(&reply, 99, 79), RED);
    }
}
