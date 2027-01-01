/* The two phones on LeoShare's panel, back to back. They come together, stay a
   while, and come apart again, until there's really another phone. From then
   on they stay together, and leo-glass.ts shows them under its light. */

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

/** `ring`: seconds since they touched, for the ripples that spread from between them. */
const paint = (c: CanvasRenderingContext2D, gap: number, yaw: number, item: number, ring: number, accent: string) => {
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
  for (const side of [-1, 1]) {
    const middle = side * (5 + gap);
    for (let i = 0; i <= 10; i++) fill(BODY, middle + (i / 10 - 0.5) * 9, i === 0 || i === 10 ? "#76767d" : i === 5 ? "#55555b" : "#3d3d42");
    if (side < 0) {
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
      continue;
    }
    for (const [points, color] of SCREEN) fill(points, middle + 4.8, color);
    c.globalAlpha = item;
    for (const [points, color] of ITEM) fill(points, middle + 4.8, color);
    c.globalAlpha = 1;
  }
};

/** When they start to come together, touch, come apart and are apart again, in seconds. */
const STARTS = 0.7;
export const MEETS = 2.3;
const PARTS = 4.1;
const APART = 5.5;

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
  let clock = 0.35;
  let touched = false;
  let pressed = 0;
  let held = false;
  /** When the ripples began. */
  let rung = -Infinity;
  const accent = getComputedStyle(canvas).getPropertyValue("--accent").trim() || "#4cc38a";
  let frame = 0;
  const draw = (ms: number) => {
    began ||= ms;
    const step = now ? clamp((ms - now) / 50) * 0.05 : 0;
    now = ms;
    if (touched) {
      // Apart again, they turn back from where they are.
      if (clock > PARTS) clock = MEETS - (clock - PARTS) * ((MEETS - STARTS) / (APART - PARTS));
      // Still far apart, they hurry.
      clock = Math.min(MEETS, clock + step * (clock < 1.8 ? 4 : 1));
    } else if (!standing()) {
      if (clock < MEETS && clock + step >= MEETS) rung = ms;
      clock += step;
      if (clock > APART + 0.4) clock = STARTS - 0.4;
    }
    const meet = clock > PARTS ? 1 - soft(part(clock, PARTS, APART)) : soft(part(clock, STARTS, MEETS));
    const item = clock > PARTS ? soft(part(clock, PARTS + 0.5, APART)) : 1 - soft(part(clock, MEETS - 0.15, MEETS + 0.2));
    const since = pressed ? (ms - pressed) / 1000 : touched ? 0 : clock - MEETS;
    const zoom = size * (1 - (since > 0 ? Math.sin(clamp(since / 0.34) * Math.PI) * 0.02 : 0));
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.clearRect(0, 0, canvas.width, canvas.height);
    c.setTransform(sharp * zoom, 0, 0, sharp * zoom, canvas.width / 2, canvas.height / 2);
    paint(c, mix(38, 0, meet), -0.72 - 0.05 * Math.sin(((ms - began) / 1000) * 1.1), touched && pressed ? Math.min(item, 1 - soft(part(since, -0.15, 0.2))) : item, (ms - rung) / 1000, accent);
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
      clock = PARTS;
    },
    hold: (on) => void (held = on),
    stop: () => cancelAnimationFrame(frame),
  };
}
