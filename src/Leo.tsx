import { useEffect, useRef } from "react";

/** What the model looks like: its name, lit by two stars. */

type Colour = [number, number, number];
const BLUE: Colour = [121, 165, 255];
const PINK: Colour = [255, 127, 173];
const COLOURS = [BLUE, PINK];
/** In units of its drawing: 0,0 is the corner of the stars, with room around for their light. */
const [LEFT, TOP, WIDE, TALL] = [8, 15, 118, 56];
/** CSS pixels for a unit, so the name is as big as the text it's in. */
const UNIT = 90 / WIDE;
const NAME_X = 31;
const NAME_Y = 19.3;
const TRAIL = 16;

const part = (t: number, from: number, long: number) => Math.min(1, Math.max(0, (t - from) / long));
const out = (x: number) => 1 - (1 - x) ** 3;
const both = (x: number) => (x < 0.5 ? 4 * x ** 3 : 1 - (-2 * x + 2) ** 3 / 2);
const rgba = (c: Colour, a: number) => `rgba(${c},${Math.max(0, a)})`;

const nameFont = () => `500 17px ${getComputedStyle(document.documentElement).fontFamily}`;
const isStill = () => document.documentElement.classList.contains("saving") || matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Where a star is, its size, and how near it is, from -1 to 1. */
function star(t: number, n: number) {
  const open = both(part(t, 0.12, 1));
  const a = t * 2.7 + 0.22 * Math.sin(t * 5.4) + 2.2 * (1 - out(part(t, 0, 1.5))) + n * Math.PI;
  const near = Math.sin(a);
  const r = 8.8 * open;
  return {
    x: 12.5 + Math.cos(a) * r,
    y: 13 + near * r * 0.56 - Math.cos(a) * r * (0.42 + 0.16 * Math.sin(t * 0.8)),
    s: (5.7 + 1.7 * near - n * 0.5) * out(part(t, 0, 0.5)) * (1 + 0.5 * Math.sin(Math.PI * part(t, 0, 0.6))),
    near,
  };
}

/** Long sharp points on a full middle, 1 from the middle to a point. */
const SHAPE = (() => {
  const [a, b] = [0.11, 0.47];
  return new Path2D(`M0 -1C${a} ${-b} ${b} ${-a} 1 0C${b} ${a} ${a} ${b} 0 1C${-a} ${b} ${-b} ${a} -1 0C${-b} ${-a} ${-a} ${-b} 0 -1Z`);
})();

type Way = (t: number, n: number) => { x: number; y: number; s: number; near: number };

/** Both stars with their light and trails, the far one first. */
function stars(g: CanvasRenderingContext2D, way: Way, t: number, trail: number, long: number, wide: number, bright: number) {
  const dot = (cx: number, cy: number, r: number, stops: [number, string][]) => {
    const h = g.createRadialGradient(cx, cy, 0, cx, cy, r);
    for (const [at, c] of stops) h.addColorStop(at, c);
    g.fillStyle = h;
    g.beginPath();
    g.arc(cx, cy, r, 0, 7);
    g.fill();
  };
  const two = COLOURS.map((colour, i) => ({ colour, i, ...way(t, i) })).sort((a, b) => a.near - b.near);
  for (const { colour, i, x, y, s } of two) {
    for (let j = trail; j > 0; j--) {
      const q = way(Math.max(0, t - (j * long) / trail), i);
      const f = 1 - j / trail;
      if (Math.hypot(q.x - x, q.y - y) < 0.4) continue;
      dot(q.x, q.y, Math.max(0.1, q.s * wide * f), [[0, rgba(colour, bright * f)], [1, rgba(colour, 0)]]);
    }
    if (s < 0.05) continue;
    dot(x, y, s * 1.5, [[0, rgba(colour, 0.5)], [0.45, rgba(colour, 0.15)], [1, rgba(colour, 0)]]);
    g.save();
    g.translate(x, y);
    g.scale(s, s);
    const b = g.createRadialGradient(0, 0, 0, 0, 0, 1);
    b.addColorStop(0, "#fff");
    b.addColorStop(0.34, "rgba(255,255,255,0.96)");
    b.addColorStop(0.72, rgba(colour.map((v) => Math.round(v + (255 - v) * 0.25)) as Colour, 0.95));
    b.addColorStop(1, rgba(colour, 0.55));
    g.fillStyle = b;
    g.fill(SHAPE);
    g.restore();
  }
}

