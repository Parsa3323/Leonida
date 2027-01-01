/* The two phones on LeoShare's panel, back to back. They meet, the server goes
   from one into the other, and the pair turns around to show it arrived. By
   then the second phone is where the first one was, so it starts over unseen.
   Once there's really another phone they stay together, and leo-glass.ts
   shows them under its light. */

type Point = [number, number];
const clamp = (x: number) => Math.min(1, Math.max(0, x));
const mix = (a: number, b: number, k: number) => a + (b - a) * k;
const part = (t: number, a: number, b: number) => clamp((t - a) / (b - a));
const soft = (x: number) => x * x * x * (x * (x * 6 - 15) + 10);

/** A rounded box around 0, as corners to draw through. */
const shape = (w: number, h: number, r: number, x = 0, y = 0): Point[] =>
  [[w / 2 - r, -h / 2 + r, -90], [w / 2 - r, h / 2 - r, 0], [-w / 2 + r, h / 2 - r, 90], [-w / 2 + r, -h / 2 + r, 180]].flatMap(([cx, cy, from]) =>
    Array.from({ length: 9 }, (_, i): Point => {
      const a = ((from + i * 11.25) * Math.PI) / 180;
      return [cx + r * Math.cos(a) + x, cy + r * Math.sin(a) + y];
    }),
  );
const BODY = shape(124, 258, 22);
const SCREEN: [Point[], string][] = [[shape(118, 252, 19), "#0b0b0d"], [shape(7, 7, 3.5, 0, -112), "#000"], [shape(88, 23, 11.5, 0, 104), "#202023"]];
/** The card on its screen, which leaves it as they meet. */
const ITEM: [Point[], string][] = [
  [shape(92, 34, 10, 0, -8), "#38383d"], [shape(17, 4.4, 0.8, -31, -12.2), "#111"], [shape(17, 4.4, 0.8, -31, -8), "#d00"],
  [shape(17, 4.4, 0.8, -31, -3.8), "#ffce00"], [shape(38, 4.5, 2, 5, -12), "#d8d8da"], [shape(24, 3.6, 1.6, -2, -3.6), "#77777d"],
];
const TILT = 0.13;

/** CSS's cubic-bezier. */
const bezier = (x1: number, y1: number, x2: number, y2: number) => (x: number) => {
  if (x <= 0 || x >= 1) return clamp(x);
  const at = (a: number, b: number, t: number) => 3 * (1 - t) * (1 - t) * t * a + 3 * (1 - t) * t * t * b + t * t * t;
  let [low, high] = [0, 1];
  for (let i = 0; i < 16; i++) {
    const t = (low + high) / 2;
    if (at(x1, x2, t) < x) low = t;
    else high = t;
  }
  return at(y1, y2, low);
};
const spreads = bezier(0.2, 0.6, 0.3, 1);
const fades = bezier(0.25, 0.1, 0.25, 1);
const AROUND = Array.from({ length: 73 }, (_, i): Point => [Math.cos((i * Math.PI) / 36), Math.sin((i * Math.PI) / 36)]);
/** When each ripple starts once they touch, and how strong it is. */
const RIPPLES = [[0.06, 0.9], [0.45, 0.5]];
const RINGS_FOR = 1.95;

/** What's on a phone's screen: how much of it shows, and how big it is. */
type Item = { seen: number; size: number };
/** `items`: on the phone that gives and on the other. `ring`: seconds since they touched, for the ripples that spread from between them. */
const paint = (c: CanvasRenderingContext2D, gap: number, yaw: number, items: [Item, Item], ring: number, accent: string) => {
  const ca = Math.cos(yaw), sa = Math.sin(yaw), ct = Math.cos(TILT), st = Math.sin(TILT);
  const trace = (points: Point[], z: number) => {
    c.beginPath();
    for (const [x, y] of points) {
      const deep = -x * sa + z * ca;
      const k = 1000 / (1000 - deep * ct - y * st);
      c.lineTo((x * ca + z * sa) * k, (y * ct - deep * st) * k);
    }
    c.closePath();
  };
  const fill = (points: Point[], z: number, color: string) => {
    trace(points, z);
    c.fillStyle = color;
    c.fill();
  };
  // From the back to the front, whichever way they're turned.
  const near = ca >= 0 ? 1 : -1;
  for (const side of [-near, near]) {
    const middle = side * (5 + gap);
    for (let i = 0; i <= 10; i++) fill(BODY, middle + near * (i / 10 - 0.5) * 9, i === 0 || i === 10 ? "#76767d" : i === 5 ? "#55555b" : "#3d3d42");
    const face = middle + side * 4.8;
    // Only from the side it's on. The second one's is turned around.
    if (side * 1000 * ct * ca > side * face) {
      const turned = (points: Point[], size = 1, mid = 0) => points.map(([x, y]): Point => [x * side * size, mid + (y - mid) * size]);
      for (const [points, color] of SCREEN) fill(turned(points), face, color);
      const { seen, size } = items[side > 0 ? 0 : 1];
      c.globalAlpha = clamp(seen);
      if (seen > 0) for (const [points, color] of ITEM) fill(turned(points, size, -8), face, color);
      c.globalAlpha = 1;
    }
    if (side === near) continue;
    for (const [from, strength] of RIPPLES) {
      const t = ring - from;
      if (t <= 0 || t >= 1.47) continue;
      const wide = mix(0.35, 2.3, spreads(t / 1.47));
      trace(AROUND.map(([x, y]): Point => [x * 83 * wide, y * 83 * wide]), 0);
      c.globalAlpha = strength * (t < 0.13 ? spreads(t / 0.13) : 1 - fades((t - 0.13) / 1.34));
      c.strokeStyle = accent;
      c.lineWidth = 2.2 * wide;
      c.stroke();
    }
    c.globalAlpha = 1;
  }
};

