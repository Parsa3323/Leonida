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
const FILLED = "M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 158 219.3H98a8 8 0 0 1-5.66-2.34L52.7 177.3A16 16 0 0 1 48 166z";
/** The opening. */
const TEE = "M90 128H166a18 18 0 0 1 18 18v6a12 12 0 0 1-12 12H150V219.3H106V164H84a12 12 0 0 1-12-12v-6a18 18 0 0 1 18-18z";
/** The helmet around its opening, as in Leonida's icon. */
const HELMET =
  "M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 158 219.3H158a8 8 0 0 1-8-8V164h22a12 12 0 0 0 12-12v-6a18 18 0 0 0-18-18H90a18 18 0 0 0-18 18v6a12 12 0 0 0 12 12h22V211.3a8 8 0 0 1-8 8H98a8 8 0 0 1-5.66-2.34L52.7 177.3A16 16 0 0 1 48 166z";
/** What the drawings show of the helmet's measures: a square around its middle, as in the title. */
const SIDE = 208;
const VIEW = `24 20 ${SIDE} ${SIDE}`;

const DARK = "#0e0e0f";
const LIGHT = "#ededed";
const STEEL = "#8e8e94";

// All in ms.
/** With no opening screen to take over from, the helmet comes up out of the dark. */
const COME = 180;
const COMING = 300;
/** Before the T falls. */
const WAIT = 520;
const WAIT_AFTER_SPLASH = 260;
const FALL = 460;
/** The T sinks in and turns dark. */
const SINK = 320;
/** How long the helmet takes to settle under the weight. */
const SETTLE = 620;
const MOVE = 640;
const FADE = 160;

const clamp = (v: number) => Math.max(0, Math.min(1, v));
const smooth = (v: number) => v * v * v * (v * (6 * v - 15) + 10);
const mix = (a: number, b: number, k: number) => a + (b - a) * k;

/** A curve as keyframes, close enough together that the steps can't be seen. */
const bake = (ms: number, at: (k: number) => Keyframe) => {
  const n = Math.ceil(ms / 12);
  return Array.from({ length: n + 1 }, (_, i) => at(i / n));
};
const place = (x: number, y: number, s: number) => `translate3d(${x.toFixed(3)}px,${y.toFixed(3)}px,0) scale(${s.toFixed(5)})`;

/** The helmet as Android's opening screen really drew it: its top left and width, in the page's pixels. */
export interface Splash {
  left: number;
  top: number;
  width: number;
}

/**
 * Covers the page with the first frame. `play` starts it, and `loaded` says
 * the page is there.
 *
 * Everything that moves is a small layer of its own, and only moves and
 * fades. The phone's graphics do that by themselves, so it stays smooth while
 * the page loads underneath.
 */