const SILK = `precision highp float;uniform float t;
float hash(vec2 p){p=fract(p*vec2(123.34,456.21));p+=dot(p,p+45.32);return fract(p.x*p.y);}
float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*f*(f*(f*6.-15.)+10.);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+1.),f.x),f.y);}
float fbm(vec2 p){return .6*noise(p)+.28*noise(p*1.9+3.1)+.12*noise(p*3.7+7.7);}
void main(){vec2 p=gl_FragCoord.xy/70.*1.5;vec2 q=vec2(fbm(p+vec2(-t*.5,t*.2)),fbm(p+vec2(5.2-t*.35,1.3-t*.25)));vec2 w=p+1.9*(q-.5);
float b=smoothstep(.46,.74,fbm(w*1.15+vec2(-t*.45,0.))),k=smoothstep(.48,.76,fbm(w*1.15+vec2(9.-t*.38,4.+t*.2)));
vec3 c=vec3(.97,.975,1.);c=mix(c,vec3(.36,.64,1.),b*.95);c=mix(c,vec3(1.,.42,.69),k*.9*(1.-.5*b));
float fold=1.-abs(2.*fbm(w*1.6-t*.3)-1.);c+=pow(fold,7.)*.5;gl_FragColor=vec4(min(c,1.),1.);}`;

