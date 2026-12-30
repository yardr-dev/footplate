// Eight desks. Whoever works on a bead sits at one. For the whole yard, choose "every depot" when you add it.
const ink = { k: "#2b2233", w: "#a8703f", W: "#c58b53", g: "#59606e", b: "#1d2a3a",
  s: "#7ee0c3", h: "#4a2f27", f: "#f0b98d", r: "#d9694a", c: "#39465e" };
const desk = [
  "kkkkkkkkkkkkkkkkkkkkkk",
  "kWWWWWWkkkkkkkkWWWWWWk",
  "kWWWWWWkbbbbbbkWWWWWWk",
  "kWWWWWWkbbbbbbkWWggWWk",
  "kWWWWWWkkkkkkkkWWggWWk",
  "kWWWWWWWWggggWWWWWWWWk",
  "kWWWWWggggggggggWWWWWk",
  "kwwwwwwwwwwwwwwwwwwwwk",
  "kkkkkkkkkkkkkkkkkkkkkk"];
const lit = desk.map((row, i) => (i === 2 || i === 3 ? row.replace("bbbbbb", "sbssbs") : row));
const chair = ["..cccccc..", ".cccccccc.", ".cccccccc.", "..cccccc..", "....cc...."];
const person = [
  ["..f..kkkk..f..", "..fkkhhhhkkf..", "..rkhhhhhhkr..", "..rkhhhhhhkr..",
   "..rrkhhhhkrr..", "...rrkkkkrr...", "...rrrrrrrr...", "...krrrrrrk...", "....kccck....."],
  ["...f.kkkk.f...", "...fkhhhhkf...", "..rkhhhhhhkr..", "..rkhhhhhhkr..",
   "..rrkhhhhkrr..", "...rrkkkkrr...", "...rrrrrrrr...", "...krrrrrrk...", "....kccck....."]];
const seats = new Array(8).fill(null);

function draw({ screen: [w, h], time, data }) {
  const now = data.depots.flatMap((d) => d.flows).flatMap((f) => f.stages)
    .flatMap((s) => s.beads).filter((b) => b.working).map((b) => b.bead);
  seats.forEach((s, i) => {                       // whoever is done gets up
    if (s && !s.left && !now.includes(s.bead)) s.left = time;
    if (s && s.left && time - s.left > 1) seats[i] = null;
  });
  for (const bead of now) {                       // whoever is new takes a free desk
    const free = seats.indexOf(null);
    if (free >= 0 && !seats.some((s) => s && s.bead === bead)) seats[free] = { bead, came: time };
  }
  const shapes = [{ rect: [0, 0, w, h], fill: "#e8d9b8" }];
  const px = Math.max(1, Math.floor(Math.min(w / 140, h / 80)));   // one art pixel
  seats.forEach((s, i) => {
    const x = Math.round(w / 2 + ((i % 4) - 2) * 33 * px) + 5 * px;
    const y = Math.round(h / 2 + (i < 4 ? -34 : 4) * px);
    const put = (sprite, dx, dy, more) =>
      shapes.push({ sprite, colors: ink, at: [x + dx * px, y + dy * px], scale: px, ...more });
    const seated = s && !s.left && time - s.came > 1;
    put(seated ? lit : desk, 0, 0);
    put(chair, 6, 15);
    if (!s) return;
    const away = s.left ? time - s.left : Math.max(0, 1 - (time - s.came));   // 0 at the desk
    const frame = Math.floor(time * 4 + i) % 2;
    put(person[frame], 4, 8 + Math.round(away * 10), { bead: s.bead });
    if (seated) shapes.push({ label: s.bead, at: [x + 11 * px, y + 19 * px] });
  });
  return { shapes, fps: seats.some((s) => s) ? 4 : 0 };
}
