# A person's own Lines view: one JavaScript file, nothing to sign

Design footplate-0xz4, proposed 2026-12-30. A proposal as it was decided on, not a description of what the code does today; the decision is on the bead.

Words used here. A **view** is a picture of the selected flows that stands under Lines on the rail. A **signed view** is one installed from a `.fpview` package that carries yardr's signature. An **own view** is what this document proposes: a file the person put there themselves. **lines-v1** is the protocol between footplate and a view: one line of JSON in, a short JSON header and the pixels of one frame out. The **child** is the process that draws. The **cage** is what the system holds the child to: bubblewrap on Linux, Seatbelt on a Mac. The **page cage** is the other one, which holds the web view that the Pages sheet draws a kept page in.

## 1. The question

mckean, 30 December 2026: "I would like a way for me as a user to just create a view that works for me without having to sign anything, just a simple view based on the input that it gets." He also asked whether JavaScript or TypeScript views can be made today. The same day (mail 466989) he gave the example the design must make easy: "A plugin view that shows a top view (game dev story style, pixelated, cute) of computer workstations, maybe 8, and whenever an agent session is active a person sits in front of the computer working on the task." The bead asks what a person writes, where it lives and how it reloads, what tells it from a signed view, what holds it, what it may read, on which systems, and what the smallest first piece is.

## 2. What exists today

**What footplate runs.** `src/plugins.rs` is the only door. `Packages::store` and `Plugin::launch` both go through `checked`, which holds a package to the minisign release key (`release::key`) and the checksum in its signed catalog. A release build has no other key; `FOOTPLATE_DEMO_PLUGIN_KEY` works in a debug build alone. So today neither a JavaScript nor any other view of one's own can run in a released footplate.

**The protocol.** `docs/line-views.md` describes it and `src/window/renderer.rs` speaks it. `write_request` sends `screen`, `camera`, `dark` and `data`. `read_header` checks the answer: the size, at most 8192 entries, and that each wagon names a bead of the snapshot that was sent. A *wagon* is a rectangle that stands for a bead. footplate draws its hover, its tooltip with the bead's title, and opens the bead on a click (`view_pane` in `src/window/line_view.rs`). A *station* is a label at a point, which footplate draws as a small chip. A view that sends `motion` rectangles is asked for another frame up to 30 times a second while it is in sight and the window is in front (`Panel::animate`, `next_frame`). A child that takes over 15 seconds is ended.

**The data.** `snapshot` in `src/window/line_view.rs` sends one depot, all its flows or the selected one. Each stage has its name, group, lamp, `limit` and `taken`; each bead its id, `tone` and `working`. Titles, notes, prompts and paths stay in footplate.

**The cage.** On Linux `linux::command` in `src/plugins.rs` builds the bubblewrap call: no network, no home, the package read-only at `/view`, and the libraries of `/usr/lib`, `/usr/share` and `/lib`. No program directory such as `/usr/bin` is mounted. On a Mac footplate starts itself as `--view-cage` (`trampoline` in `src/view_cage.rs`), puts itself under a Seatbelt profile that starts from `(deny default)`, and then turns into the view's program. Before it sends the first request, the host asks the kernel whether that process is held (`verify`, `Checks`).

**The sample `stops`.** It is a Python script of about 60 lines, in the reference checkout of the Linux work and not in this repository. It starts with `#!/usr/bin/env python3`. By the mounts above, `/usr/bin/env` is not in the cage, so as I read the code it could not start in today's Linux cage even with a signature. On a Mac the design footplate-ge80 left script views out: a script cannot keep a code signature through the ZIP, and `/usr/bin/python3` is a stand-in that may open Apple's installer for the Command Line Tools.

**The web view.** `src/webview.rs` draws a kept page on an exact list of engine builds: on a Mac one pair, macOS 26.5.1 with WebKit 21624.2.5.11.4 (`PROVED_WEBKIT`), on Windows one WebView2 version. On Linux it needs the system's WPE WebKit with WPEPlatform, and a build not listed must first pass a proof on that machine (`src/wpe.rs`). Nothing is passed into a page while it runs: `evaluate` exists on a Mac and on Windows for the proof, in debug builds. Two small ways out were accepted for pages: WebRTC's STUN packets, and the empty connection a link opens.