export function intro(): { play: (from: Splash | null) => void; loaded: () => void } | null {
  if (!isPhone || matchMedia("(prefers-reduced-motion: reduce)").matches) return null;
  const w = window.innerWidth;
  const h = window.innerHeight;
  const cx = w / 2;
  const cy = h / 2;
  const near = Math.min(w, h) / 380;
  const size = SIDE * near;

  const box = (into: Element, css: string) => {
    const el = document.createElement("div");
    el.style.cssText = `position:absolute;${css}`;
    into.append(el);
    return el;
  };
  const drawing = (into: Element, path: string, fill: string, opacity: number) => {
    const el = box(into, `inset:0;opacity:${opacity};will-change:transform,opacity`);
    el.innerHTML = `<svg viewBox="${VIEW}" style="display:block;width:100%;height:100%"><path d="${path}" fill="${fill}"/></svg>`;
    return el;
  };
  /** A square in the middle of the screen. */
  const middle = (side: number) => `left:${cx - side / 2}px;top:${cy - side / 2}px;width:${side}px;height:${side}px;will-change:transform,opacity`;

  const all = box(document.body, "position:fixed;inset:0;z-index:1000;overflow:hidden;touch-action:none");
  const cover = box(all, `inset:0;background:${DARK};will-change:opacity`);
  const body = box(all, middle(size));
  // Squashed against the ground it stands on.
  const weight = box(body, "inset:0;transform-origin:50% 95.8%;will-change:transform");
  const helmet = drawing(weight, HELMET, LIGHT, 0);
  const filled = drawing(weight, FILLED, LIGHT, 1);
  const hole = drawing(weight, TEE, DARK, 0);
  const tee = drawing(weight, TEE, STEEL, 0);
  body.style.opacity = "0";

  const hold = { fill: "both" } as const;
  let leaving = false;
  let landed = false;
  let here = () => {};
  const page = new Promise<void>((r) => (here = r));

  /** Where the helmet belongs on the page: the title's. */
  const home = () => {
    const el = [...document.querySelectorAll<SVGElement>(".titlebar-title svg")].find((e) => e.getBoundingClientRect().width > 0);
    if (!el) return null;
    const { x, y, width } = el.getBoundingClientRect();
    return { el, width, x: x + width / 2 - cx, y: y + width / 2 - cy, color: getComputedStyle(el).color };
  };

  const leave = async () => {
    if (leaving) return;
    leaving = true;
    const to = home();
    const eased = (k: number) => smooth(k ** 0.72);
    cover.animate(bake(MOVE, (k) => ({ opacity: 1 - smooth(clamp(k * 1.5)) })), { duration: MOVE, ...hold });
    let last: Animation;
    if (to) {
      // This one becomes it, so there's never two.
      to.el.style.visibility = "hidden";
      // The big one is too sharp to be drawn that small without jagged
      // edges, so a small one takes over on the way.
      const side = to.width * 2;
      const small = box(all, middle(side));
      small.innerHTML = `<svg viewBox="${VIEW}" style="display:block;width:100%;height:100%"><path d="${HELMET}" fill="${to.color}"/></svg>`;
      const at = (k: number) => ({ x: to.x * eased(k), y: to.y * eased(k), side: mix(size, to.width, eased(k)) });
      small.animate(
        bake(MOVE, (k) => {
          const p = at(k);
          return { transform: place(p.x, p.y, Math.min(1, p.side / side)), opacity: clamp((side * 1.02 - p.side) / (side * 0.12)) };
        }),
        { duration: MOVE, ...hold },
      );
      last = body.animate(
        bake(MOVE, (k) => {
          const p = at(k);
          return { transform: place(p.x, p.y, p.side / size), opacity: clamp((p.side - side * 0.78) / (side * 0.1)) };
        }),
        { duration: MOVE, ...hold },
      );
    } else last = body.animate({ opacity: [1, 0] }, { duration: MOVE / 2, ...hold });
    await last.finished.catch(() => {});
    if (to) to.el.style.visibility = "";
    // A frame with both, so there's never none.
    requestAnimationFrame(() => requestAnimationFrame(() => all.remove()));
  };

  const play = (from: Splash | null) => {
    const wait = from ? WAIT_AFTER_SPLASH : WAIT;
    const hit = wait + FALL;
    // Exactly where it was, then closer as the T falls.
    const was = from ? from.width / 160 / near : 1;
    const x = from ? from.left + 80 * was * near - cx : 0;
    const y = from ? from.top + 92 * was * near - cy : 0;
    if (from) {
      body.style.opacity = "1";
      body.animate(bake(FALL, (k) => ({ transform: place(x * (1 - smooth(k)), y * (1 - smooth(k)), mix(was, 1, smooth(k))) })), { duration: FALL, delay: wait, ...hold });
    } else {
      body.animate(bake(COMING, (k) => ({ opacity: smooth(k), transform: place(0, 0, mix(0.92, 1, 1 - (1 - k) ** 3)) })), { duration: COMING, delay: COME, ...hold });
    }
    // Falls faster and faster, and doesn't slow down before it lands.
    const above = (cy + 120 * near) / Math.min(1, was);
    tee.style.opacity = "1";
    const fall = tee.animate(bake(FALL, (k) => ({ transform: place(0, -above * (1 - k ** 2.3), 1) })), { duration: FALL, delay: wait, ...hold });
    // It gives a little under the weight, and comes to rest.
    weight.animate(
      bake(SETTLE, (k) => {
        const t = k * SETTLE;
        const give = Math.exp(-t / 120) * Math.sin(t / 42) * (1 - k);
        return { transform: `scale(${(1 + give * 0.07).toFixed(5)},${(1 - give * 0.12).toFixed(5)})` };
      }),
      { duration: SETTLE, delay: hit, ...hold },
    );
    const sinking = { duration: SINK, delay: hit, easing: "cubic-bezier(0.4, 0, 0.2, 1)", ...hold };
    hole.animate({ opacity: [0, 1, 1], offset: [0, 0.2, 1] }, sinking);
    tee.animate({ opacity: [1, 0] }, sinking);
    helmet.animate({ opacity: [0, 1] }, { duration: 1, delay: hit, ...hold });
    // Under the hole by now, so only the helmet's two tips change.
    const settled = filled.animate({ opacity: [1, 1, 0], offset: [0, 0.2, 1] }, sinking);
    void fall.ready.then(() => {
      if (leaving) return;
      // Planned now for when it hits, as the page may be too busy by then.
      const left = Number(fall.startTime) + hit - performance.now();
      // The motor takes a moment to answer.
      feel("forge", Date.now() + left - 10);
      window.setTimeout(() => (landed = true), left);
    }).catch(() => {});
    // Slower than the animation: the helmet waits for the page.
    const rest = settled.finished.then(() => new Promise((r) => setTimeout(r, SETTLE - SINK)));
    void Promise.all([rest, page]).then(() => void leave()).catch(() => {});
  };

  return {
    play,
    loaded: () => {
      // Once the page has been drawn, which is its slowest moment.
      requestAnimationFrame(() => requestAnimationFrame(() => here()));
      // A tap goes straight to the app.
      all.addEventListener("pointerdown", () => {
        if (landed) return void leave();
        if (leaving) return;
        // While the T was still on its way: everything fades.
        leaving = true;
        feel("none");
        void all.animate({ opacity: [1, 0] }, { duration: FADE, ...hold }).finished.then(() => all.remove());
      });
    },
  };
}
