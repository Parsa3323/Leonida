/**
 * LeoShare's wave. The page as it stands becomes a picture, and from then on
 * the graphics chip draws it through clear glass: light gathers at the top
 * edge and draws what's there to it, the card leaves or comes through it, and
 * a wave runs down that bends everything and wipes it.
 *
 * While it moves only numbers change, and the small picture of the two phones,
 * so it stays smooth.
 */
import type { Phones } from "./leo-phones";

const clamp = (x: number) => Math.min(1, Math.max(0, x));
const mix = (a: number, b: number, k: number) => a + (b - a) * k;
const part = (t: number, a: number, b: number) => clamp((t - a) / (b - a));
const soft = (x: number) => x * x * x * (x * (x * 6 - 15) + 10);
const eased = (x: number) => 1 - (1 - x) ** 3;
/** Where a spring let go at 0 is, on its way to 1. */
const spring = (t: number, hz: number, z: number) => {
  if (t <= 0) return 0;
  const w = hz * 2 * Math.PI;
  const d = w * Math.sqrt(1 - z * z);
  return 1 - Math.exp(-z * w * t) * (Math.cos(d * t) + ((z * w) / d) * Math.sin(d * t));
};

/** When the wave starts, in seconds from `go`. */
const LEAVES = 0.68;
const COMES = 0.3;
/** How long the light is felt as it gathers, in seconds. */
const LIT = 0.4;

const FRAG = `precision highp float;
varying vec2 v;
uniform sampler2D before, after, ink, duo;
uniform vec2 size, cpos, chalf, cscale, ihalf;
uniform vec4 hole, stage;
uniform float pull, glow, r, amp, wide, t, dim, split, wipe, r0, r1, crad, lift, calpha, inkA;
const vec3 bg = vec3(.0549);
float lens(float x) { return -x * exp(-x * x) * 2.33; }
float round4(vec2 p, vec2 h, float k) { vec2 q = abs(p) - h + k; return length(max(q, 0.)) + min(max(q.x, q.y), 0.) - k; }
vec3 scene(vec2 p) {
  vec2 at = clamp(p / size, .0005, .9995);
  vec3 c = texture2D(before, at).rgb;
  vec2 in4 = abs(p - hole.xy) - hole.zw;
  if (max(in4.x, in4.y) < 0.) c = bg;
  vec2 q = (p - stage.xy) / stage.zw;
  if (max(abs(q.x), abs(q.y)) < 1.) {
    vec4 k = texture2D(duo, q * .5 + .5);
    c = bg * (1. - k.a) + k.rgb;
  }
  c = mix(c, bg, dim * (p.y < split ? .25 : .6));
  if (wipe > 0.) c = mix(c, texture2D(after, at).rgb, wipe * (1. - clamp((length(p - vec2(size.x * .5, -30.)) - r0) / (r1 - r0), 0., 1.)));
  vec2 u = (p - cpos) / cscale, off = abs(u) - chalf;
  // Its shadow ends 52 away from it.
  if (calpha > 0. && max(off.x, off.y) < 54.) {
    float d = round4(u, chalf, crad);
    c *= 1. - .5 * lift * calpha * smoothstep(38., -14., round4(u - vec2(0., 14.), chalf, crad));
    if (d < 1.) {
      float top = clamp(.5 - u.y / chalf.y * .5, 0., 1.);
      vec3 face = vec3(mix(28., 48., lift) / 255.) + vec3(0., 0., .012);
      face += smoothstep(-1.6, -.4, d) * (.03 + lift * (.07 + .22 * top * top));
      vec4 k = texture2D(ink, clamp(u / ihalf * .5 + .5, 0., 1.)) * inkA;
      face = face * (1. - k.a) + k.rgb;
      c = mix(c, face, calpha * smoothstep(.6, -.6, d));
    }
  }
  return c;
}
void main() {
  vec2 p = vec2(v.x, 1. - v.y) * size, d = p - vec2(size.x * .5, -30.);
  float L = length(d), a = atan(d.x, d.y);
  vec2 n = d / max(L, .001);
  float R = r + (6. * cos(a * 3. + .6 * sin(t * 2.)) + 3. * cos(a * 5.)) * clamp(r / 420., 0., 1.);
  float x = (L - R) / wide, x2 = (L - R + wide * 1.9) / (wide * .75), x3 = (L - R + wide * 3.4) / (wide * .65);
  float bend = amp * (lens(x) - .42 * lens(x2) + .16 * lens(x3)) + pull * 58. * exp(-L / 210.) * smoothstep(0., 150., L);
  vec3 col;
  if (abs(bend) < .15) col = scene(p);
  else {
    vec2 k = n * vec2(1. - .25 * pull * exp(-L / 200.), 1.) * bend;
    // Under a tenth of a pixel apart, the three colors are one.
    if (abs(bend) < 1.) col = scene(p + k);
    else col = vec3(scene(p + k * .93).r, scene(p + k).g, scene(p + k * 1.07).b);
  }
  float on = clamp(amp / 24., 0., 1.);
  if (on > 0.) {
  float toward = .6 + .4 * cos(a * 1.5);
  col *= 1. - .20 * exp(-(x + .9) * (x + .9) / .25) * on;
  vec3 e = vec3(x - 1.011, x - 1., x - .989), lo = min(e, 0.), hi = max(e, 0.);
  float l2 = x2 - 1., lo2 = min(l2, 0.), hi2 = max(l2, 0.);
  col += on * toward * (.115 * exp(-lo * lo / .5625) * exp(-hi * hi / .01) + .17 * exp(-e * e / .003) + .045 * exp(-lo2 * lo2 / .49) * exp(-hi2 * hi2 / .0256));
  }
  if (glow > .001) {
  float l = length((p - vec2(size.x * .5, 0.)) * vec2(.55, 1.));
  float g = glow * (.46 * exp(-l * l / 1500.) + .30 * exp(-l / 60.) + .12 * exp(-l / 230.));
  col = 1. - (1. - clamp(col, 0., 1.)) * (1. - clamp(g, 0., 1.) * vec3(1., .985, .965));
  } else col = clamp(col, 0., 1.);
  col += (fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - .5) / 255.;
  gl_FragColor = vec4(col, 1.);
}`;