**Room in the release.** `scripts/release.sh` refuses an archive over 26,214,400 bytes. The Linux x86_64 archive of v0.15.0 is 25,704,763 bytes, which leaves 509,637.

## 3. The proposal

A person writes one JavaScript file with a function `draw`. It gets the data and returns a list of rectangles, sprites and labels. They add it once in Settings → Plugins. footplate runs the file itself, with a small JavaScript engine built into footplate, in a child inside the cage. That child paints the list and answers in lines-v1, so everything after it (the frame check, the wagons, the chips, zoom, the bead drawer) is what a signed view has today.

### 3.1 What a person writes

The three forms, each as a first view: a square for each bead.

**(a) A script that answers in pixels**, here in Python. It ran as written against a hand-made request. It ignores zoom and pan.

```python
import json, struct, sys
for line in sys.stdin.buffer:
    r = json.loads(line); w, h, k = r["screen"]; W, H = round(w*k), round(h*k)
    if r["data"]: beads = [b for f in r["data"]["depots"][0]["flows"] for s in f["stages"] for b in s["beads"]]
    px = bytearray(b"\x18\x17\x16\xff" * (W*H)); wagons = []
    for n, b in enumerate(beads):
        x, y = 20 + n*30, 20; wagons.append([b["bead"], [x, y, 20, 20]])
        for row in range(int(y*k), int((y+20)*k)):
            px[(row*W + int(x*k))*4 : (row*W + int((x+20)*k))*4] = b"\xfa\xa2\x7a\xff" * int(20*k)
    head = json.dumps(dict(api="lines-v1", id=r["id"], size=[W, H], wagons=wagons, overflow=[], stations=[], lines=[])).encode()
    sys.stdout.buffer.write(struct.pack("<I", len(head)) + head + px); sys.stdout.buffer.flush()
```

**(b) A function that returns a drawing**, which I propose. It ran as written, outside footplate.

```js
function draw({ screen: [w, h], dark, data }) {
  const shapes = [{ rect: [0, 0, w, h], fill: dark ? "#161718" : "#f7f7f6" }];
  data.depots.flatMap((d) => d.flows).flatMap((f) => f.stages).forEach((stage, i) => {
    const x = 40 + i * 110;
    shapes.push({ label: stage.stage, at: [x + 10, h - 60] });
    stage.beads.forEach((b, n) =>
      shapes.push({ rect: [x, h - 90 - n * 26, 20, 20], fill: b.working ? "#4cc38a" : "#7aa2f7", bead: b.bead }));
  });
  return { shapes };
}
```

**(c) An HTML page in the web view.** This cannot run today; it assumes footplate would put the data in the document in the place of `{{lines}}`.

```html
<!doctype html>
<style>i { display: inline-block; width: 20px; height: 20px; margin: 3px; background: #7aa2f7 } .on { background: #4cc38a }</style>
<body><script>
  const { depots } = {{lines}};
  for (const stage of depots[0].flows.flatMap((f) => f.stages)) {
    const row = document.body.appendChild(document.createElement("p"));
    row.textContent = stage.stage + " ";
    for (const b of stage.beads) row.appendChild(document.createElement("i")).className = b.working ? "on" : "";
  }
</script>
```

**The pixel office in each form.** I wrote it whole in form (b): [`office.js`](2026-12-30-footplate-0xz4-own-lines-view/office.js), 51 lines with its own sprites. This is its frame with five beads at work and a sixth person walking in, painted by a small stand-in for the child, so without footplate's chips.

![Eight desks from above: five with a person typing, one person walking to a desk, two empty](2026-12-30-footplate-0xz4-own-lines-view/office.png)

| | (a) pixels | (b) a drawing | (c) HTML |
| --- | --- | --- | --- |
| The office | about 90 lines, I estimate: the same logic, plus painting, scaling and the wire format | 51 lines, written and run | about 60 lines, I estimate: the same logic on a `<canvas>` |
| Sprites | the script paints each pixel | rows of letters in the file; footplate paints them crisp | pictures as `data:` text, `image-rendering: pixelated` |
| Motion | the script does it all | two sprite frames, and `fps: 4` in the answer | the browser's own |
| What it cannot do | run without a language installed on the machine | slanted lines, curves, a font of its own | be clicked through to a bead without a new channel, or show on a machine whose engine is not proved |
| New in footplate | a way to find, mount and hold a foreign runtime on each system | a JavaScript engine and a small painter | a way to pass data into a running page, one to pass a click out, and a second page cage |

