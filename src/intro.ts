import { feel, isPhone } from "./haptics";

/**
 * Phones: the opening screen's helmet has no opening of its own yet. A heavy T
 * falls into it and becomes it. Only the very first time Leonida opens.
 *
 * On its own, so it can go again: this file, its lines in main.tsx,
 * "forge" in VpnPlugin.kt, ic_splash_first.xml with its theme, and what
 * MainActivity tells about it.
 */

/** The helmet without its opening. */
const FILLED = new Path2D("M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 158 219.3H98a8 8 0 0 1-5.66-2.34L52.7 177.3A16 16 0 0 1 48 166z");
/** The opening. */
const TEE = new Path2D("M90 128H166a18 18 0 0 1 18 18v6a12 12 0 0 1-12 12H150V219.3H106V164H84a12 12 0 0 1-12-12v-6a18 18 0 0 1 18-18z");
/** The helmet around its opening, its two tips rounded by `r`, 8 in Leonida's icon. */
const helmetWith = (r: number) =>
  new Path2D(
    `M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 158 219.3H${150 + r}a${r} ${r} 0 0 1 ${-r} ${-r}V164h22a12 12 0 0 0 12-12v-6a18 18 0 0 0-18-18H90a18 18 0 0 0-18 18v6a12 12 0 0 0 12 12h22V${219.3 - r}a${r} ${r} 0 0 1 ${-r} ${r}H98a8 8 0 0 1-5.66-2.34L52.7 177.3A16 16 0 0 1 48 166z`,
  );
/** The middle of the screen, in the helmet's own measures. */
const MID = { x: 128, y: 124 };

const DARK = [14, 14, 15];
const LIGHT = [237, 237, 237];
const STEEL = [142, 142, 148];

// All in ms.
/** With no opening screen to take over from, the helmet comes up out of the dark. */
const COME = 180;
const COMING = 260;
const WAIT = 520;
const FALL = 430;
const HIT = WAIT + FALL;
/** The T sinks in and turns dark. */
const SINK = 260;
const LEAVE = HIT + 620;
const MOVE = 440;
const FADE = 160;

const clamp = (v: number) => Math.max(0, Math.min(1, v));
const smooth = (v: number) => v * v * (3 - 2 * v);
const mix = (a: number, b: number, k: number) => a + (b - a) * k;
const color = (a: number[], b: number[], k: number) => `rgb(${a.map((c, n) => Math.round(mix(c, b[n], k))).join()})`;

/** The helmet as Android's opening screen really drew it: its top left and width, in the page's pixels. */
export interface Splash {
  left: number;
  top: number;
  width: number;
}

/**
 * Covers the page with the first frame. `play` starts it, and `loaded` says
 * the page is there.
 */