/** One time around, in seconds, and when in it things happen. */
const ROUND = 6.4;
const at = (part: number) => part * ROUND;
const MEETS = at(0.28);
const TURNS = at(0.48);
const PARTS = at(0.8);
const comes = bezier(0.6, 0, 0.2, 1);
const goes = bezier(0.4, 0, 0.2, 1);
const turns = bezier(0.65, 0, 0.25, 1);
const sinks = bezier(0.5, 0, 0.9, 0.4);
const rises = bezier(0.2, 1.3, 0.4, 1);
const YAW = -0.72;
const GAP = 65;

export interface Phones {
  canvas: HTMLCanvasElement;
  draw: (ms: number) => void;
  /** There's another phone: they come together and stay. */
  touch: () => void;
  /** They press against each other, as the light appears. */
  press: (ms: number) => void;
  /** It's gone again. */
  part: () => void;
  /** The glass draws them from now on, or no longer does. */
  hold: (on: boolean) => void;
  stop: () => void;
}

/** `standing`: saving power, so they stand still until they're needed. */
export function phones(canvas: HTMLCanvasElement, standing: () => boolean): Phones {
  const c = canvas.getContext("2d")!;
  const box = canvas.getBoundingClientRect();
  const sharp = Math.min(devicePixelRatio || 1, 2.5);
  const wide = canvas.offsetWidth || box.width;
  const high = canvas.offsetHeight || box.height;
  canvas.width = Math.round(wide * sharp);
  canvas.height = Math.round(high * sharp);
  const size = Math.min(1.08, (high - 44) / 300);
  let began = 0;
  let now = 0;
  /** Where they are in coming together and apart, in seconds. */
  let clock = 0.25;
  let touched = false;
  let pressed = 0;
  /** When it was gone again, and the server comes back onto its screen. */
  let parted = -Infinity;
  /** How much of the server shows, which only gets less until it's gone again. */
  let left = 1;
  /** They move a little by themselves, but only under the light. */
  let alive = 0;
  let held = false;
  /** When the ripples began. */
  let rung = -Infinity;
  const accent = getComputedStyle(canvas).getPropertyValue("--accent").trim() || "#4cc38a";
  let frame = 0;
  const draw = (ms: number) => {
    began ||= ms;
    const step = now ? clamp((ms - now) / 50) * 0.05 : 0;
    now = ms;
    alive = clamp(alive + (touched ? step : -step) * 1.5);
    if (touched) {
      // Together, seen as they are now: before they turn, or having turned, which looks the same. They hurry there.
      const to = clock < TURNS ? Math.max(clock, MEETS) : PARTS;
      const by = step * (clock < at(0.24) || clock > TURNS ? 4 : 1);
      clock = clock < to ? Math.min(to, clock + by) : Math.max(to, clock - by);
    } else if (!standing()) {
      if (clock < MEETS && clock + step >= MEETS) rung = ms;
      clock = (clock + step) % ROUND;
    }
    const meet = clock < PARTS ? comes(part(clock, at(0.06), MEETS)) : 1 - goes(part(clock, PARTS, at(0.97)));
    const yaw = YAW - Math.PI * turns(part(clock, TURNS, at(0.82))) - alive * 0.05 * Math.sin(((ms - began) / 1000) * 1.1);
    const sunk = sinks(part(clock, at(0.3), at(0.42)));
    const risen = rises(part(clock, at(0.62), at(0.74)));
    const since = pressed ? (ms - pressed) / 1000 : 0;
    left = pressed ? Math.min(left, 1 - soft(part(since, -0.15, 0.2))) : Math.max(left, soft(part((ms - parted) / 1000, 0.5, 1.4)));
    const zoom = size * (1 - (since > 0 ? Math.sin(clamp(since / 0.34) * Math.PI) * 0.02 : 0));
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.clearRect(0, 0, canvas.width, canvas.height);
    c.setTransform(sharp * zoom, 0, 0, sharp * zoom, canvas.width / 2, canvas.height / 2);
    const items: [Item, Item] = [{ seen: (1 - sunk) * left, size: mix(1, 0.35, sunk) }, { seen: risen * left, size: mix(0.35, 1, risen) }];
    paint(c, mix(GAP, 0, meet), yaw, items, (ms - rung) / 1000, accent);
  };
  const run = (ms: number) => {
    frame = requestAnimationFrame(run);
    if (!held && (!now || touched || !standing())) draw(ms);
  };
  frame = requestAnimationFrame(run);
  return {
    canvas,
    draw,
    touch: () => void (touched = true),
    press(ms) {
      pressed = ms;
      if (ms - rung > RINGS_FOR * 1000) rung = ms;
    },
    part() {
      if (!touched) return;
      touched = false;
      pressed = 0;
      parted = now;
      // Having turned looks the same, and from there they come apart.
      if (clock >= MEETS && clock < TURNS) clock = PARTS;
    },
    hold: (on) => void (held = on),
    stop: () => cancelAnimationFrame(frame),
  };
}