/** When the card goes, in seconds after the light appears. */
export const GOES = { out: 0.3, in: 0.32 };
/** The light gathers in one go, from when it appears until the wave. */
const gathers = (way: "out" | "in", t: number) =>
  way === "out"
    ? { pull: soft(part(t, 0.1, GOES.out + LEAVES)), glow: 0.9 * soft(part(t, 0.05, GOES.out + LEAVES)) }
    : { pull: soft(part(t, 0, GOES.in + COMES)), glow: soft(part(t, 0, GOES.in + COMES)) };
/** The other phone took longer: the light goes on, slower and slower. */
const lingers = (way: "out" | "in", t: number) => {
  const go = GOES[way];
  const a = gathers(way, go);
  const b = gathers(way, go + 0.01);
  const on = (x: number, next: number, most: number) => x + (most - x) * (1 - Math.exp((-(next - x) * 100 * (t - go)) / (most - x)));
  return { pull: on(a.pull, b.pull, 0.8), glow: on(a.glow, b.glow, 0.8) };
};
/** Where the page's pull, the card and the wave are, `s` seconds after it goes. */
const WAVES = { out: 1.35, in: 1.4 };
const waveAt = (kind: "out" | "in", s: number, high: number) => {
  const w = part(s - (kind === "out" ? LEAVES : COMES), 0, WAVES[kind]);
  return { w, r: -60 + (high + 330) * (1 - (1 - w) ** 1.35) };
};
const leaving = (s: number, home: number) => {
  const go = part(s, 0, 0.76);
  return { go, y: mix(home, -70, go ** 2 * (go * 0.55 + 0.45)) };
};
const falling = (s: number) => spring(s - COMES - 0.16, 0.98, 0.74);

/** When the card that falls is in its place, in seconds. */
const lands = () => {
  let s = COMES;
  while (falling(s) < 0.97) s += 1 / 240;
  return s;
};

const ONES = ["pull", "glow", "r", "amp", "wide", "t", "dim", "split", "wipe", "r0", "r1", "crad", "lift", "calpha", "inkA"] as const;
const TWOS = ["cpos", "chalf", "cscale", "ihalf"] as const;
type Look = Record<(typeof ONES)[number], number> & Record<(typeof TWOS)[number], [number, number]> & { hole: [number, number, number, number] };