(b) is the smallest to build that also works on every Mac and Linux machine a signed view works on. It is also the simplest for a first view: ten lines, with no wire format. (c) is close for somebody who knows HTML and can draw far more. It has two faults here. A Mac's next system update takes the view away until a footplate release proves the new WebKit. And the STUN packets accepted on a Mac would let a page send bead ids out. Open question 1 puts the three to mckean.

**The whole of what `draw` gets and gives:**

- It is called with one object. `screen` is `[width, height]` in points and `dark` is the look. `time` is the seconds since the view opened. `data` is lines-v1's data, word for word. `data.depots` is a list, and a file should read all of it: it holds one depot or every depot, as the person chose in footplate (section 3.5). Nothing in the file can ask for more, and footplate never looks in the file for a setting.
- It returns `{ shapes, fps }`. `fps` is optional, 0 to 30; without it the picture stands still until the data changes.
- A shape is one of three, painted in order:
  - `{ rect: [x, y, w, h], fill: "#rrggbb" }`
  - `{ sprite: ["..kk..", …], colors: { k: "#rrggbb" }, at: [x, y], scale: 5 }`. Each letter is one art pixel, and a letter with no colour is clear.
  - `{ label: "text", at: [x, y] }`, which footplate draws as its own chip, 8 points under that place.
- `bead: "<id>"` on a rect or a sprite makes it a wagon.
- What the file keeps in its own variables stays while the view is open. The office keeps who sits where in this way.

Zoom and pan are done by the child, so `draw` never hears of the camera. An art pixel is painted as a whole number of screen pixels, at least one, so sprites stay crisp at any zoom. A sprite can then be a little larger or smaller than its place while the zoom is between two whole steps.

TypeScript is not taken as it is. Its answer is a type file, `lines.d.ts`, in the manual: with `// @ts-check` at the top an editor checks the JavaScript against it. Somebody who wants to write TypeScript compiles it to one file with their own tool.

### 3.2 Where it lives, and reloading

The file stays where the person keeps it, under any name ending in `.js`. In Settings → Plugins, **Add your own…** opens the system's file dialog. The file must be a regular file, not a link, of at most 256 KiB. footplate then shows what it is about to add:

```text
Add office to Lines?
~/views/office.js · 3 KB
Not signed by yardr. Add it only if you know where it came from.
It draws a picture from the lines and bead IDs of
  (•) the selected depot or flow     ( ) every depot
It cannot reach the network, your files or the yard.
                                                      [Cancel]  [Add]
```

The choice of depots is open question 5. Until its bead lands, the dialog has the words "the selected depot or flow" and no choice.

The view's name on the rail is the file's name without `.js`, cut to 12 characters. A second file of the same name is refused, with the first one's path.

**Add** does two things. It writes the view on a list on the disk, so that it is still under Lines tomorrow. And it approves the bytes that were shown, in footplate's memory, until footplate quits. The list never approves anything (section 3.3). So the first time a view is opened after footplate starts, the pane asks, and no child is started before the answer:

```text
Run office?
~/views/office.js · 3 KB · reads the selected depot or flow
Not signed by yardr. footplate asks once after each start, and again
when the file changes.
[Run it]   [Run each save until I close this view]
```

Each time a child is to be started, footplate reads the file once and compares it with what was approved. The bytes that were compared are the bytes that run: they go to the child through its pipe, so nothing can change them in between, and the child needs no access to any file of the person's. Where they differ from what was approved, the same question stands again. It adds the line "Changed since it was last run here" where the checksum on the list differs too. Neither button has the focus when the question appears, and `0`, which retries a failed view, does not answer it.

**Run it** approves the bytes footplate read when it asked, until it quits. A file saved between the question and the press is therefore asked about again. The second button is for working on the file: footplate looks at it twice a second while the pane is open and starts a new child on each change. That ends when the person leaves the view, changes its depots or quits, and is never kept on disk. It covers that one path and the depots the question named. A mistake in the file shows in the pane as the engine says it, for example `office.js:27: seats is not defined`, and the next save tries again.