export function intro(): { play: (from: Splash | null) => void; loaded: () => void } | null {
  if (!isPhone || matchMedia("(prefers-reduced-motion: reduce)").matches) return null;
  const canvas = document.createElement("canvas");
  const c = canvas.getContext("2d");
  if (!c) return null;
  const w = window.innerWidth;
  const h = window.innerHeight;
  // More than twice as sharp can't be seen while it moves, and costs frames.
  const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
  canvas.width = w * dpr;
  canvas.height = h * dpr;
  canvas.style.cssText = "position:fixed;inset:0;width:100%;height:100%;z-index:1000;touch-action:none";
  document.body.append(canvas);

  const cx = w / 2;
  const cy = h / 2;
  const near = Math.min(w, h) / 380;

  /** Where the helmet belongs on the page: the big one, or the title's. */
  const home = () => {
    const el = [".hero-helmet", ".titlebar-title svg"].flatMap((q) => [...document.querySelectorAll(q)]).find((e) => e.getBoundingClientRect().width > 0) as SVGElement | undefined;
    if (!el) return null;
    const { x, y, width } = el.getBoundingClientRect();
    return { el, x, y, s: width / 208, color: (getComputedStyle(el).color.match(/\d+/g) ?? LIGHT).slice(0, 3).map(Number) };
  };
  let from: Splash | null = null;
  let end: ReturnType<typeof home> = null;

  const draw = (t: number, out: number) => {
    const since = t - HIT;
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    c.clearRect(0, 0, w, h);
    c.globalAlpha = 1 - smooth(clamp(out * 1.25));
    c.fillStyle = `rgb(${DARK.join()})`;
    c.fillRect(0, 0, w, h);
    c.globalAlpha = 1;

    const come = 1 - (1 - clamp((t - COME) / COMING)) ** 3;
    let s = near * mix(0.9, 1, come);
    let x = cx;
    let y = cy;
    if (from) {
      // Exactly where it was, then closer as the T falls.
      const k = smooth(clamp((t - WAIT) / FALL));
      const was = from.width / 160;
      s = mix(was, near, k);
      x = mix(from.left + (MID.x - 48) * was, cx, k);
      y = mix(from.top + (MID.y - 32) * was, cy, k);
    }
    let wide = 1;
    let tall = 1;
    if (since >= 0) {
      // It gives a little under the weight.
      const squash = Math.exp(-since / 80) * Math.cos(since / 34);
      tall = 1 - squash * 0.1;
      wide = 1 + squash * 0.06;
    }
    const k = 1 - (1 - out) ** 3;
    if (out > 0 && end) {
      x = mix(x, end.x + (MID.x - 24) * end.s, k);
      y = mix(y, end.y + (MID.y - 20) * end.s, k);
      s = mix(s, end.s, k);
    } else if (out > 0) c.globalAlpha = 1 - out;

    const fill = (path: Path2D, style: string, drop = 0) => {
      c.save();
      c.translate(x, y + drop);
      c.scale(s, s);
      // Squashed against the ground it stands on.
      c.translate(0, 95);
      c.scale(wide, tall);
      c.translate(-MID.x, -MID.y - 95);
      c.fillStyle = style;
      c.fill(path);
      c.restore();
    };

    const light = color(LIGHT, end?.color ?? LIGHT, out > 0 ? k : 0);
    if (since < 0) {
      c.globalAlpha = from ? 1 : come;
      fill(FILLED, light);
      c.globalAlpha = 1;
      const p = clamp((t - WAIT) / FALL);
      // Falls faster and faster, and doesn't slow down before it lands.
      if (p > 0) fill(TEE, color(STEEL, DARK, 0), -(cy + 110 * near) * (1 - p ** 2.3));
      return;
    }
    const sunk = smooth(clamp(since / SINK));
    fill(helmetWith(8 * sunk), light);
    if (sunk < 1) fill(TEE, color(STEEL, DARK, sunk));
  };

  let start: number | null = null;
  let there = false;
  /** Cut short while the T was still on its way: everything fades. */
  let cut: number | null = null;
  let leave = LEAVE;
  let landed = false;
  const now = () => (start === null ? 0 : performance.now() - start);
  const stop = () => {
    const t = now();
    if (t < HIT) cut ??= t;
    else if (t < leave) leave = t;
  };
  const done = () => {
    if (end) end.el.style.visibility = "";
    canvas.remove();
  };
  const frame = () => {
    const t = now();
    if (cut !== null) {
      const gone = (t - cut) / FADE;
      if (gone >= 1) return done();
      canvas.style.opacity = String(1 - gone);
    }
    // Slower than the animation: the helmet waits for the page.
    if (!there) leave = Math.max(leave, t);
    // The motor takes a moment to answer.
    if (!landed && cut === null && t >= HIT - 25) {
      landed = true;
      feel("forge");
    }
    const out = clamp((t - leave) / MOVE);
    if (out >= 1) return done();
    if (out > 0 && !end) {
      end = home();
      // This one becomes it, so there's never two.
      if (end) end.el.style.visibility = "hidden";
    }
    draw(t, out);
    requestAnimationFrame(frame);
  };
  draw(0, 0);
  return {
    play: (splash) => {
      from = splash;
      start = performance.now() - (from ? WAIT - 260 : 0);
      draw(now(), 0);
      requestAnimationFrame(frame);
    },
    loaded: () => {
      there = true;
      // A tap goes straight to the app.
      canvas.addEventListener("pointerdown", stop);
    },
  };
}