const sheet = (w: number, h: number) => {
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(w));
  c.height = Math.max(1, Math.round(h));
  const x = c.getContext("2d")!;
  x.imageSmoothingQuality = "high";
  return [c, x] as const;
};

/** What was open, far out of focus and dark. */
function blurred(shot: ImageBitmap) {
  const tall = shot.height / shot.width;
  let from: CanvasImageSource = shot;
  let last!: readonly [HTMLCanvasElement, CanvasRenderingContext2D];
  for (const w of [360, 180, 90, 45, 24, 14, 28, 56, 112, 224]) {
    last = sheet(w, w * tall);
    last[1].drawImage(from, 0, 0, last[0].width, last[0].height);
    from = last[0];
  }
  last[1].fillStyle = "rgba(10, 10, 11, 0.72)";
  last[1].fillRect(0, 0, last[0].width, last[0].height);
  return last[0];
}

/** The card's flag and words, without the card, the way the page draws them. */
async function inkOf(card: HTMLElement) {
  const box = { left: 0, top: 0, width: card.offsetWidth, height: card.offsetHeight };
  const now = card.getBoundingClientRect();
  const k = box.width / now.width;
  const where = (el: Element) => {
    const r = el.getBoundingClientRect();
    return { x: (r.left - now.left) * k, y: (r.top - now.top) * k, w: r.width * k, h: r.height * k };
  };
  const scale = Math.min(3, devicePixelRatio || 1);
  const [c, x] = sheet(box.width * scale, box.height * scale);
  x.scale(scale, scale);
  for (const el of card.querySelectorAll<HTMLElement>("bdi, small")) {
    const r = where(el);
    const s = getComputedStyle(el);
    x.font = `${s.fontWeight} ${s.fontSize} ${s.fontFamily}`;
    x.fillStyle = s.color;
    x.textBaseline = "middle";
    let text = el.textContent ?? "";
    if (x.measureText(text).width > r.w + 1) {
      while (text && x.measureText(`${text}…`).width > r.w) text = text.slice(0, -1);
      text += "…";
    }
    x.fillText(text, r.x, r.y + r.h / 2 + 0.5);
  }
  const draw = (img: HTMLImageElement, r: ReturnType<typeof where>) => {
    x.save();
    x.beginPath();
    x.roundRect(r.x, r.y, r.w, r.h, img.isConnected ? 5 : 0);
    x.clip();
    x.drawImage(img, r.x, r.y, r.w, r.h);
    x.restore();
  };
  for (const img of card.querySelectorAll("img")) {
    const r = where(img);
    await img.decode().then(() => draw(img, r), () => {});
  }
  for (const svg of card.querySelectorAll("svg")) {
    const r = where(svg);
    const img = new Image();
    img.src = `data:image/svg+xml,${encodeURIComponent(new XMLSerializer().serializeToString(svg).replace(/currentColor/g, getComputedStyle(svg).color))}`;
    await img.decode().then(() => draw(img, r), () => {});
  }
  return c;
}

export interface Glass {
  /** Once the light appears. */
  shines: Promise<void>;
  /** The card that will come in. It ends where it is now. */
  card: (el: HTMLElement) => Promise<void>;
  /** The card goes out through the top, or comes in through it. */
  go: () => void;
  /** They came apart: it all settles, and then `then`. */
  off: (then: () => void) => void;
  stop: () => void;
}

type Made = { gl: WebGLRenderingContext; program: WebGLProgram; at: Record<string, WebGLUniformLocation | null>; sharp: number };
const made = new WeakMap<HTMLCanvasElement, Made>();

/**
 * Everything that doesn't depend on the picture, made while nothing moves yet:
 * building the program takes long enough to be seen. Throws where it can't be.
 */