### 3.3 Trust: what tells the two apart

| | Signed view | Own view |
| --- | --- | --- |
| Why it may run | yardr's release key signed these bytes | the person pressed a button in this run of footplate, for this path and these bytes, and chose these depots |
| Where that is kept | in the package, checked at every launch | in footplate's memory, until it quits; never on the disk |
| What is on the disk | the package, in `footplate/plugins/v1/` | a list, `footplate/own-views.json`, beside `plugins/`: path, depots, on or off, the checksum last approved |
| How it gets there | the catalog, or Install from file… | **Add your own…**, then **Add** |

**The rule that carries it.** Being on the list and being allowed to run are two things. The list says which names stand under Lines. An approval is made in footplate's memory by a press on **Add**, **Run it** or **Run each save**, and by nothing else. A child starts only for an approval that matches the path, the bytes and the depots.

One more press changes an approval that is already there: the choice of depots in the view's row in Settings (section 3.5). It is the person's own act on this machine, like the other three, so it is not asked about again:

- It puts the depots the person pressed into the approval for that path, and on the list. The path and the approved bytes stay as they were, so a file that has changed since still asks.
- Where the view has no approval in this run, it changes the list alone and approves nothing. The next opening asks, and names the new depots.
- It takes its value from the button that was pressed, never from what the list on the disk says at that moment.
- A child that is running is ended, and the next one starts with the new depots. It also ends **Run each save**, whose question named the old ones.

The same change made on the disk is not a press, and asks. It does not matter when a line got on the list or when footplate read it:

- footplate reads the list when it starts, and again before each change that it writes itself.
- A line that appears while footplate is running is not looked for. Once it is read, at either of those times, it has no approval, so it is a name and a question like any other line after a start.
- A line whose path or depots no longer match the approval in memory asks again.
- A line that footplate copies when it writes the list gains nothing by that.

**What this stands against.**

| Who | What they can do | What comes of it |
| --- | --- | --- |
| Something fetched, mailed, saved from a letter, or sent by a yard | be a file on the disk | Nothing. footplate looks in no folder, and no link, flag, drop onto the window, yard call or yard event adds or names a view. |
| An agent or another program running as the person, that writes files | change the `.js` file, write `own-views.json`, or start `footplate --view-draw` itself | A changed file asks again. The mode runs a script only in the cage (section 3.4), and shows it nowhere. A forged line puts a name under Lines, and opening it shows the question with the real path and depots. Nothing runs under Lines without a press. |
| The same, while **Run each save** is on | change that one file | It runs, in the cage, until the view is closed. The person's press for that path is the act that allows it. |
| A program that presses the button itself, reads or writes footplate's memory, or puts another program in footplate's place | all that a person at this machine can do | **Not stopped.** On a Mac, pressing buttons in another program needs the Accessibility permission. Under X11 any program of the session can do it. Open question 4 (c) covers part of this. |

The last row is where the promise ends. Such a program already has the person's files, network and yard. A caged picture gives it nothing it lacks.

A press proves that somebody pressed, not that they read. The question therefore says only what footplate has just seen for itself: the path, the size, the depots and that nobody signed it. It never says "you added this", since that would come from a file an agent can write. The path is drawn whole, however long, with control and direction-changing characters written out, since whoever forged a line chose it. "Changed since it was last run here" comes from that file too. It is a hint: its absence proves nothing.

**What keeps the two kinds apart in the window:**

1. A `.fpview` never becomes an own view, and a `.js` file never becomes a signed one. **Install from file…** still takes signed packages alone.
2. In Settings own views stand under a heading of their own, **Your own views**, each with its path, its depots and "Not signed by yardr". One with no approval in this run adds "Waits for your press". The line "Signed by yardr" moves from the top of the section to the signed views it is true of.
3. In the pane's head, "Your own · not signed" stands beside the title.

### 3.4 The cage, and the runtime

The runtime is footplate. `rquickjs` (0.15.0) carries QuickJS, a small JavaScript engine in C, inside the crate. Nothing is looked for on the machine, so the Mac's `python3` and signature problems do not arise: the program in the cage is footplate's own signed one, and the person's file is data to it. QuickJS interprets and does not make machine code at run time, so the Mac's hardened runtime needs no new entitlement.