/** The light that flows in the letters: white, folding into the stars' blue and pink. Null where it can't be drawn. */
function silk() {
  const canvas = Object.assign(document.createElement("canvas"), { width: 210, height: 70 });
  const gl = canvas.getContext("webgl", { preserveDrawingBuffer: true });
  const program = gl?.createProgram();
  if (!gl || !program) return null;
  for (const [kind, text] of [
    [gl.VERTEX_SHADER, "attribute vec2 p;void main(){gl_Position=vec4(p,0,1);}"],
    [gl.FRAGMENT_SHADER, SILK],
  ] as const) {
    const shader = gl.createShader(kind);
    if (!shader) return null;
    gl.shaderSource(shader, text);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const at = gl.getAttribLocation(program, "p");
  gl.enableVertexAttribArray(at);
  gl.vertexAttribPointer(at, 2, gl.FLOAT, false, 0, 0);
  const time = gl.getUniformLocation(program, "t");
  return {
    canvas,
    draw: (t: number) => {
      gl.uniform1f(time, t + 3);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
    end: () => gl.getExtension("WEBGL_lose_context")?.loseContext(),
  };
}

function painter(name: string) {
  const k = UNIT * Math.min(4, window.devicePixelRatio || 1);
  const size = { width: Math.round(WIDE * k), height: Math.round(TALL * k) };
  const all = Object.assign(document.createElement("canvas"), size);
  const word = Object.assign(document.createElement("canvas"), size);
  const g = all.getContext("2d")!;
  const n = word.getContext("2d")!;
  const light = silk();
  const font = nameFont();
  const place = (c: CanvasRenderingContext2D) => c.setTransform(k, 0, 0, k, LEFT * k, TOP * k);
  const clear = (c: CanvasRenderingContext2D) => {
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.globalCompositeOperation = "source-over";
    c.clearRect(0, 0, size.width, size.height);
    place(c);
  };
  const paint = (t: number) => {
    const two = COLOURS.map((colour, i) => ({ colour, ...star(t, i) }));

    clear(n);
    n.font = font;
    n.fillStyle = "#fff";
    let x = NAME_X;
    [...name].forEach((letter, i) => {
      const q = out(part(t, 0.45 + i * 0.07, 0.6));
      n.globalAlpha = q;
      n.fillText(letter, x - (1 - q) * 7, NAME_Y);
      x += n.measureText(letter).width;
    });
    n.globalAlpha = 1;
    n.globalCompositeOperation = "source-atop";
    if (light) {
      light.draw(t);
      n.drawImage(light.canvas, NAME_X - 3, -2, x - NAME_X + 6, 28);
    }
    // The nearer star lights the name more.
    for (const s of two) {
      const on = 0.55 * (0.55 + 0.45 * s.near);
      const h = n.createRadialGradient(s.x, s.y, 0, s.x, s.y, 58);
      h.addColorStop(0, rgba(s.colour, 0.85 * on));
      h.addColorStop(0.5, rgba(s.colour, 0.3 * on));
      h.addColorStop(1, rgba(s.colour, 0));
      n.fillStyle = h;
      n.fillRect(-LEFT, -TOP, WIDE, TALL);
    }

    clear(g);
    g.setTransform(1, 0, 0, 1, 0, 0);
    const sway = Math.sin(t * 1.35);
    g.shadowBlur = 3.4 * k;
    for (const [colour, a] of [[BLUE, 0.25 + 0.15 * sway], [PINK, 0.25 - 0.15 * sway]] as const) {
      g.shadowColor = rgba(colour, a);
      g.drawImage(word, 0, 0);
    }
    g.shadowColor = "transparent";
    g.shadowBlur = 0;
    place(g);
    g.globalCompositeOperation = "lighter";
    stars(g, star, t, TRAIL, 0.85, 0.44, 0.3);
  };
  return { all, size, paint, end: () => light?.end() };
}

const shown = new Set<HTMLCanvasElement>();
let stop: (() => void) | null = null;

function start(name: string) {
  const p = painter(name);
  const from = performance.now();
  const still = isStill();
  let frame = 0;
  const step = (now: number) => {
    p.paint(still ? 3.2 : Math.max(0, now - from) / 1000);
    for (const c of shown) {
      if (c.width !== p.size.width) Object.assign(c, p.size);
      const to = c.getContext("2d")!;
      to.clearRect(0, 0, c.width, c.height);
      to.drawImage(p.all, 0, 0);
    }
    if (!still) frame = requestAnimationFrame(step);
  };
  frame = requestAnimationFrame(step);
  return () => {
    cancelAnimationFrame(frame);
    p.end();
  };
}

/** Two stars circling each other beside the name, while it works. Drawn once a frame, however many places show it. */
export function LeoOrbit({ name, leaving }: { name: string; leaving: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    shown.add(canvas);
    stop ??= start(name);
    return () => {
      shown.delete(canvas);
      if (shown.size) return;
      stop?.();
      stop = null;
    };
  }, [name]);
  return <canvas ref={ref} className={`leo-orbit${leaving ? " leaving" : ""}`} role="img" aria-label={`${name} is sorting the servers`} />;
}

/** Where the stars fly to write the name, when they leave for their place beside it, and when nothing moves anymore, in seconds. */
const [GO, FLY, REST] = [0.25, 1.25, 4];
const HOME = [[10.5, 13.5, 10], [21.8, 4.6, 4.4]];
const mix = (a: number, b: number, k: number) => a + (b - a) * k;
const random = (i: number) => {
  const x = Math.sin(i * 127.1 + 11.7) * 43758.5453;
  return x - Math.floor(x);
};

/** Along the name, round each other, then back to their place. */
function writer(t: number, n: number) {
  const u = 0.5 - 0.5 * Math.cos(Math.PI * part(t, GO, FLY));
  const turn = u * Math.PI * 3 + n * Math.PI;
  let x = mix(2, 103, u) - n * 9 * Math.sin(Math.PI * u);
  let y = 13 + Math.sin(turn) * 7.5 * Math.sin(Math.PI * Math.min(1, u * 1.02));
  let s = (5.2 + 1.9 * Math.cos(turn)) * out(part(t, 0, 0.35));
  const v = both(part(t, GO + FLY, 1));
  if (v > 0) {
    const q = 1 - v;
    x = q * q * x + 2 * q * v * (n ? 66 : 54) + v * v * HOME[n][0];
    y = q * q * y + 2 * q * v * (n ? -13 : 39) + v * v * HOME[n][1];
    s = mix(s, HOME[n][2], v);
  }
  return { x, y, s, near: Math.cos(turn) };
}

/** Wider than beside a line of text, so a star can turn past the end of the name. */
const [SIDE, ROOM] = [14, 130];

function write(canvas: HTMLCanvasElement, name: string) {
  const k = (canvas.clientWidth * Math.min(3, window.devicePixelRatio || 1)) / ROOM;
  const size = { width: Math.round(ROOM * k), height: Math.round(TALL * k) };
  const word = Object.assign(document.createElement("canvas"), size);
  Object.assign(canvas, size);
  const g = canvas.getContext("2d")!;
  const n = word.getContext("2d")!;
  const font = nameFont();
  const light = silk();
  const place = (c: CanvasRenderingContext2D) => c.setTransform(k, 0, 0, k, SIDE * k, TOP * k);
  n.font = font;
  const wide = n.measureText(name).width;

  // Where the letters are, for the dust to land on.
  const look = Object.assign(document.createElement("canvas"), { width: 640, height: 208 });
  const l = look.getContext("2d", { willReadFrequently: true })!;
  l.scale(8, 8);
  l.font = font;
  l.fillText(name, 1, NAME_Y);
  const { data } = l.getImageData(0, 0, 640, 208);
  const inked: number[][] = [];
  for (let y = 0; y < 208; y += 2) for (let x = 0; x < 640; x += 2) if (data[(y * 640 + x) * 4 + 3] > 140) inked.push([x / 8 - 1 + NAME_X, y / 8]);
  const dust = Array.from({ length: inked.length ? 600 : 0 }, (_, i) => {
    const [x, y] = inked[Math.floor(random(i + 1) * inked.length)];
    const [a, b, c] = [random(i + 50), random(i + 90), random(i + 130)];
    const colour = BLUE.map((v, j) => Math.round(mix(v, PINK[j], (x - NAME_X) / wide))) as Colour;
    return { x, y, a, b, c, colour, born: GO + (FLY * Math.acos(1 - 2 * Math.min(1, (x - 2) / 101))) / Math.PI + a * 0.1 };
  });

  const paint = (t: number) => {
    n.setTransform(1, 0, 0, 1, 0, 0);
    n.globalCompositeOperation = "source-over";
    n.clearRect(0, 0, size.width, size.height);
    place(n);
    n.font = font;
    n.fillStyle = "#fff";
    n.fillText(name, NAME_X, NAME_Y);
    n.globalCompositeOperation = "source-atop";
    if (light) {
      // It flows slower and slower, until it rests.
      light.draw(1.6 * out(part(t, 0, REST)));
      n.drawImage(light.canvas, NAME_X - 3, -2, wide + 6, 28);
    }
    const edge = mix(NAME_X - 16, NAME_X + wide + 14, part(t, 0.95, 1.15));
    const m = n.createLinearGradient(edge - 9, 0, edge + 5, 0);
    m.addColorStop(0, "#000");
    m.addColorStop(1, "rgba(0,0,0,0)");
    n.globalCompositeOperation = "destination-in";
    n.fillStyle = m;
    n.fillRect(-SIDE, -TOP, ROOM, TALL);

    g.setTransform(1, 0, 0, 1, 0, 0);
    g.globalCompositeOperation = "source-over";
    g.clearRect(0, 0, size.width, size.height);
    g.shadowBlur = 4.4 * k;
    for (const colour of COLOURS) {
      g.shadowColor = rgba(colour, 0.45);
      g.drawImage(word, 0, 0);
    }
    g.shadowColor = "transparent";
    g.shadowBlur = 0;
    place(g);
    g.globalCompositeOperation = "lighter";
    // Thrown off as a star passes, landing in the letters.
    dust.forEach(({ x, y, a, b, c, colour, born }, i) => {
      const q = part(t, born, 0.5 + b * 0.65);
      if (t < born || q >= 1) return;
      const from = writer(born, i % 2);
      const e = out(q);
      g.fillStyle = rgba(colour, Math.min(1, (1 - q) * 3));
      g.beginPath();
      g.arc(mix(from.x - 2 + Math.sin(q * 6 + c * 6) * 3 * (1 - q), x, e), mix(from.y + (b - 0.5) * 5 + q * 9 * (c - 0.35), y, e), 0.3 * (0.6 + a * 0.9), 0, 7);
      g.fill();
    });
    stars(g, writer, t, 28, 0.3, 0.44, 0.5);
  };

  let frame = 0;
  let from = 0;
  const step = (now: number) => {
    from ||= now;
    const t = (now - from) / 1000;
    paint(Math.min(REST, t));
    if (t < REST) frame = requestAnimationFrame(step);
    else light?.end();
  };
  if (isStill()) {
    paint(REST);
    light?.end();
  } else frame = requestAnimationFrame(step);
  return () => {
    cancelAnimationFrame(frame);
    light?.end();
  };
}

/** Two stars write the name in stardust, once, and stay beside it. */
export function LeoStardust({ name }: { name: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  // The name it opened with, as writing it twice would look like a loop.
  const first = useRef(name);
  useEffect(() => (ref.current ? write(ref.current, first.current) : undefined), []);
  return <canvas ref={ref} className="leo-stardust" role="img" aria-label={first.current} />;
}