export function prepare(canvas: HTMLCanvasElement): Made {
  const was = made.get(canvas);
  if (was) return was;
  const gl = canvas.getContext("webgl", { alpha: false, antialias: false, depth: false, powerPreference: "high-performance" });
  if (!gl) throw new Error("No WebGL");
  const program = gl.createProgram()!;
  for (const [kind, text] of [[gl.VERTEX_SHADER, "attribute vec2 q; varying vec2 v; void main() { v = q * .5 + .5; gl_Position = vec4(q, 0., 1.); }"], [gl.FRAGMENT_SHADER, FRAG]] as const) {
    const s = gl.createShader(kind)!;
    gl.shaderSource(s, text);
    gl.compileShader(s);
    gl.attachShader(program, s);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program) ?? "No shader");
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const q = gl.getAttribLocation(program, "q");
  gl.enableVertexAttribArray(q);
  gl.vertexAttribPointer(q, 2, gl.FLOAT, false, 0, 0);
  const at = Object.fromEntries([...ONES, ...TWOS, "hole", "stage", "size", "before", "after", "ink", "duo"].map((n) => [n, gl.getUniformLocation(program, n)]));
  const sharp = Math.min(devicePixelRatio || 1, 2.5);
  canvas.width = Math.round(window.innerWidth * sharp);
  canvas.height = Math.round(window.innerHeight * sharp);
  // The phone only finishes the program once something is drawn with it.
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  gl.flush();
  const all = { gl, program, at, sharp };
  made.set(canvas, all);
  return all;
}