The engine is given no way out of itself. In my trial build, `fetch`, `require`, `process`, `setTimeout`, `console`, `std` and `os` were all undefined. It is still run in a child inside the cage, because an engine in C reading a file somebody wrote can have a hole, and because a child can be ended.

**The engine never runs outside the cage in a program we ship.** `--view-draw` is a flag anybody can type, so the cage cannot depend on the window having started the child. The mode makes sure of it itself, before it reads the first byte of its input, and ends with an error where it cannot. No variable or second flag turns this off, in a debug build either. In the code, the engine is made only from a value called `Held`, and only the function that has just made sure of the cage can give one; tests have their own, which is not compiled into a program. No release contains the engine before it contains this (section 6, beads 1 and 2).

- **On a Mac** the child is footplate started as `--view-draw`. Before any thread starts it closes every open file but its three pipes and the one it reports to the host on, as `trampoline` does today. It then puts itself under a profile of `(version 1)(deny default)` and nothing more, so it is held whoever started it. It does not turn into another program afterwards, so the profile does not even allow starting one. I tried this on this Mac (macOS 26.5.1) with a small program holding the engine: the engine ran, and reading `/etc/hosts`, connecting out and starting `/bin/echo` were each refused. footplate itself links far more than that program, so bead 2 must show the same for the real one. The host's check before the first request stays, without a scratch directory to find readable.
- **On Linux** the child is footplate's own program, mounted read-only as `/view/render` in the bubblewrap call that exists, started with `--view-draw`, and with no `gpu`. bubblewrap holds it from outside, so here the mode looks at where it is and refuses anywhere else: the only network interface must be `lo`, and `/` must hold nothing but the directories the call mounts. I tried both looks with a small program and today's bubblewrap call in a Debian 13 container, on ARM. Inside, it saw `lo` and the seven directories `dev`, `home`, `lib`, `proc`, `tmp`, `usr` and `view`, with only an empty `/home/view` under `/home`. Outside, it saw `eth0` too, and `/etc`, `/root` and the rest. An x86_64 system adds `lib64`, which the call mounts as well. Somebody could build a place that looks the same with commands of their own, but whoever can do that can already run any program as the person.
- **In both** the script has 64 MB of memory and one second for a call of `draw`. The engine stops it there and the pane says so. The 15-second limit of today stands behind that.

What the engine costs, measured: `draw` for the office took 0.1 ms, and a whole frame at 1088 by 816 points on a Retina screen, painting included, under 1 ms after the first, on this Mac. Those times leave out the pipe. The engine's C code alone, built for Linux x86_64 and compressed, is 371,200 bytes when built for size and 520,079 when built for speed. Only the first fits in the 509,637 bytes left in the Linux archive, with about 138,000 to spare for the crate around it and the rest of the change. The first bead therefore starts by measuring the real archive.

`boa`, an engine written in Rust, would avoid the C code. Its trial build was about 3 MB larger compressed than the same program without it, so it cannot fit.

### 3.5 What it may read

The same lines-v1 data as a signed view, with the permissions `rail.view`, `selection.read`, `lines.read`, `beads.read` and `beads.open`, fixed and not asked for in the file. There is no `gpu`. The child only answers; it cannot ask for anything. Every depot in place of the selected one is the one step past what a signed view reads, and it happens only where the person chose it (open question 5).

**Is that enough for the office?** For the depot that is selected, yes. `working` is true for a bead that an agent's or a command's session has claimed (yardr, `internal/store/flowsboard.go`), so one figure for each such bead is one for each session at work, and the bead's id is there for the chip. The title comes up under the pointer, from footplate. `taken` does not serve: it counts a group's sessions over the whole yard, on every stage that group serves, and names no bead.

Three kinds of session are missing: those of other depots, those of the crew (the yardmaster has no bead claimed), and any that has no bead. The first is the one that shows, since an office of eight desks is meant for the whole yard. `data.depots` is already a list, and footplate already holds every depot (`Model::depots`), so this needs no new field, only more entries in that list.

**Who chooses the depots.** The person does, in footplate: at **Add**, and later in the view's row in Settings. The choice is kept on the list as `"depots": "selected"` or `"every"`, and a line without it reads as `"selected"`. The host fills `data.depots` by it before `draw` is ever called. The script is told nothing beyond the entries it gets. `office.js` goes over `data.depots` whatever its length, so the same file, unchanged, draws one depot or the yard; its first line tells the reader which to choose. With more than eight sessions, the ninth waits for a free desk.

