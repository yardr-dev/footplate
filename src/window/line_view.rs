//! Installed presentations share the Lines selection and the native bead drawer.
use super::{
    Footplate,
    agents::key_bar_fitted,
    ask::section_head,
    renderer::{Painted, Request, Screen, Snapshot, Worker},
};
use crate::api::{Flow, FlowDepot, Line};
use crate::model::{FlowView, Mode, Model, Selected};
use crate::plugins::{self, Plugin};
use crate::theme::{Palette, TYPE_META, TYPE_TITLE};
use gpui::{
    Context, Div, FontWeight, KeyBinding, MouseButton, Pixels, Point, Window, canvas, div,
    prelude::*, px, rems,
};
use gpui_kit::component::{Sizable, button::Button, tooltip::Tooltip};
use serde_json::json;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) const CONTEXT: &str = "FootplateLineView";
gpui::actions!(
    line_view,
    [
        ToggleTour,
        PreviousWagon,
        NextWagon,
        OpenWagon,
        ZoomIn,
        ZoomOut,
        FitLine,
        PanLeft,
        PanRight,
        PanUp,
        PanDown
    ]
);

pub(super) fn bind_keys(cx: &mut gpui::App) {
    cx.bind_keys([
        KeyBinding::new("r", ToggleTour, Some(CONTEXT)),
        KeyBinding::new("left", PreviousWagon, Some(CONTEXT)),
        KeyBinding::new("right", NextWagon, Some(CONTEXT)),
        KeyBinding::new("enter", OpenWagon, Some(CONTEXT)),
        KeyBinding::new("?", super::ShowKeys, Some(CONTEXT)),
        KeyBinding::new("=", ZoomIn, Some(CONTEXT)),
        KeyBinding::new("+", ZoomIn, Some(CONTEXT)),
        KeyBinding::new("-", ZoomOut, Some(CONTEXT)),
        KeyBinding::new("0", FitLine, Some(CONTEXT)),
        KeyBinding::new("shift-left", PanLeft, Some(CONTEXT)),
        KeyBinding::new("shift-right", PanRight, Some(CONTEXT)),
        KeyBinding::new("shift-up", PanUp, Some(CONTEXT)),
        KeyBinding::new("shift-down", PanDown, Some(CONTEXT)),
    ]);
}

pub(super) fn actions(root: Div, cx: &mut Context<Footplate>) -> Div {
    root.on_action(cx.listener(|this, _: &ToggleTour, _, cx| this.toggle_tour(cx)))
        .on_action(cx.listener(|this, _: &PreviousWagon, _, cx| this.step_wagon(false, cx)))
        .on_action(cx.listener(|this, _: &NextWagon, _, cx| this.step_wagon(true, cx)))
        .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.panel.zoom([0., 0.], 100., cx)))
        .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.panel.zoom([0., 0.], -100., cx)))
        .on_action(cx.listener(|this, _: &PanLeft, _, cx| this.panel.pan(-64., 0., cx)))
        .on_action(cx.listener(|this, _: &PanRight, _, cx| this.panel.pan(64., 0., cx)))
        .on_action(cx.listener(|this, _: &PanUp, _, cx| this.panel.pan(0., -64., cx)))
        .on_action(cx.listener(|this, _: &PanDown, _, cx| this.panel.pan(0., 64., cx)))
        .on_action(cx.listener(|this, _: &FitLine, _, cx| {
            let p = &mut this.panel;
            if p.failure.is_some() {
                p.reset();
            } else {
                p.stop_tour();
                p.camera = FIT;
                p.send();
            }
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &OpenWagon, window, cx| {
            if this.panel.can_open()
                && let Some(frame) = &this.panel.painted
                && let Some(at) = this.panel.cursor
                && let Some((bead, _)) = frame.wagons.get(at)
            {
                let bead = bead.clone();
                if this.panel.tour.is_some() {
                    this.panel.stop_tour();
                    this.panel.send();
                }
                this.open_bead(bead, window, cx);
            }
        }))
}

// A projection of served stages, with numeric keys for same-named typed flows.
// Titles, prompts, repository paths and connection details stay in the host.
fn visible_flows<'a>(
    depot: &'a FlowDepot,
    focus: Option<&'a Flow>,
) -> impl Iterator<Item = &'a Flow> {
    depot.flows.iter().filter(move |flow| {
        !flow.stages.is_empty()
            && focus.is_none_or(|f| f.name == flow.name && f.flow_type == flow.flow_type)
    })
}