/** Throws where the phone can't draw it. `mine` is the card that will go. */
export async function glass(canvas: HTMLCanvasElement, shot: ImageBitmap, mine: HTMLElement | null, over: boolean, feel: (what: string) => void, lead: () => number, pair: Phones | null): Promise<Glass> {
  const { gl, program, at, ...first } = prepare(canvas);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
  const pictures: (WebGLTexture | null)[] = [];
  const picture = (unit: number, name: string, from: TexImageSource) => {
    gl.activeTexture(gl.TEXTURE0 + unit);
    const made = gl.createTexture();
    pictures.push(made);
    gl.bindTexture(gl.TEXTURE_2D, made);
    for (const [k, x] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, x);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, from);
    gl.uniform1i(at[name], unit);
  };
  const W = window.innerWidth;
  const H = window.innerHeight;
  const fit = (k: number) => {
    canvas.width = Math.round(W * k);
    canvas.height = Math.round(H * k);
    gl.viewport(0, 0, canvas.width, canvas.height);
  };
  let sharp = first.sharp;
  fit(sharp);
  gl.uniform2f(at.size, W, H);

  const [plain, px] = sheet(1, 1);
  px.fillStyle = "#0e0e0e";
  px.fillRect(0, 0, 1, 1);
  picture(0, "before", shot);
  picture(1, "after", over ? blurred(shot) : plain);
  shot.close();

  const look: Look = {
    pull: 0, glow: 0, r: -60, amp: 0, wide: 80, t: 0, dim: 0, split: 0, wipe: 0, r0: 0, r1: 1, crad: 20, lift: 0, calpha: 0, inkA: 0,
    cpos: [0, 0], chalf: [1, 1], cscale: [1, 1], ihalf: [1, 1], hole: [0, 0, -9, -9],
  };
  const middle = (r: DOMRect): [number, number] => [r.left + r.width / 2, r.top + r.height / 2];
  let home: [number, number] = [0, 0];
  let half: [number, number] = [1, 1];
  if (mine) {
    picture(2, "ink", await inkOf(mine));
    const r = mine.getBoundingClientRect();
    home = middle(r);
    half = [mine.offsetWidth / 2, mine.offsetHeight / 2];
    Object.assign(look, { hole: [...home, r.width / 2 + 2, r.height / 2 + 2], chalf: half, ihalf: half, calpha: 1, inkA: 1 });
  } else picture(2, "ink", sheet(1, 1)[0]);

  // The phones go on moving under the light, so they're a picture that's new each time.
  const live = (ms: number) => {
    if (!pair) return;
    pair.draw(ms);
    gl.activeTexture(gl.TEXTURE3);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, pair.canvas);
  };
  if (pair) {
    const r = pair.canvas.getBoundingClientRect();
    picture(3, "duo", pair.canvas);
    gl.uniform4f(at.stage, ...middle(r), r.width / 2, r.height / 2);
    pair.hold(true);
  } else {
    gl.uniform1i(at.duo, 3);
    gl.uniform4f(at.stage, 0, 0, -1, -1);
  }

  let kind: "near" | "out" | "in" | "off" = "near";
  let since = 0;
  let began = 0;
  let from = { pull: 0, glow: 0, lift: 0, dim: 0 };
  const way = mine ? "out" : "in";
  /** Whether the card goes when it should, or the other phone took longer. */
  let timely = true;
  const words = canvas.parentElement?.querySelector(".leo-words")?.getBoundingClientRect().top;
  look.split = words ?? 0;
  let ended: (() => void) | null = null;
  let swells = false;
  let lights = false;
  let first0 = 0;
  let steady = 0;
  let lit!: () => void;
  const shines = new Promise<void>((r) => (lit = r));
  let frame = 0;
  let ms = 0;
  let slow = 0;
  /** How long a picture lasts on this screen, in ms. */
  let fastest = 50;
  let frames = 0;
  let late = 0;
  let over8 = 0;
  let worst = 0;

  let due: { at: number; what: string }[] = [];
  const step = (now: number) => {
    frame = requestAnimationFrame(step);
    // The first pictures look just like the page. The light waits behind them
    // until the page is done with its own work, so that can't make it stutter.
    if (!lights) {
      first0 ||= now;
      steady = ms && now - ms < 20 ? steady + 1 : 0;
      ms = now;
      if (steady >= 3 || now - first0 > 300 || kind !== "near") {
        lights = true;
        lit();
      }
    }
    if (lights && !since && kind === "near") {
      swells = true;
      pair?.press(now);
      feel("leo-light");
    }
    if (lights) since ||= now;
    began ||= now;
    // A phone that can't keep up draws fewer dots, not fewer pictures.
    if (ms && lights && now > ms) {
      fastest = Math.max(8, Math.min(fastest, now - ms));
      if (now - ms > Math.max(12, fastest * 1.6)) slow++;
      frames++;
      if (now - ms > 24) late++;
      if (now - ms > 10) over8++;
      worst = Math.max(worst, now - ms);
    }
    ms = now;
    if (slow > 5 && sharp > 1.2) {
      sharp *= 0.72;
      slow = 0;
      fit(sharp);
    }
    const s = lights ? (now - since) / 1000 : 0;
    // The phone's own swell lasts half a second, which is longer than the
    // light takes before the card goes. If it goes sooner, its own cuts it off.
    if (kind === "near" && swells && s + lead() >= LIT) {
      swells = false;
      feel("leo-stop");
    }
    look.t = (now - began) / 1000;
    if (kind === "near") {
      Object.assign(look, s <= GOES[way] ? gathers(way, s) : lingers(way, s));
      look.lift = soft(part(s, 0.06, 0.42));
      look.dim = over ? 0 : soft(part(s, 0.1, 0.7));
      look.cpos = [home[0], home[1] - 10 * look.lift];
      look.cscale = [1 + 0.07 * look.lift, 1 + 0.07 * look.lift];
    } else if (kind === "off") {
      const k = 1 - soft(part(s, 0, 0.35));
      look.pull = from.pull * k;
      look.glow = from.glow * k;
      look.lift = from.lift * k;
      look.dim = from.dim * k;
      look.cpos = [home[0], home[1] - 10 * look.lift];
      look.cscale = [1 + 0.07 * look.lift, 1 + 0.07 * look.lift];
      if (k <= 0) {
        cancelAnimationFrame(frame);
        ended?.();
        return;
      }
    } else {
      const out = kind === "out";
      const starts = out ? LEAVES : COMES;
      const wave = s - starts;
      const { w, r } = waveAt(out ? "out" : "in", s, H);
      /** Since the light appeared. Long over, if the card had to wait. */
      const all = timely ? GOES[way] + s : 9;
      // Asked for a moment before it shows, so both arrive together. The piece
      // is told how much of it is over by the time it's felt.
      while (due.length && s + lead() >= due[0].at) {
        const { what } = due.shift()!;
        feel(what === "leo-land" ? what : `${what}-${Math.round((s + lead()) * 1000)}`);
      }
      if (wave < 0) {
        if (timely) Object.assign(look, gathers(way, all));
        else {
          const k = soft(s / starts);
          look.pull = mix(from.pull, 1, k);
          look.glow = mix(from.glow, out ? 0.9 : 1, k);
        }
      } else {
        look.pull = 1 - (out ? spring(wave, 2.1, 0.5) : spring(wave, 2, 0.48));
        look.glow = out ? 0.9 * Math.exp(-wave * 3.4) + 0.25 * Math.sin(Math.PI * part(wave, -0.02, 0.3)) : Math.exp(-wave * 2.5);
      }
      look.r = r;
      look.amp = w > 0 && w < 1 ? (out ? mix(27, 20, w) : mix(31, 22, w)) * eased(part(w, 0, 0.08)) * (1 - part(w, 0.72, 1) ** 3) : 0;
      look.wide = out ? mix(76, 104, w) : mix(82, 110, w);
      look.wipe = over ? eased(part(s, COMES + 0.05, COMES + 0.85)) : w > 0 ? 1 : 0;
      look.r1 = w >= 1 ? 1e5 : Math.max(1, look.r - (out ? 10 : 5));
      look.r0 = w >= 1 ? 9e4 : Math.max(0, look.r - (out ? 150 : 170));
      if (out) {
        look.lift = soft(part(all, 0.06, 0.42));
        if (!over) look.dim = soft(part(all, 0.1, 0.7));
        const { go, y } = leaving(s, home[1] - 10 * look.lift);
        // Drawn thin by the edge it leaves through.
        const close = go > 0 ? clamp(1 - (y + 30) / 230) : 0;
        const big = 1 + 0.07 * look.lift;
        look.cpos = [home[0], y];
        look.cscale = [mix(big, 0.5, close ** 2.4), big * (1 + 0.28 * go * go * (0.4 + close))];
        look.crad = mix(20, 36, close);
        if (go >= 1) look.calpha = 0;
      } else {
        // A drop at first, that opens on its way down.
        const c = wave - 0.16;
        const open = spring(c - 0.2, 1.35, 0.66);
        const speed = (falling(s + 0.01) - falling(s - 0.01)) / 0.02;
        look.calpha = c > 0 ? 1 : 0;
        look.lift = 1;
        look.cpos = [home[0], mix(-46, home[1], falling(s))];
        look.cscale = [1 - Math.min(0.11, Math.max(-0.04, speed * 0.03)), 1 + Math.min(0.2, Math.max(-0.05, speed * 0.055))];
        look.chalf = [mix(46, half[0], open), mix(30, half[1], open)];
        look.crad = mix(30, 26, clamp(open));
        look.inkA = eased(part(c, 0.26, 0.62));
      }
      // Its last picture stays behind the words.
      if (s > 3.2) {
        cancelAnimationFrame(frame);
        if (import.meta.env.VITE_LEO_TEST === "1") feel(`leo-note-${kind} ${frames} pictures, ${over8} over 10 ms, ${late} over 24 ms, slowest ${Math.round(worst)} ms, sharpness ${sharp.toFixed(2)}`);
      }
    }
    // Gone once the wave went over them.
    if (look.r < H * 0.9) live(now);
    for (const n of ONES) gl.uniform1f(at[n], look[n]);
    for (const n of TWOS) gl.uniform2f(at[n], ...look[n]);
    gl.uniform4f(at.hole, ...look.hole);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
  frame = requestAnimationFrame(step);

  const next = (what: typeof kind) => {
    const met = kind === "near" && since ? (ms - since) / 1000 : 9;
    timely = met < GOES[way] + 0.05;
    kind = what;
    // On time, it all goes by the one clock the light started.
    since = timely && what !== "off" ? since + GOES[way] * 1000 : 0;
    from = { pull: look.pull, glow: look.glow, lift: look.lift, dim: look.dim };
  };
  return {
    shines,
    async card(el) {
      const box = el.getBoundingClientRect();
      home = middle(box);
      half = [el.offsetWidth / 2, el.offsetHeight / 2];
      look.ihalf = half;
      const c = await createImageBitmap(await inkOf(el));
      // In a picture of its own, so neither holds the next one up.
      await new Promise(requestAnimationFrame);
      picture(2, "ink", c);
    },
    go() {
      const card = way === "in";
      next(card ? "in" : "out");
      // The swell, the thud and the wave are one piece, so nothing gets between
      // them. It's asked for right before it starts, so the light's own swell
      // isn't cut short. What comes after it is asked for as it's drawn.
      due = card ? [{ at: 0.05, what: "leo-in" }, { at: lands(), what: "leo-land" }] : [{ at: 0.08, what: "leo-out" }];
    },
    off(then) {
      ended = then;
      feel("leo-stop");
      next("off");
    },
    stop() {
      cancelAnimationFrame(frame);
      // Not WEBGL_lose_context: in a WebView the page is drawn by the same
      // chip context family, and the whole app turned white with it.
      for (const p of pictures) gl.deleteTexture(p);
      gl.deleteProgram(program);
    },
  };
}