One more field, `worker`, would let a figure keep its looks from one bead to the next; I would leave it until somebody misses it.

### 3.6 Systems

- **Apple silicon Macs and x86_64 Linux**: both, from the first version. Linux needs bubblewrap, as signed views do, and the pane says so in today's words where it is missing.
- **Linux on ARM** takes the same code. It is offered once the cage proof has run there.
- **Intel Macs** have no views today (`plugins::supported`). Nothing in this design needs Apple silicon, but nobody has proved the cage there, so they stay out.
- **Windows** has no cage for a view at all. The engine and the painter would run there as they are. What is missing is a launcher: a child in an AppContainer (Windows' own sandbox for a process) with no capabilities, in a job object that limits its memory and ends it with the window, and a check that it is held before the first request. Until there is one, **Add your own…** is not shown on Windows.

## 4. Left out

- **A folder that footplate watches for new views.** Anything that can write a file could then add one, which question 3 of the bead rules out.
- **A warning for downloaded files.** A Mac marks files a browser or Mail saved, but not one an agent wrote, so having no mark would read as "safe" when it is not.
- **SVG as the answer.** It is known to many, but it would need a parser for a large format in the cage and has no crisp sprites or wagons without rules of our own on top.
- **Slanted lines, circles, curves, fonts and sound.** Three shapes make the office and a track plan. Each further shape can be added without changing a file that exists.
- **A setting inside the file**, such as which depots it wants. footplate would have to run or parse the file before the person agreed to it, and a later save could widen what the view reads.
- **A file in several parts (`import`), packages from npm, and `console.log`.** One file is what one checksum covers.
- **Sharing an own view.** Another person adds the file themselves. Views that yardr offers stay signed.
- **Any change to signed views**, their catalog or their cage.

## 5. Open questions

**1. What does a person write?**

- (a) A script in any language that answers in pixels. It is what lines-v1 has now. It costs a runtime found and opened to the cage on each machine, and the longest file.
- (b) One JavaScript file that returns shapes. It costs an engine of about 370 KB in the release, and views can draw only what footplate knows.
- (c) An HTML page. The most freedom. It costs two new channels in the page cage, it goes away on a Mac at each system update until a release proves the new one, and it can leak through STUN.

I would take (b).

**2. Where does the file live?**

- (a) Wherever the person keeps it, chosen once in Settings. It costs a trip to Settings for each view.
- (b) In a folder footplate knows, where each new file waits for a press before it runs. It saves the file dialog, and shows in Settings whatever any program put there.

I would take (a).

**3. What happens when the file changes?**

- (a) Each change waits for a press. The strictest, and tiresome while drawing sprites.
- (b) As (a), with **Run each save** until the view is closed. While that is on, an agent's change to the file runs with no press of its own: the person's one press stands for every save until the view closes.
- (c) A file once added always runs as it stands. The easiest, and then anything that can write the file decides what runs, on any day. This breaks what the bead asks.

I would take (b).

**4. What lets an added view run after footplate starts again?** The bead asks that nothing written by an agent can land as the person's own view without the person's own act on that machine. Agents run as the person's own user, so they can write any file footplate keeps.

- (a) The list on the disk. A view once added runs with no more presses until its file changes. **This is an exception to what the bead asks, and picking it accepts the exception:** an agent that writes a line with a path and a checksum has footplate run bytes of its choosing, in the cage, under a name of its choosing, as soon as somebody opens that view.
- (b) A press in this run of footplate, as section 3.3 describes. It keeps what the bead asks against everything that can write files. It costs one press for each own view after each start, for good, and it does not stop a program that can press buttons.
- (c) As (b), with the system's unlock in place of the press (Touch ID or the password on a Mac, polkit on Linux, through `src/unlock.rs`). The system asks and not footplate, so a program that presses buttons also needs the finger or the password. It still does not stop one that knows the password, or that reaches footplate's memory. It costs a password or a finger each time. A machine without the unlock falls back to the press, and is then no better than (b).
- (d) The list signed with a key in the Mac's Keychain that only footplate may use. No press after a start. Linux has nothing alike, so there it would still be (a) or (b), and the two systems would differ.

I would take (b). It is the cheapest option that keeps the bead's words on both systems.

**5. Which depots does an own view get?** The bead asks for the same data as today and nothing more. Today a view gets the selected depot or flow. The office wants the yard, so (b) and (c) go past the bead's words and are mckean's to allow.

- (a) The selected depot or flow, for every own view. The office shows one depot's sessions.
- (b) Every depot, for every own view. The office shows the yard. The selection no longer changes the picture, which a track plan needs.
- (c) The person chooses for each view, at **Add** and later in Settings. (a) is what stands chosen. It costs a choice in the dialog and one field on the list. The file has no part in it, so no edit of the file can widen what it reads.

I would take (c), as a bead of its own after the first version.

**6. How do pictures come in?**

- (a) As rows of letters in the file. One file, nothing to decode, good up to about 32 by 32.
- (b) Also as PNG files beside it, for somebody who draws in a pixel editor. It costs a decoder in the child, a checksum over several files, and a folder in place of a file.

I would take (a) first, and (b) when somebody has a PNG they want in.

## 6. The beads it would become

They are written for the picks I would take. Beads 1 to 4 are the first version, in this order, each depending on the one before. All of them go to security review: each touches a file on `.yardr/security_paths` (`Cargo.toml`, `src/view_cage.rs`, `src/plugins.rs`, `src/window/renderer.rs`), or adds one that belongs there and adds its line.

**1. The engine and the painter, in tests alone.** The smallest first piece. Nothing a person can start contains it.
- Goal: a module that takes a script and lines-v1 requests, runs `draw`, paints rects and sprites, and answers in lines-v1: wagons, stations from labels, `motion` over the whole pane where `fps` is above 0. It keeps the last data for the requests that send none. `read_header` takes two optional fields more, `fps` and `error`. The module, `src/view_draw.rs`, is declared under `#[cfg(test)]`, and `rquickjs` stands under the dev-dependencies for macOS and Linux. There is no flag in `main`, in a debug build either.
- Where to look: `src/window/renderer.rs` (`Header`, `read_header`), `docs/line-views.md`, `Cargo.toml` (`[dev-dependencies]`), `scripts/release.sh` (`site_limit`), this document's `office.js`.
- Done when: tests cover each shape at scales 1 and 2, zoom, a script that throws, one that never ends, and one that takes too much memory; `office.js` is a fixture whose frame has a wagon for each of six beads at work; the tests evaluate only scripts of this repository; `rquickjs` is pinned, with `rquickjs-sys` built for size; `cargo tree -e normal` names no `rquickjs` for the Mac or for Linux; a `linux.yml` run passes. The size is measured first: in a temporary worktree, with the module and the dependency moved into the program and never committed, the Linux x86_64 archive is under 26,214,400 bytes, and the note gives the number. If it is not, the bead stops there and says by how much.

**2. `footplate --view-draw`, in the cage from its first commit.** Depends on 1.
- Goal: the engine enters the program and its cage with it, in one commit. `--view-draw` is answered first in `main`, before any thread. It makes sure that it is held, as section 3.4 says, then reads the script as its first line (a JSON string) and lines-v1 requests after it. The host's side starts it under the Seatbelt profile that allows nothing, or under bubblewrap with footplate's program as `/view/render`, checks it before the first byte is sent, and refuses in words where either cannot be had. Nothing in the window starts it yet. A Windows build has neither the mode nor the engine.
- Where to look: `main` in `src/main.rs` (`view_cage::dispatch` runs first there today); `launch`, `trampoline`, `close_others`, `Checks` in `src/view_cage.rs`; `linux::command` in `src/plugins.rs`; `scripts/test-view-cage-mac.py`, `scripts/proof-view-linux.sh`; `NOTICE`.
- Done when, with the release build of the real program:
  - started by the host, the engine draws a frame, and the child cannot read the home directory, connect out or, on the Mac, start a program; the host refuses a child that is not held;
  - started by hand on a Mac, with nothing sent to it, `sandbox_check` says that it is held and may not connect out; where the profile cannot be applied (a process that already has one, as under `sandbox-exec`, is refused a second) it ends with an error and its input unread;
  - started by hand on Linux, outside bubblewrap, it ends with an error and its input unread, also when a whole script and request are waiting in the pipe;
  - no way to make a `Held` is compiled in but those two, which a reviewer can see in `src/view_draw.rs`.

  Both proof scripts hold these cases, and their outputs from an Apple silicon Mac and an x86_64 Linux machine are on the note, with the size of the archive.

**3. Add your own… in Settings, the list and the approvals.**
- Goal: `own-views.json`; adding, removing and the switch; the approvals in memory (path, SHA-256), made by the three presses of section 3.3. The fourth, on the depots, comes with bead 5; until then nothing about depots is written to the list or read from it. "Signed by yardr" moves to the signed views. An own view stands on the rail after the signed ones. Until bead 4 its pane says that it cannot be drawn yet. Every view reads the selected depot or flow, and the dialog says so.
- Where to look: `src/window/plugin_settings.rs`, `src/window/views.rs`, `root`, `read` and `installed` in `src/plugins.rs`, `confirm_popover` in `src/window/agents.rs`. The list and the approvals go in a module of their own, `src/own_views.rs`, where reading the list has no way to make an approval. It shows, so it reads the design system first.
- Done when: tests show that a link, a file over the limit and a second file of the same name are refused, that a `.js` file through Install from file… is refused, and that the store under `plugins/v1` never gains an own view. Tests show that **Add** approves the bytes shown, and that these have no approval: a line read at a start, with a right checksum too; a line written to the file while footplate runs, and read in at the next change in Settings; a line whose path was changed. A test shows that a path with a line break or a direction-changing character is drawn written out. Shots of the section and the dialog in light and dark are on the note; `docs/window.md` has the section.

**4. An own view in the Lines pane.**
- Goal: open it as a signed view opens, from the bytes that were compared, and only with an approval; the question with its two buttons where there is none; the script's error in the pane; "Your own · not signed" in the head; `fps` obeyed.
- Where to look: `Worker::start` in `src/window/renderer.rs`; `Panel::start`, `sync_panel`, `animate`, `next_frame`, the `FitLine` action (the key `0`) and `view_pane` in `src/window/line_view.rs`.
- Done when: tests count the children started and show none for a view with no approval, whether it is opened from the rail, by the bracket keys or by Tab, and none after `0`; that a press starts one; that a changed file starts none without a press, also one changed between the question and the press; that **Run each save** ends with the view and does not outlive a restart; and that an `error` header is refused from a signed view. `office.js` runs in a shot state on a Mac and on Linux, and the question has a shot in light and dark. `docs/line-views.md` gains "Your own view" with the ten-line example, the office and `lines.d.ts`.

**5. Every depot, where the person chose it** (open question 5). Depends on 4.
- Goal: the choice in the **Add** dialog and in the view's row in Settings, kept as `depots` on the list and as part of the approval, by the rule in section 3.3: a press in Settings changes the approval in memory, a change on the disk does not. With `every`, `data.depots` has an entry for each depot with a flow that has stages, in the order of `Model::depots`; the pane's title is the view's name; and selecting another depot neither changes the picture nor resets the zoom.
- Where to look: `snapshot` (it takes one depot today), `selection`, `Shown` (its `depot` and `row` decide when a new frame is due) and `sync_panel` in `src/window/line_view.rs`. `sync_panel` takes the picture down at each change of the data, which will be more often with every depot, so look at that for flicker. `src/own_views.rs` from bead 3.
- Done when: a test with two depots shows that the working beads of both arrive and that both can be opened, that a change in the depot not selected asks for a new frame, and that a view with `selected`, or with no `depots` on its line, still gets one depot. Tests on the approval, each counting the children started: changed in Settings on an approved view, in either direction, the running child ends and the next starts with the new depots and no question; changed in Settings on a view with no approval in this run, no child starts and the question names the new depots; changed in Settings while the file has also changed, the question stands; changed in Settings while **Run each save** is on, the next save asks; changed to `every` on the disk alone, the question stands, also when footplate reads that line because the person changed another view in Settings. A test shows that a file with `const depots = "all"` in it gets no more than was chosen. `office.js` is unchanged, and a shot shows it with sessions of two depots.

A sixth, PNG sprites, is filed only on pick 6 (b), and a Windows launcher only when somebody on Windows asks.