fn snapshot(depot: &FlowDepot, focus: Option<&Flow>, line: Option<&Line>) -> Option<Snapshot> {
    let mut flows = vec![];
    let mut ids = std::collections::HashSet::new();
    for flow in visible_flows(depot, focus) {
        // A link outside the selected flow must not reveal another bead ID.
        let trains: std::collections::HashSet<_> = flow
            .stages
            .iter()
            .flat_map(|s| &s.beads)
            .filter(|b| b.bead_type == "train")
            .map(|b| &b.bead)
            .collect();
        // Only project edges between the very stages this view can see.
        // A stale or missing Line answer must not change the served order.
        let graph = line.and_then(|l| {
            l.flows.iter().find(|f| {
                f.name == flow.name
                    && f.flow_type == flow.flow_type
                    && f.stages.len() == flow.stages.len()
                    && f.stages
                        .iter()
                        .all(|s| flow.stages.iter().any(|other| other.stage == s.stage))
            })
        });
        let stages: Vec<_> = flow
            .stages
            .iter()
            .map(|s| {
                let beads: Vec<_> = s
                    .beads
                    .iter()
                    .map(|b| {
                        ids.insert(b.bead.clone());
                        let mut row = json!({"bead":b.bead,"tone":b.tone,"working":b.working});
                        if !b.bead_type.is_empty() {
                            row["type"] = json!(b.bead_type);
                        }
                        if !b.train.is_empty() && trains.contains(&b.train) {
                            row["train"] = json!(b.train);
                        }
                        row
                    })
                    .collect();
                let mut stage = json!({
                    "stage": s.stage, "lamp": s.lamp,
                    "terminal": s.terminal, "human": s.human, "group": s.group,
                    "limit": s.limit, "taken": s.taken, "beads": beads
                });
                if let Some(node) =
                    graph.and_then(|f| f.stages.iter().find(|other| other.stage == s.stage))
                {
                    // Only the public runner category, and only while Line
                    // and Flows still agree on the representative group.
                    if let Some(head) = node.route.as_ref().and_then(|r| r.chain.first())
                        && !s.group.is_empty()
                        && head.name == s.group
                        && matches!(head.runner.as_str(), "herdr" | "manual" | "exec" | "peer")
                    {
                        stage["runner"] = json!(head.runner);
                    }
                    let visible = |name: &str| flow.stages.iter().any(|s| s.stage == name);
                    stage["next"] =
                        json!(node.next.iter().filter(|s| visible(s)).collect::<Vec<_>>());
                    if let Some(done) = node
                        .outcomes
                        .iter()
                        .find(|o| o.name == "done" && visible(&o.to))
                    {
                        stage["done"] = json!(done.to);
                    }
                }
                stage
            })
            .collect();
        let landings: Vec<_> = flow
            .landings
            .iter()
            .map(|b| {
                ids.insert(b.bead.clone());
                json!({"bead":b.bead})
            })
            .collect();
        flows.push(json!({
            "name": flows.len().to_string(), "label": Footplate::flow_label(depot, flow),
            "stages": stages, "landings": landings
        }));
    }
    (!flows.is_empty()).then(|| Snapshot {
        data: json!({"depots":[{"name":depot.name,"flows":flows}]}),
        beads: ids,
    })
}

fn selection(model: &Model) -> Option<(&FlowDepot, Option<&Flow>)> {
    match model.selected()? {
        Selected::Line(d) => Some((model.depot(d)?, None)),
        Selected::Flow(d, n, t) => Some((model.depot(d)?, Some(model.flow(d, n, t)?))),
        _ => None,
    }
}

const FIT: [f32; 3] = [1., 0., 0.];
fn zoomed([z, x, y]: [f32; 3], [a, b]: [f32; 2], dy: f32) -> [f32; 3] {
    let next = (z * 1.1f32.powf(dy / 50.)).clamp(0.5, 8.);
    if z == next {
        return [z, x, y];
    }
    [next, a + (x - a) * (next / z), b + (y - b) * (next / z)]
}

struct Shown {
    line_revision: Option<u64>,
    depot: FlowDepot,
    row: Selected,
    screen: Screen,
    dark: bool,
    session: u64,
    snapshot: Arc<Snapshot>,
}

#[derive(Default)]
pub(super) struct Panel {
    landings: Option<(String, String)>,
    tour: Option<Instant>,
    pub(super) plugin: Option<Arc<Plugin>>,
    screen: Option<Screen>,
    centre: Point<Pixels>,
    drag: Option<Point<Pixels>>,
    camera: [f32; 3],
    requested: Option<Shown>,
    generation: u64,
    run: u64,
    worker: Option<Worker>,
    painted: Option<Painted>,
    pub(super) failure: Option<String>,
    cursor: Option<usize>,
    // The drawer clips the existing scene. Keep this offset fixed while
    // panning with the drawer open so the camera never fights a drag.
    crop: Option<f32>,
    animation: Option<gpui::Task<()>>,
    tick: Option<Instant>,
    waiting: bool,
}

impl Panel {
    fn can_open(&self) -> bool {
        self.plugin.as_ref().is_some_and(|p| p.allows("beads.open"))
    }
    pub(super) fn leave(&mut self) {
        self.plugin = None;
        self.reset();
    }
    /// Whether the line is asked of the view and stands: what a test asks
    /// after, where no view draws a frame.
    #[cfg(test)]
    pub(super) fn asked(&self) -> bool {
        self.requested.is_some()
    }
    fn reset(&mut self) {
        self.landings = None;
        self.tour = None;
        self.crop = None;
        self.animation = None;
        self.tick = None;
        self.waiting = false;
        self.worker = None;
        self.run += 1;
        self.generation += 1;
        self.requested = None;
        self.drag = None;
        self.cursor = None;
        self.camera = FIT;
        self.failure = None;
    }
    fn stop_tour(&mut self) {
        if self.tour.take().is_some() {
            self.generation += 1;
        }
    }
    fn send(&mut self) {
        self.animation = None;
        self.tick = None;
        if let (Some(worker), Some(view)) = (&self.worker, &self.requested) {
            let job = Request {
                generation: self.generation,
                snapshot: view.snapshot.clone(),
                screen: view.screen,
                dark: view.dark,
                camera: self.camera,
                tour: self.tour.map(|t| t.elapsed().as_secs_f32()),
            };
            // The receiver reports why a worker stopped, even if the
            // first request races a refused launch.
            self.waiting = worker.jobs.force_send(job).is_ok();
        }
    }
    fn zoom(&mut self, at: [f32; 2], dy: f32, cx: &mut Context<Footplate>) {
        let next = zoomed(self.camera, at, dy);
        if self.camera != next && self.requested.is_some() {
            self.stop_tour();
            self.camera = next;
            self.send();
            cx.notify();
        }
    }
    fn pan(&mut self, x: f32, y: f32, cx: &mut Context<Footplate>) {
        if self.requested.is_some() && (x != 0. || y != 0.) {
            self.stop_tour();
            self.camera[1] += x;
            self.camera[2] += y;
            self.send();
            cx.notify();
        }
    }
    // Only a completed frame can request the next one. No periodic wakeup
    // for static views, small figures, hidden windows or a backed-up pipe.
    fn animate(&mut self, active: bool, drawer: f32, cx: &mut Context<Footplate>) {
        let picture = self.painted.as_ref().filter(|p| {
            active
                && !self.waiting
                && self.failure.is_none()
                && self.screen.is_some_and(|s| {
                    motion_visible(&p.motion, s, self.crop.unwrap_or_default(), drawer)
                })
        });
        let Some(p) = picture else {
            self.animation = None;
            self.tick = None;
            return;
        };
        if self.animation.is_some() {
            return;
        }
        let previous = self.tick.unwrap_or(p.started);
        let at = if self.tour.is_some() {
            (previous + Duration::from_secs(1) / 24).max(Instant::now())
        } else {
            next_frame(previous, Instant::now())
        };
        self.animation = Some(cx.spawn(async move |this, cx| {
            #[cfg(target_os = "macos")]
            cx.background_executor()
                .spawn(async move { wait_for_frame(at) })
                .await;
            #[cfg(not(target_os = "macos"))]
            cx.background_executor()
                .timer(at.saturating_duration_since(Instant::now()))
                .await;
            let _ = this.update(cx, |this, _| {
                this.panel.send();
                this.panel.tick = Some(at);
            });
        }));
    }
    fn start(&mut self, plugin: Arc<Plugin>, cx: &mut Context<Footplate>) {
        let (ready, pictures) = async_channel::bounded(1);
        let (worker, quit) = Worker::start(plugin.clone(), ready, cx);
        self.worker = Some(worker);
        let run = self.run;
        cx.spawn(async move |view, cx| {
            let _quit = quit;
            let reason = loop {
                let (generation, picture) = match pictures.recv().await {
                    Ok(Ok(pair)) => pair,
                    Ok(Err(why)) => break why,
                    Err(_) => break "Could not draw this line. Press 0 to retry.".to_string(),
                };
                if view
                    .update(cx, |this, cx| {
                        let panel = &mut this.panel;
                        if panel.run == run && panel.generation == generation {
                            if let Some(old) = panel.painted.take().and_then(|p| p.image.atlas()) {
                                cx.drop_image(old, None);
                            }
                            this.plugins.refusal(&plugin, None);
                            panel.waiting = false;
                            if picture.tour != Some(true) {
                                panel.tour = None;
                            }
                            panel.painted = Some(picture);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    return;
                }
            };
            let _ = view.update(cx, |this, cx| {
                if this.panel.run == run {
                    this.panel.waiting = false;
                    this.plugins.refusal(&plugin, Some(&reason));
                    this.panel.failure = Some(reason);
                    this.panel.worker = None;
                    // Wait for the worker's refusal before showing the row.
                    // A catalog fetch would replace the shot's fixture.
                    #[cfg(all(debug_assertions, unix))]
                    if std::env::var("FOOTPLATE_SHOT").as_deref() == Ok("settings-view-refused") {
                        this.settings_open = true;
                        this.settings.section = crate::settings::Section::Plugins;
                    }
                    if let Some(old) = this.panel.painted.take().and_then(|p| p.image.atlas()) {
                        cx.drop_image(old, None);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
// Keep a steady cadence through small scheduling delays. A slow frame
// starts the clock afresh instead of queuing catch-up requests.
fn next_frame(previous: Instant, now: Instant) -> Instant {
    (previous + Duration::from_secs(1) / 30).max(now)
}

// macOS can coalesce a 50 ms dispatch_after into over 100 ms. Use the
// frame proof's one-shot timer off the window thread, only while moving.
#[cfg(target_os = "macos")]
fn wait_for_frame(at: Instant) {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let Some(delay) = at.checked_duration_since(Instant::now()) else {
        return;
    };
    let fd = unsafe { libc::kqueue() };
    if fd >= 0 {
        let queue = unsafe { OwnedFd::from_raw_fd(fd) };
        let timer = libc::kevent {
            ident: 1,
            filter: libc::EVFILT_TIMER,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_NSECONDS | libc::NOTE_CRITICAL,
            data: delay.as_nanos().max(1) as isize,
            udata: std::ptr::null_mut(),
        };
        let mut event = timer;
        if unsafe {
            libc::kevent(
                queue.as_raw_fd(),
                &timer,
                1,
                &mut event,
                1,
                std::ptr::null(),
            )
        } == 1
            && event.flags & libc::EV_ERROR == 0
        {
            return;
        }
    }
    std::thread::sleep(at.saturating_duration_since(Instant::now()));
}

fn motion_visible(areas: &[[f32; 4]], screen: Screen, left: f32, drawer: f32) -> bool {
    let right = left + screen.w - drawer;
    areas
        .iter()
        .any(|&[x, y, w, h]| x + w > left && x < right && y + h > 0. && y < screen.h)
}

fn reveal(right: f32, width: f32, drawer: f32) -> f32 {
    // Keep a little ground beside the selected wagon when it would be clipped.
    (right + 24. - (width - drawer)).ceil().clamp(0., drawer)
}

impl Footplate {
    fn view_drawer_width(&self) -> f32 {
        if self.drawer.is_some() {
            self.inspector.width
        } else {
            0.
        }
    }
    pub(super) fn open_panel(
        &mut self,
        plugin: Arc<Plugin>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model.is_none() {
            return;
        }
        self.set_mode(Mode::Timetable, window, cx);
        self.drawer = None;
        self.context = None;
        self.change_in_window(Some(window), cx, |m| {
            m.shut_context();
            let mut effects = if m.flow_view() == FlowView::Build {
                m.set_flow_view(FlowView::List)
            } else {
                Vec::new()
            };
            if selection(m).is_some() {
                return effects;
            }
            let back = m.bead_back();
            let row = if matches!(m.selected(), Some(Selected::Bead(_)))
                && matches!(back, Selected::Line(_) | Selected::Flow(..))
            {
                Some(back)
            } else {
                m.depots()
                    .iter()
                    .filter(|d| !d.flows.is_empty())
                    .min_by_key(|d| d.travelling == 0)
                    .map(|d| Selected::Line(d.name.clone()))
            };
            if let Some(row) = row {
                if let Selected::Line(d) = &row
                    && m.depot(d).is_some_and(|d| d.travelling == 0)
                    && !m.quiet_expanded()
                {
                    m.toggle_quiet();
                }
                effects.extend(m.select(row));
            }
            effects
        });
        self.panel.reset();
        self.panel.plugin = Some(plugin);
        cx.notify();
    }

    pub(super) fn list_panel(
        &self,
        model: &Model,
        palette: Palette,
        top: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = self.list_body().child(section_head(
            "Depots",
            model.depots().len().to_string(),
            palette,
        ));
        for depot in model.depots() {
            list = list.child(self.depot_group(model, depot, false, palette, cx));
        }
        self.column(list, palette, top, window, cx)
    }

    pub(super) fn step_panel(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_main(cx);
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let mut rows = Vec::new();
        for d in model.depots() {
            rows.push(Selected::Line(d.name.clone()));
            rows.extend(model.flow_stops(d));
        }
        if rows.is_empty() {
            return;
        }
        let current = rows
            .iter()
            .position(|r| Some(r) == model.selected())
            .unwrap_or(0);
        let next = (current as isize + by).rem_euclid(rows.len() as isize) as usize;
        self.select(rows.swap_remove(next), window, cx);
    }

    pub(super) fn sync_panel(
        &mut self,
        window: &mut Window,
        palette: Palette,
        cx: &mut Context<Self>,
    ) {
        let inactive = self.mode() != Mode::Timetable
            || self
                .model
                .as_ref()
                .is_none_or(|m| matches!(m.selected(), Some(Selected::Bead(_) | Selected::NoLine)));
        let hidden = self.covered()
            || self.switch_question.is_some()
            || self.first_run.is_some()
            || !self.keeps_view();
        let drawer = self.view_drawer_width();
        // While the yard is reconnected to the picture stands as it was,
        // and nothing in it moves: what moves says that work goes on.
        let active = self.front && window.is_visible() && self.down.is_none();
        let panel = &mut self.panel;
        if inactive && panel.plugin.is_some() {
            panel.leave();
        }
        if panel.plugin.is_none() || hidden {
            if panel.requested.is_some() {
                panel.reset();
            }
            if let Some(old) = panel.painted.take().and_then(|p| p.image.atlas()) {
                let _ = window.drop_image(old);
            }
            return;
        }
        let Some(screen) = panel.screen else { return };
        if drawer == 0. {
            panel.crop = None;
        } else if panel.crop.is_none() {
            let right = panel
                .painted
                .as_ref()
                .and_then(|p| {
                    p.wagons
                        .iter()
                        .find(|(id, _)| Some(id) == self.drawer.as_ref())
                })
                .map_or(0., |(_, b)| f32::from(b.right()));
            panel.crop = Some(reveal(right, screen.w, drawer));
        }
        let model = self.model.as_ref().unwrap();
        let selected = selection(model);
        let previous = panel.requested.as_ref();
        let same = previous.is_some_and(|v| {
            v.session == self.session && Some(&v.row) == model.selected() && screen == v.screen
        });
        if same
            && let (Some(v), Some((depot, _))) = (previous, selected)
            && v.dark == palette.dark
            && v.line_revision == model.line_revision_for(&depot.name)
            && depot == &v.depot
        {
            panel.animate(active, drawer, cx);
            return;
        }
        if !same || drawer > 0. {
            panel.landings = None;
        }
        if !same {
            panel.tour = None;
            panel.camera = FIT;
            panel.drag = None;
        }
        panel.cursor = None;
        panel.generation += 1;
        panel.requested = None;
        panel.failure = None;
        if let Some(old) = panel.painted.take().and_then(|p| p.image.atlas()) {
            let _ = window.drop_image(old);
        }
        let Some((depot, flow)) = selected else {
            panel.reset();
            return;
        };
        let Some(snapshot) = snapshot(depot, flow, model.line_read_for(&depot.name)) else {
            panel.reset();
            return;
        };
        if screen.w <= 112. || screen.h <= 192. {
            panel.reset();
            return;
        }
        if panel.worker.is_none() {
            panel.start(panel.plugin.clone().unwrap(), cx);
        }
        panel.requested = Some(Shown {
            line_revision: model.line_revision_for(&depot.name),
            depot: depot.clone(),
            row: model.selected().unwrap().clone(),
            screen,
            dark: palette.dark,
            session: self.session,
            snapshot: Arc::new(snapshot),
        });
        panel.send();
    }
    fn toggle_tour(&mut self, cx: &mut Context<Self>) {
        if self.drawer.is_some() {
            return;
        }
        let panel = &mut self.panel;
        if panel.tour.is_some() {
            panel.stop_tour();
        } else if panel.painted.as_ref().is_some_and(|p| p.tour.is_some()) {
            panel.generation += 1;
            panel.landings = None;
            panel.tour = Some(Instant::now());
        } else {
            return;
        }
        panel.send();
        cx.notify();
    }

    fn step_wagon(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(p) = &self.panel.painted else {
            return;
        };
        let n = p.wagons.len();
        if n == 0 {
            return;
        }
        let at = self.panel.cursor;
        self.panel.cursor = Some(if next {
            at.map_or(0, |i| (i + 1) % n)
        } else {
            at.map_or(n - 1, |i| (i + n - 1) % n)
        });
        cx.notify();
    }

    pub(super) fn view_pane(&self, model: &Model, palette: Palette, cx: &mut Context<Self>) -> Div {
        let panel = &self.panel;
        let selected = selection(model);
        let title = match selected {
            Some((d, Some(f))) => format!("{}  /  {}", d.name, Self::flow_label(d, f)),
            Some((d, None)) => d.name.clone(),
            None => panel.plugin.as_ref().unwrap().label.clone(),
        };
        let frame = panel.painted.as_ref();
        let count = frame.map_or(0, |p| {
            p.wagons.len() + p.overflow.iter().map(|(n, _)| n).sum::<usize>()
        });
        let mut keys = vec![("tab", "switch")];
        if count > 0 && self.drawer.is_none() {
            keys.push(("← →", "wagon"));
        }
        if panel.can_open() && panel.cursor.is_some() && self.drawer.is_none() {
            keys.push(("enter", "open bead"));
        }
        if self.drawer.is_none() && frame.is_some() {
            keys.extend([("±", "zoom"), ("0", "fit"), ("shift ← ↑ ↓ →", "pan")]);
        }
        if panel.failure.is_some() && plugins::supported().is_ok() {
            keys.push(("0", "retry"));
        }
        let tour = self.drawer.is_none() && frame.is_some_and(|p| p.tour.is_some());
        let tour_label = if panel.tour.is_some() {
            "End ride"
        } else {
            "Take a ride"
        };
        if tour {
            keys.push(("r", tour_label));
        }
        let head = div()
            .flex_none()
            .h(px(52.))
            .px_6()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(palette.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(rems(TYPE_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            // In the head, not a strip of its own: a strip would size the
            // view anew, and the camera would go back to the whole line.
            .children(self.says_reconnecting().then(|| {
                div()
                    .debug_selector(|| "reconnecting".to_string())
                    .flex_none()
                    .text_size(rems(TYPE_META))
                    .text_color(palette.faint)
                    .child("Reconnecting…")
            }))
            .children(
                frame
                    .and_then(|p| panel.cursor.and_then(|i| p.wagons.get(i)))
                    .map(|(id, _)| {
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(rems(TYPE_META))
                            .text_color(palette.link)
                            .child(id.clone())
                    }),
            )
            .when(tour, |row| {
                row.child(
                    Button::new("view-tour")
                        .small()
                        .outline()
                        .label(tour_label)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_tour(cx))),
                )
            })
            .children(frame.map(|_| {
                div()
                    .flex_none()
                    .text_size(rems(TYPE_META))
                    .text_color(palette.faint)
                    .child(format!(
                        "{count} {}",
                        if count == 1 { "wagon" } else { "wagons" }
                    ))
            }));
        let entity = cx.weak_entity();
        let last = panel.screen;
        let centre = panel.centre;
        let image = frame.map(|p| p.image.clone());
        let picture = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let screen = Screen {
                    w: bounds.size.width.into(),
                    h: bounds.size.height.into(),
                    k: window.scale_factor(),
                };
                let now = bounds.center();
                if last != Some(screen) || now != centre {
                    cx.defer(move |cx| {
                        let _ = entity.update(cx, |this, cx| {
                            this.panel.screen = Some(screen);
                            this.panel.centre = now;
                            cx.notify();
                        });
                    });
                }
                if last == Some(screen)
                    && let Some(image) = image
                {
                    image.paint(bounds, window);
                }
            },
        )
        .absolute()
        .size_full();
        // Match the drawer's occupied width with an equal overflow. The
        // canvas, overlays and input coordinates keep the same logical size.
        let drawer = self.view_drawer_width();
        let crop = panel.crop.unwrap_or_default().min(drawer);
        let mut body = div()
            .absolute()
            .left(px(-crop))
            .right(px(crop - drawer))
            .top_0()
            .bottom_0()
            .overflow_hidden()
            .child(picture)
            .on_scroll(cx.listener(|this, e: &gpui::ScrollEvent, window, cx| {
                let at = e.position - this.panel.centre;
                this.panel.zoom(
                    [at.x.into(), at.y.into()],
                    e.delta.pixel_delta(window.line_height()).y.into(),
                    cx,
                );
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    if this.panel.landings.take().is_some() {
                        cx.notify();
                    }
                    if this.panel.tour.is_some() {
                        this.panel.stop_tour();
                        this.panel.send();
                    } else {
                        this.panel.drag = Some(e.position);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    this.panel.drag = None;
                }
                if let Some(last) = this.panel.drag {
                    let d = e.position - last;
                    this.panel.drag = Some(e.position);
                    this.panel.pan(d.x.into(), d.y.into(), cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.panel.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.panel.drag = None),
            );
        if let Some(p) = frame {
            if p.lines.len() > 1 && panel.screen.is_some_and(|s| s.w >= 480.) {
                for (name, at) in &p.lines {
                    body = body.child(
                        div()
                            .absolute()
                            .left(at.x - px(114.))
                            .top(at.y - px(9.))
                            .w(px(108.))
                            .text_right()
                            .truncate()
                            .text_size(rems(TYPE_META))
                            .child(name.clone()),
                    );
                }
            }
            // Leave a chip out where the next station would overwrite it.
            let mut labels: Vec<(f32, f32, f32)> = vec![];
            for (stage, at) in &p.stations {
                let w = (stage.chars().count() as f32 * 7. + 12.).min(120.);
                let (x, y) = (f32::from(at.x), f32::from(at.y) + 8.);
                if labels
                    .iter()
                    .any(|&(a, b, r)| (x - a).abs() < (r + w) * 0.5 + 3. && (y - b).abs() < 19.)
                {
                    continue;
                }
                labels.push((x, y, w));
                body = body.child(
                    div()
                        .absolute()
                        .left(px(x - w / 2.))
                        .top(px(y))
                        .w(px(w))
                        .text_center()
                        .truncate()
                        .text_size(rems(TYPE_META))
                        .text_color(palette.text)
                        .rounded_md()
                        .bg(palette.raised)
                        .border_1()
                        .border_color(palette.strong)
                        .child(stage.clone()),
                );
            }
            for (extra, at) in &p.overflow {
                body = body.child(
                    div()
                        .absolute()
                        .left(at.x - px(32.))
                        .top(at.y - px(10.))
                        .w(px(32.))
                        .text_center()
                        .rounded_full()
                        .bg(palette.raised)
                        .border_1()
                        .border_color(palette.strong)
                        .text_size(rems(TYPE_META))
                        .child(format!("+{extra}")),
                );
            }
            let visible: Vec<_> = selected
                .map(|(depot, focus)| visible_flows(depot, focus).collect())
                .unwrap_or_default();
            for (area_id, (index, area)) in p.landing_areas.iter().enumerate() {
                let index = *index;
                let Some(flow) = visible.get(index) else {
                    continue;
                };
                let key = (flow.name.clone(), flow.flow_type.clone());
                let tip = format!("Recent landings · {}", flow.landings.len());
                body = body.child(
                    div()
                        .id(("view-landings", area_id))
                        .absolute()
                        .left(area.left())
                        .top(area.top())
                        .w(area.size.width)
                        .h(area.size.height)
                        .cursor_pointer()
                        .rounded_md()
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .hover(move |s| s.border_color(palette.link))
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.panel.tour.is_some() {
                                this.panel.stop_tour();
                                this.panel.send();
                            }
                            this.panel.landings =
                                (this.panel.landings.as_ref() != Some(&key)).then(|| key.clone());
                            cx.notify();
                        })),
                );
            }
            for (index, (id, area)) in p.wagons.iter().enumerate() {
                let picked = panel.cursor == Some(index);
                let w = area.size.width.max(px(24.));
                let h = area.size.height.max(px(24.));
                let pos = area.center();
                let bead = id.clone();
                let tip = model
                    .flow_bead(id)
                    .map_or_else(|| id.clone(), |(b, _)| format!("{id} · {}", b.title));
                body = body.child(
                    div()
                        .id(("view-wagon", index))
                        .absolute()
                        .left(pos.x - w / 2.)
                        .top(pos.y - h / 2.)
                        .w(w)
                        .h(h)
                        .rounded_md()
                        .when(panel.can_open(), |el| el.cursor_pointer())
                        .border_2()
                        .border_color(gpui::transparent_black())
                        .when(picked, |el| el.border_color(palette.link))
                        .hover(move |s| s.border_color(palette.link))
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if this.panel.can_open() {
                                if this.panel.tour.is_some() {
                                    this.panel.stop_tour();
                                    this.panel.send();
                                }
                                this.open_bead(bead.clone(), window, cx)
                            }
                        })),
                );
            }
            if self.drawer.is_none()
                && let Some((name, kind)) = panel.landings.as_ref()
                && let Some(index) = visible
                    .iter()
                    .position(|f| &f.name == name && &f.flow_type == kind)
                && p.landing_areas.iter().any(|(i, _)| *i == index)
                && let Some(flow) = visible.get(index)
            {
                let mut list = div().id("view-landings-list").min_h_0().overflow_y_scroll();
                if flow.landings.is_empty() {
                    list = list.child(
                        div()
                            .p_3()
                            .text_color(palette.faint)
                            .child("No landings in the last 24 hours"),
                    );
                }
                for landing in &flow.landings {
                    let id = landing.bead.clone();
                    list = list.child(
                        div()
                            .id(gpui::SharedString::from(format!("landing-{id}")))
                            .flex()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .when(panel.can_open(), |row| {
                                row.cursor_pointer().hover(move |s| s.bg(palette.hover))
                            })
                            .child(div().text_color(palette.faint).child(id.clone()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(landing.title.clone()),
                            )
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if this.panel.can_open() {
                                    this.panel.landings = None;
                                    this.open_bead(id.clone(), window, cx);
                                }
                            })),
                    );
                }
                body = body.child(
                    div()
                        .absolute()
                        .top_3()
                        .right_3()
                        .w(px((panel.screen.map_or(400., |s| s.w) - 24.).min(400.)))
                        .max_h(px((panel.screen.map_or(400., |s| s.h) - 24.).min(460.)))
                        .rounded_md()
                        .shadow_md()
                        .bg(palette.raised)
                        .text_color(palette.text)
                        .text_size(rems(TYPE_META))
                        .border_1()
                        .border_color(palette.strong)
                        .flex()
                        .flex_col()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_between()
                                .p_3()
                                .border_b_1()
                                .border_color(palette.line)
                                .child(format!("Landed · last 24 hours · {}", flow.landings.len()))
                                .child(
                                    Button::new("landings-close")
                                        .small()
                                        .outline()
                                        .label("Close")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.panel.landings = None;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(list),
                );
            }
        } else {
            // Even without a depot or room for a frame, a chosen view
            // should say why this build cannot open it.
            let status = panel
                .failure
                .as_deref()
                .or_else(|| plugins::supported().err())
                .unwrap_or_else(|| match selected {
                    None if model.depots().is_empty() => "No depots",
                    None => "Select a depot",
                    Some((d, _)) if !d.error.is_empty() => d.error.as_str(),
                    _ if panel.requested.is_none() => "No stages",
                    _ => "Drawing the line…",
                });
            body = body
                .flex()
                .items_center()
                .justify_center()
                .text_color(palette.faint)
                .px_4()
                .text_center()
                .child(
                    div()
                        .debug_selector(|| "line view status".into())
                        .child(status.to_string()),
                );
        }
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .child(body),
            )
            .child(key_bar_fitted("line view", &keys, palette))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_views_keep_same_named_flows_separate_and_projects_only_the_chosen_flow() {
        let depot: FlowDepot = serde_json::from_value(serde_json::json!({
            "name":"works","flows":[
                {"name":"empty","stages":[]},
                {"name":"default","stages":[{"stage":"build","group":"builders","limit":9,
                    "beads":[{"bead":"w-1","title":"private","working":true}]}]},
                {"name":"default","type":"issue","stages":[
                    {"stage":"build","human":true,"lamp":"turn","beads":[{"bead":"w-2"}]},
                    {"stage":"land","terminal":true}
                ],"landings":[{"bead":"w-3"}]}
            ]
        }))
        .unwrap();
        let all = snapshot(&depot, None, None).unwrap();
        let flows = all.data["depots"][0]["flows"].as_array().unwrap();
        assert_eq!(flows.len(), 2);
        assert_ne!(flows[0]["label"], flows[1]["label"]);
        assert!(!all.data.to_string().contains("private"));
        let only = snapshot(&depot, Some(&depot.flows[2]), None).unwrap();
        assert_eq!(
            visible_flows(&depot, Some(&depot.flows[2]))
                .next()
                .unwrap()
                .landings[0]
                .bead,
            "w-3"
        );
        assert!(!only.beads.contains("w-1"));
        assert!(only.beads.contains("w-2") && only.beads.contains("w-3"));
        assert!(snapshot(&depot, Some(&depot.flows[0]), None).is_none());
    }

    #[test]
    fn external_views_send_only_the_matching_runner_category() {
        let depot: FlowDepot = serde_json::from_value(json!({"name":"lab","flows":[
            {"name":"a","stages":[{"stage":"copy","group":"out"}]}
        ]}))
        .unwrap();
        let mut line: Line = serde_json::from_value(json!({"depot":"lab","flows":[
            {"name":"a","stages":[{"stage":"copy","route":{"id":"r","chain":[
                {"name":"out","runner":"peer","yard":"private","cmd":"private"}
            ]}}]}
        ]}))
        .unwrap();
        let project = |line: &Line| {
            snapshot(&depot, None, Some(line)).unwrap().data["depots"][0]["flows"][0]["stages"][0]
                .clone()
        };
        let stage = project(&line);
        assert_eq!(stage["runner"], "peer");
        assert!(!stage.to_string().contains("private"));
        line.flows[0].stages[0].route.as_mut().unwrap().chain[0].name = "other".into();
        assert!(project(&line).get("runner").is_none());
    }

    #[test]
    fn external_views_only_send_edges_between_visible_stages() {
        let depot: FlowDepot = serde_json::from_value(json!({"name":"lab","flows":[
            {"name":"default","stages":[{"stage":"new"},{"stage":"end"}]}
        ]}))
        .unwrap();
        let line:Line=serde_json::from_value(json!({"depot":"lab","flows":[
            {"name":"default","stages":[{"stage":"new","next":["end","private"],"outcomes":[{"name":"done","to":"end"}]},{"stage":"end"}]}
        ]})).unwrap();
        let snap = snapshot(&depot, None, Some(&line)).unwrap();
        let first = &snap.data["depots"][0]["flows"][0]["stages"][0];
        assert_eq!(first["next"], json!(["end"]));
        assert_eq!(first["done"], "end");
        assert!(!snap.data.to_string().contains("private"));
    }

    #[test]
    fn external_views_limit_train_links_to_the_selected_flow() {
        let depot: FlowDepot = serde_json::from_value(json!({"name":"lab","flows":[
            {"name":"a","stages":[{"stage":"new","beads":[
                {"bead":"a","type":"train"},{"bead":"b","type":"bug","train":"a"},
                {"bead":"c","type":"feature","train":"private"}]}]},
            {"name":"b","stages":[{"stage":"new","beads":[{"bead":"private","type":"train"}]}]}
        ]}))
        .unwrap();
        let snap = snapshot(&depot, Some(&depot.flows[0]), None).unwrap();
        let rows = &snap.data["depots"][0]["flows"][0]["stages"][0]["beads"];
        assert_eq!(rows[1]["type"], "bug");
        assert_eq!(rows[1]["train"], "a");
        assert!(!snap.data.to_string().contains("private"));
    }

    #[test]
    fn external_views_keep_the_wagon_visible_without_rescaling() {
        let start = Instant::now();
        let tick = next_frame(start, start + Duration::from_millis(20));
        assert_eq!(tick - start, Duration::from_secs(1) / 30);
        let late = start + Duration::from_millis(190);
        assert_eq!(next_frame(tick, late), late);
        let screen = Screen {
            w: 1088.,
            h: 816.,
            k: 2.,
        };
        assert_eq!(reveal(640., screen.w, 320.), 0.);
        let shift = reveal(990., screen.w, 320.);
        assert_eq!(shift, 246.);
        assert!(motion_visible(
            &[[970., 100., 20., 40.]],
            screen,
            shift,
            320.
        ));
        assert!(!motion_visible(&[[970., 100., 20., 40.]], screen, 0., 320.));
        assert!(!motion_visible(
            &[[5., 100., 20., 40.]],
            screen,
            shift,
            320.
        ));
        assert!(!motion_visible(&[], screen, 0., 0.));
    }
    #[test]
    fn external_views_zoom_about_pointer_after_pan() {
        let at = [-120., 70.];
        let before = [2., 89., -45.];
        let next = zoomed(before, at, 150.);
        for i in 1..=2 {
            let world = (at[i - 1] - before[i]) / before[0];
            assert!((world * next[0] + next[i] - at[i - 1]).abs() < 0.001);
        }
        assert_eq!(zoomed(FIT, at, 5000.)[0], 8.);
        assert_eq!(zoomed(FIT, at, -5000.)[0], 0.5);
    }
}
