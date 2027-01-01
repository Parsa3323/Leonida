import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ArrowDown, ArrowLeft, ArrowRight, ArrowUp, ChevronDown, ChevronRight, ChevronUp, CircleHelp, List, LoaderCircle, Minus, Monitor, MonitorSmartphone, Plus, Settings2, Shield, Smartphone, Square, X } from "lucide-react";
import Earth from "./Earth";
import Flag from "./Flag";
import GuideFilm, { type Film } from "./GuideFilm";
import "./guide.css";

const STEPS = [
  ["Use the same Wi-Fi", "Leonida on one device finds the others by itself", 6000],
  ["Pair them once", "Under Devices, press Pair a device on both, and type the code one of them shows", 8400],
  ["Share one connection", "Connect on one of them. The others then go through it with one tap, under Profiles", 10400],
] as const;
const CODE = "482913".split("");

/** A flat piece of the scene: its size, and where it lies in the world. */
type Plane = { name: string; w: number; h: number; at: DOMMatrix; what?: ReactNode };
const at = (x: number, y: number, z: number, rx: number, ry: number, w: number, h: number, size = 1) =>
  new DOMMatrix().translate(x, y, z).rotate(0, ry, 0).rotate(rx, 0, 0).scale(size).translate(-w / 2, -h / 2);

/** The laptop's lid leans back from its hinge. */
const LEAN = 24;
const lid = (deep: number, w: number, h: number, size = 1) =>
  new DOMMatrix().translate(-52, 23, -69).rotate(LEAN, 0, 0).translate(0, 0, deep).scale(size).translate(-w / 2, -h);
const phone = (deep: number, w: number, h: number, size = 1) =>
  new DOMMatrix().translate(107, -31.5, 46).rotate(0, -10, 0).translate(0, 0, deep).scale(size).translate(-w / 2, -h / 2);

/** What the camera looks at, from which side, and how near. */
type Shot = { x: number; y: number; z: number; rx: number; ry: number; near: number };
const ALL: Shot = { x: 14, y: -20, z: -10, rx: -15, ry: -20, near: 30 };
/** Looks at a place on a screen, both from 0 to 1. */
const on = (screen: "pc" | "phone", u: number, v: number, near: number, ry: number): Shot => {
  const p = (screen === "pc" ? lid(2, 176, 116) : phone(5, 62, 126)).transformPoint(new DOMPoint(u * (screen === "pc" ? 176 : 62), v * (screen === "pc" ? 116 : 126)));
  return { x: p.x, y: p.y, z: p.z, rx: screen === "pc" ? -19 : -4, ry, near };
};
const PAGE = on("pc", 0.64, 0.5, 680, 5);
const SLIDER = on("pc", 0.25, 0.55, 640, -6);
const FORM = on("phone", 0.5, 0.4, 715, 14);
const PROFILES = on("phone", 0.5, 0.34, 715, 14);
const HOME = on("phone", 0.5, 0.56, 590, 6);
/** The camera's way through each step: from `at` ms it goes there, and drifts on. */
const WAY: { at: number; shot: Shot; drift?: number }[][] = [
  [{ at: 0, shot: ALL, drift: 12 }],
  [
    { at: 0, shot: PAGE, drift: -3 },
    { at: 2500, shot: FORM, drift: -3 },
    { at: 5900, shot: ALL, drift: 14 },
  ],
  [
    { at: 0, shot: SLIDER, drift: 4 },
    { at: 3300, shot: PROFILES, drift: -4 },
    { at: 5000, shot: HOME, drift: -4 },
    { at: 7900, shot: { ...ALL, rx: -11, ry: 22, x: 22 }, drift: -12 },
  ],
];
const KEYS = ["x", "y", "z", "rx", "ry", "near"] as const;

const Helmet = () => <svg width="20" height="20" viewBox="24 20 208 208" fill="currentColor"><path d="M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 150 211.3V164h22a12 12 0 0 0 12-12v-6a18 18 0 0 0-18-18H90a18 18 0 0 0-18 18v6a12 12 0 0 0 12 12h22v47.3a8 8 0 0 1-13.66 5.66L52.7 177.3A16 16 0 0 1 48 166z" /></svg>;
/** A text of the app. Only in the steps of `on` it can be read, otherwise it's a bar as long. */
const T = ({ on = "", children }: { on?: string; children: ReactNode }) => (
  <span className={`t ${[...on].map((n) => `t${n}`).join(" ")}`}><span>{children}</span></span>
);
const digit = (i: number) => ({ "--i": i }) as CSSProperties;
/** "00:00:01", and it goes on. */
const Time = () => <span className="m-time">00:00:0<span><i>{"123456789".split("").map((n) => <s key={n}>{n}</s>)}</i></span></span>;

const Device = ({ icon, name, about, on = "012", tells = "", className = "", children }: { icon: ReactNode; name: string; about: string; on?: string; tells?: string; className?: string; children?: ReactNode }) => (
  <div className={`m-dev ${className}`}><span className="m-dot">{icon}</span><span><b><T on={on}>{name}</T></b><small><T on={tells}>{about}</T></small></span>{children}</div>
);
/** Settings, Devices: this device, the one paired with it, and pairing. */
const Devices = ({ here, name, about, there, children }: { here: ReactNode; name: string; about: string; there: string; children: ReactNode }) => (
  <div className="m-list">
    <Device className="m-here" icon={here} name={name} about={about}><CircleHelp size={20} strokeWidth={1.5} /></Device>
    <Device className="m-there" icon={<MonitorSmartphone size={20} strokeWidth={1.5} />} name={there} about="Nearby" tells="1"><span className="m-ghost"><T>Forget</T></span></Device>
    <Device className="m-add" icon={<Plus size={20} strokeWidth={1.5} />} name="Pair a device" on="01" about="To use this one's connection" />
    <div className="m-panel">{children}</div>
  </div>
);
const Share = () => <div className="m-share"><span><b><T>Share with paired devices</T></b><small><T>They can connect through it with one tap</T></small></span><i /></div>;

const FACTS = [["Protocol", "VLESS"], ["Server", "de.example.net"], ["Port", "443"], ["Latency", "32 ms"], ["Data left", "70.7 GB"], ["Expires", "22 days"]];
/** The slider, as it's dragged, connects and is on. Its faces lie over each other and fade. */
const Slide = () => (
  <span className="m-slider">
    <span className="m-fill" /><span className="m-fill-on" />
    <em><T on="2">Slide to connect</T></em><em><T on="2">Slide to disconnect</T></em>
    <b><i /><ArrowRight size={18} strokeWidth={1.5} /><LoaderCircle size={18} strokeWidth={1.5} /><ArrowLeft size={18} strokeWidth={1.5} /></b>
  </span>
);

/** How fast it was in each second of the last minute, from 0 to 1. */
const SPEEDS = [0.3, 0.55, 0.8, 0.62, 0.9, 1, 0.74, 0.5, 0.66, 0.85, 0.95, 0.7, 0.42, 0.6, 0.88, 0.76, 0.98, 0.8, 0.56, 0.7, 0.92, 0.84];

/** Leonida on the computer, as it is there. */
const Desktop = () => (
  <div className="m m-pc">
    <div className="m-side">
      <span className="m-brand"><Helmet /><T on="012">Leonida</T><ChevronUp size={14} strokeWidth={1.5} /></span>
      <span className="m-state"><span><small><T>Your connection</T></small><b><T on="2">Not connected</T></b></span><span><small><T on="2">Your connection</T></small><b>Connecting</b></span><span><small><T on="2">Connected for</T></small><b><Time /></b></span></span>
      <span className="m-route"><i /><span><T>This computer</T></span><i /><span><b><T on="2">Germany</T></b><small><T>Example</T></small></span></span>
      {FACTS.map(([k, v]) => <span key={k} className="m-fact"><T>{k}</T><b><T>{v}</T></b></span>)}
      <Slide />
    </div>
    <div className="m-main">
      <span className="m-window"><Minus size={14} strokeWidth={1.5} /><Square size={11} strokeWidth={1.5} /><X size={15} strokeWidth={1.5} /></span>
      <h3><T on="01">Settings</T><X size={16} strokeWidth={1.5} /></h3>
      <div className="m-tabs"><span><T>Tunnel</T></span><span><T>General</T></span><b><T on="012">Devices</T></b><span><T>Proxy</T></span><span><T>Sites</T></span><span><T>V2Ray</T></span><span><T>OpenVPN</T></span></div>
      <Devices here={<Monitor size={20} strokeWidth={1.5} />} name="Your computer" about="This computer" there="Your phone">
        <div className="m-code">
          <span><T on="1">Type this on the other device</T></span>
          <span>{CODE.map((n, i) => <b key={i} style={digit(i)}>{n}</b>)}</span>
          <small><T>There, open Settings, Devices, Pair a device, and pick this one</T></small>
        </div>
        <span className="m-ghost"><X size={14} strokeWidth={1.5} /><T>Stop pairing</T></span>
      </Devices>
      <Share />
    </div>
  </div>
);

const SERVERS = [["DE", "Frankfurt", "VLESS", 32], ["NL", "Amsterdam", "VLESS", 37], ["GB", "London", "VMess", 49], ["FR", "Paris", "Trojan", 45]] as const;
/** Leonida on the phone: its Devices page, Profiles and then the Connection page. */
const Mobile = () => (
  <div className="m m-phone">
    <div className="m-page">
      <h3><T on="01">Settings</T></h3>
      <div className="m-tabs"><span><T>Tunnel</T></span><span><T>General</T></span><b><T on="012">Devices</T></b><span><T>Sites</T></span><span><T>V2Ray</T></span></div>
      <div className="m-card">
        <Devices here={<Smartphone size={20} strokeWidth={1.5} />} name="Your phone" about="This phone" there="Your computer">
          <small><T on="1">The code Your computer shows</T></small>
          <span className="m-field">{CODE.map((n, i) => <s key={i} style={digit(i)}>{n}</s>)}</span>
          <span className="m-pair"><span className="m-ghost"><T>Back</T></span><span className="m-primary">Pair<i className="m-finger" /></span></span>
        </Devices>
      </div>
      <div className="m-card"><Share /></div>
    </div>
    <div className="m-page m-profiles">
      <h3><T on="2">Profiles</T><span className="m-plus"><Plus size={18} strokeWidth={1.75} /><ChevronDown size={14} strokeWidth={1.75} /></span></h3>
      <div className="m-card m-through">
        <span className="m-box"><MonitorSmartphone size={20} strokeWidth={1.5} /></span>
        <span><b><T on="2">Your computer</T></b><small><T on="2">Connected to Germany</T></small></span>
        <span className="m-primary">Connect through it<i className="m-finger" /></span>
      </div>
      <div className="m-sub"><b><T>Example</T><ChevronUp size={14} strokeWidth={1.5} /></b><small><T>Updated just now</T></small><span><T>70.7 GB left of 100 GB</T><T>22 days left</T></span><i /></div>
      <div className="m-card m-servers">
        {SERVERS.map(([country, name, kind, ms]) => <div key={name}><Flag country={country} /><span><b><T>{name}</T></b><small><T>{kind}</T></small></span><em><T>{`${ms} ms`}</T></em></div>)}
      </div>
    </div>
    <div className="m-page m-home">
      <span className="m-dial"><Earth country="DE" /><svg viewBox="0 0 200 200">{Array.from({ length: 60 }, (_, i) => <path key={i} className={i < SPEEDS.length ? "on" : ""} style={i < SPEEDS.length ? ({ "--i": i, "--off": 18 * (1 - Math.sqrt(SPEEDS[i])) } as CSSProperties) : undefined} d="M100 26v-22" transform={`rotate(${i * 6} 100 100)`} />)}</svg></span>
      <span className="m-big"><span>Connecting</span><Time /></span>
      <span className="m-speed"><span><ArrowDown size={16} strokeWidth={1.5} /><T>4.2 MB/s</T></span><span><ArrowUp size={16} strokeWidth={1.5} /><T>310 KB/s</T></span></span>
      <div className="m-card m-server"><div><Flag country="DE" /><span><b><T on="2">Germany via Your computer</T></b><small><T>Paired device</T></small></span><ChevronRight size={18} strokeWidth={1.5} /></div></div>
      <Slide />
    </div>
    <span className="m-brand"><Helmet /><T on="012">Leonida</T></span>
    <div className="m-nav"><i /><span><Shield size={20} strokeWidth={1.5} /><T on="2">Connection</T></span><span><List size={20} strokeWidth={1.5} /><T on="2">Profiles</T></span><span><Settings2 size={20} strokeWidth={1.5} /><T on="01">Settings</T></span></div>
  </div>
);

/** The laptop's keyboard, seen from above. */
const Deck = () => (
  <svg viewBox="0 0 176 116">
    <rect x="13" y="12" width="150" height="52" rx="3" fill="#26262a" />
    {[0, 1, 2, 3].map((row) => Array.from({ length: 13 }, (_, i) => <rect key={`${row}${i}`} x={14.6 + i * 11.35} y={13.6 + row * 10} width="10" height="8.6" rx="1.4" fill="#0f0f11" />))}
    {[[14.6, 10], [25.95, 10], [37.3, 10], [48.65, 55.4], [105.4, 10], [116.75, 10], [128.1, 10], [139.45, 10], [150.8, 10]].map(([x, w]) => <rect key={x} x={x} y="53.6" width={w} height="8.6" rx="1.4" fill="#0f0f11" />)}
    <rect x="58" y="71" width="60" height="37" rx="3" fill="#6b6b73" stroke="#4d4d54" strokeWidth="0.5" />
  </svg>
);

/** Upright between the top of the laptop and the top of the phone, 400 long. */
const ARC = (() => {
  const [a, b] = [lid(1, 176, 116).transformPoint(new DOMPoint(150, 0)), phone(0, 62, 126).transformPoint(new DOMPoint(31, 0))];
  const long = Math.hypot(b.x - a.x, b.y - a.y, b.z - a.z);
  const [x, y, z] = [(b.x - a.x) / long, (b.y - a.y) / long, (b.z - a.z) / long];
  const up = Math.sqrt(1 - y * y);
  // Down, at a right angle to the way from one to the other.
  const down = [(-y * x) / up, up, (-y * z) / up];
  const k = long / 392;
  return new DOMMatrix([x * k, y * k, z * k, 0, down[0] * k, down[1] * k, down[2] * k, 0, 0, 0, 1, 0, a.x, a.y, a.z, 1]).translate(-4, -116);
})();

const slices = (n: number, gap: number, name: string, w: number, h: number, place: (deep: number) => DOMMatrix): Plane[] =>
  Array.from({ length: n }, (_, i) => ({ name: `g-slice ${name} ${i === 0 || i === n - 1 ? "edge" : ""}`, w, h, at: place((i - (n - 1) / 2) * gap) }));

/**
 * The scene, from what's behind to what's in front. Each piece is placed by
 * itself and drawn in this order. In one shared 3D space the browser cuts
 * pieces along each other's planes, and the cuts show as thin lines.
 */
const SCENE: Plane[] = [
  { name: "g-floor", w: 220, h: 220, at: at(0, 33, 0, 90, 0, 220, 220, 3) },
  { name: "g-rings", w: 440, h: 440, at: at(0, 32, 0, 90, 0, 440, 440), what: <><i /><i /><i /></> },
  { name: "g-shade", w: 260, h: 196, at: at(-52, 31, -14, 90, 0, 260, 196) },
  { name: "g-shade", w: 100, h: 54, at: at(107, 32, 46, 90, -10, 100, 54) },
  ...slices(3, 2.2, "g-base", 176, 116, (up) => at(-52, 26 - up, -14, 90, 0, 176, 116)),
  { name: "g-deck", w: 352, h: 232, at: at(-52, 23.7, -14, 90, 0, 352, 232, 0.5), what: <Deck /> },
  { name: "g-hinge", w: 120, h: 5, at: at(-52, 22.5, -69, 0, 0, 120, 5) },
  ...slices(2, 2.4, "g-lid", 176, 116, (deep) => lid(deep, 176, 116)),
  { name: "g-screen g-of-pc", w: 176 * 3, h: 116 * 3, at: lid(1.3, 176 * 3, 116 * 3, 1 / 3), what: <Desktop /> },
  ...slices(5, 1.8, "g-phone", 62, 126, (deep) => phone(deep, 62, 126)),
  { name: "g-screen g-of-phone", w: 62 * 5, h: 126 * 5, at: phone(3.7, 62 * 5, 126 * 5, 1 / 5), what: <Mobile /> },
  { name: "g-arc", w: 400, h: 120, at: ARC, what: <><svg viewBox="0 0 400 120" fill="none"><path d="M396 116Q200 -60 4 116" pathLength="100" /><circle cx="396" cy="116" r="3.5" /><circle cx="4" cy="116" r="3.5" /></svg><i /><i /></> },
];

/** Where the camera is and how fast it goes, `t` seconds after it left `from` for a shot that drifts on.
 * It has weight: it speeds up, and settles without going past. */
const glide = (from: { at: Shot; speed: Shot }, { shot, drift = 0 }: { shot: Shot; drift?: number }, t: number) => {
  const at = { ...shot };
  const speed = { ...shot };
  for (const k of KEYS) {
    const w = k === "near" ? 3.3 : 4;
    const d = k === "ry" ? drift / 4 : 0;
    const a = from.at[k] - shot[k] + (2 * d) / w;
    const b = from.speed[k] - d + w * a;
    const fade = Math.exp(-w * t);
    at[k] = shot[k] + d * t - (2 * d) / w + (a + b * t) * fade;
    speed[k] = d + (b - w * (a + b * t)) * fade;
  }
  return { at, speed };
};
const NOT_MOVING: Shot = { x: 0, y: 0, z: 0, rx: 0, ry: 0, near: 0 };
const START = { at: { ...ALL, rx: ALL.rx - 4, ry: ALL.ry - 16 }, speed: NOT_MOVING };
const PLACES = SCENE.map((p) => p.at.toString());

const view = ({ at }: typeof START, wide: number) => {
  // On a narrow phone the near shots stay a little further back.
  const fit = Math.min(1, wide / 430);
  const near = 1000 - (1000 - at.near) / (1 + (fit - 1) * Math.max(0, Math.min(1, at.near / 600)));
  const n = (v: number) => v.toFixed(3);
  return `translateZ(${n(near)}px) rotateX(${n(at.rx)}deg) rotateY(${n(at.ry)}deg) translate3d(${n(-at.x)}px, ${n(-at.y)}px, ${n(-at.z)}px) `;
};
/** For scripts/film-guide.mjs: where each piece is `ms` into a step, with the steps that came before it. */
export const filmed = (steps: number[], ms: number, wide: number) => {
  let from = START;
  for (const [n, step] of steps.entries()) {
    const last = n === steps.length - 1;
    const until = last ? ms : STEPS[step][2];
    for (const [i, way] of WAY[step].entries()) {
      const end = Math.min(until, WAY[step][i + 1]?.at ?? Infinity);
      if (end < way.at) break;
      from = glide(from, way, (end - way.at) / 1000);
    }
  }
  return PLACES.map((p) => view(from, wide) + p);
};

/** How paired devices work, filmed: a computer and a phone, and a camera that goes to what matters. */
/** Made while it's still closed, so it opens complete. `scene`: drawn live on phones too, to film it. */
export default function DeviceGuide({ open, scene, onClose }: { open: boolean; scene?: boolean; onClose: () => void }) {
  const [filmed, setFilmed] = useState(() => !scene && !!document.querySelector(".android"));
  const reel = useRef<Film>(null);
  const [step, setStep] = useState(0);
  /** Nothing starts before all of it is drawn: no screen comes in late. */
  const [ready, setReady] = useState(false);
  /** It stays as it is while it fades out. */
  const [tail, setTail] = useState(false);
  const live = open || tail;
  /** Swiped there, the words are already in place, so they don't come in again. */
  const [swiped, setSwiped] = useState(false);
  /** While a finger is on it, it waits. */
  const [touched, setTouched] = useState(false);
  const world = useRef<HTMLDivElement>(null);
  const back = useRef<HTMLDivElement>(null);
  const still = useRef(matchMedia("(prefers-reduced-motion: reduce)").matches);

  useEffect(() => {
    if (!open) {
      // Only once it's really out of sight: a busy phone starts fading later,
      // and would show it going back to its start.
      const el = back.current;
      let t = 0;
      const rest = (ms: number) => {
        clearTimeout(t);
        t = window.setTimeout(() => (setTail(false), setReady(false), setStep(0)), ms);
      };
      const faded = (e: TransitionEvent) => e.target === el && e.propertyName === "visibility" && rest(40);
      el?.addEventListener("transitionend", faded);
      rest(1500);
      return () => (clearTimeout(t), el?.removeEventListener("transitionend", faded));
    }
    setTail(true);
    // Its first picture is there already.
    if (filmed) return setReady(true);
    let frame = 0;
    void document.fonts.ready.then(() => {
      // The first two are for laying it out and painting it.
      let n = 3;
      const wait = () => (--n ? (frame = requestAnimationFrame(wait)) : setReady(true));
      frame = requestAnimationFrame(wait);
    });
    return () => cancelAnimationFrame(frame);
  }, [open, filmed]);
  useEffect(() => {
    if (!ready || !open || still.current) return;
    if (!filmed) {
      if (touched) return;
      const t = window.setTimeout(() => turn((step + 1) % STEPS.length), STEPS[step][2]);
      return () => clearTimeout(t);
    }
    // The film tells how far it is, so the words change together with it.
    let t = 0;
    const look = () => {
      const left = reel.current?.left() ?? 1000;
      if (left > 8) return void (t = window.setTimeout(look, Math.max(8, left)));
      if (touched) return reel.current?.hold();
      const next = (step + 1) % STEPS.length;
      reel.current?.go(next, true);
      turn(next);
    };
    look();
    return () => clearTimeout(t);
  }, [step, ready, open, touched, filmed]);
  useEffect(() => {
    if (ready && open) reel.current?.play();
    // It fades out as it stands, so nothing else is going on.
    if (!open) reel.current?.hold();
  }, [ready, open]);
  useEffect(() => {
    if (!live) reel.current?.rest();
  }, [live]);

  useEffect(() => {
    if (!open) return;
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [open, onClose]);

  /** Where the camera left from, when, for which shot, and what moves the pieces there. */
  const film = useRef<{ from: typeof START; since: number; way: (typeof WAY)[number][number]; moves: Animation[] } | null>(null);
  const wide = () => world.current?.parentElement?.clientWidth || 460;
  const pieces = () => Array.from(world.current?.children ?? []) as HTMLElement[];
  // While it's closed, it's as it opens.
  useLayoutEffect(() => {
    if (live) return;
    film.current?.moves.forEach((m) => m.cancel());
    film.current = null;
    const where = view(still.current ? { at: ALL, speed: NOT_MOVING } : START, wide());
    pieces().forEach((el, i) => (el.style.transform = where + PLACES[i]));
  }, [live, filmed]);
  /**
   * The whole way to a shot is given to the browser at once, which then moves
   * the pieces by itself, as often as the screen can show it. Nothing of
   * Leonida's runs for each picture.
   */
  useEffect(() => {
    if (filmed || !ready || !open || still.current) return;
    const way = WAY[step];
    const leave = (i: number) => {
      const t0 = Number(document.timeline.currentTime ?? performance.now());
      const was = film.current;
      const from = was ? glide(was.from, was.way, (t0 - was.since) / 1000) : START;
      const seconds = ((way[i + 1]?.at ?? STEPS[step][2]) - way[i].at) / 1000 + 1.5;
      // Close together while it speeds up and settles, and far apart once it only drifts.
      const times: number[] = [];
      for (let t = 0; t < seconds; t += t < 1.8 ? 0.04 : 0.4) times.push(t);
      times.push(seconds);
      const views = times.map((t) => view(glide(from, way[i], t), wide()));
      // At once: with two on one piece, the browser moves it on the page's own time.
      // In between, each piece is where it was, not back at the start.
      pieces().forEach((el, n) => (el.style.transform = views[0] + PLACES[n]));
      was?.moves.forEach((m) => m.cancel());
      const moves = pieces().map((el, n) => {
        const move = el.animate(views.map((v, j) => ({ transform: v + PLACES[n], offset: times[j] / seconds })), { duration: seconds * 1000, fill: "forwards" });
        move.startTime = t0;
        return move;
      });
      film.current = { from, since: t0, way: way[i], moves };
    };
    leave(0);
    const timers = way.slice(1).map((w, i) => window.setTimeout(() => leave(i + 1), w.at));
    return () => timers.forEach(clearTimeout);
  }, [step, ready, open, filmed]);

  const turn = (to: number) => (setSwiped(false), setStep(to));
  // The words of the steps before and after lie on both sides, and all of them go with the finger.
  const words = useRef<HTMLDivElement>(null);
  const swipe = useRef<{ x: number; y: number; on: boolean; id: number; from: number; trail: { x: number; t: number }[] } | null>(null);
  const APART = 48;
  const slide = (x: number, ms: number) => {
    const el = words.current;
    if (!el) return;
    el.style.transition = ms && !still.current ? `transform ${ms}ms cubic-bezier(0.2, 0.8, 0.2, 1)` : "none";
    el.style.transform = `translateX(${x}px)`;
  };
  const landing = useRef<number | null>(null);
  // The next words are the middle ones now. They go on from where the finger left them.
  useLayoutEffect(() => {
    const from = landing.current;
    landing.current = null;
    slide(from ?? 0, 0);
    if (from === null) return;
    void words.current?.offsetWidth;
    slide(0, 320);
  }, [step]);
  const touch = {
    onPointerDown: (e: React.PointerEvent) => {
      if (swipe.current || !e.isPrimary || e.button) return;
      swipe.current = { x: e.clientX, y: e.clientY, on: false, id: e.pointerId, from: 0, trail: [] };
      setTouched(true);
    },
    onPointerMove: (e: React.PointerEvent) => {
      const s = swipe.current;
      if (s?.id !== e.pointerId || !words.current) return;
      if (!s.on) {
        const dx = e.clientX - s.x;
        if (Math.hypot(dx, e.clientY - s.y) < 8) return;
        if (Math.abs(e.clientY - s.y) > Math.abs(dx)) return letGo();
        s.on = true;
        // From here on, so they don't jump, and from where they are if they were still moving.
        s.x = e.clientX;
        s.from = new DOMMatrix(getComputedStyle(words.current).transform).m41;
        e.currentTarget.setPointerCapture(e.pointerId);
      }
      s.trail = [...s.trail.filter((p) => e.timeStamp - p.t < 90), { x: e.clientX, t: e.timeStamp }];
      slide(s.from + e.clientX - s.x, 0);
    },
    onPointerUp: (e: React.PointerEvent) => {
      const s = swipe.current;
      if (s?.id !== e.pointerId) return;
      letGo();
      if (!s.on || !words.current) return;
      const x = s.from + e.clientX - s.x;
      const first = s.trail[0];
      const speed = first && e.timeStamp > first.t ? (e.clientX - first.x) / (e.timeStamp - first.t) : 0;
      // A flick counts for where it was going.
      const to = x + speed * 180;
      const wide = words.current.offsetWidth + APART;
      if (Math.abs(to) < wide * 0.3 || to * x < 0) return slide(0, 280);
      const way = x < 0 ? 1 : -1;
      landing.current = x + way * wide;
      setSwiped(true);
      const next = (step + way + STEPS.length) % STEPS.length;
      reel.current?.go(next, false);
      setStep(next);
    },
    onPointerCancel: (e: React.PointerEvent) => {
      if (swipe.current?.id !== e.pointerId) return;
      if (swipe.current.on) slide(0, 280);
      letGo();
    },
  };
  const letGo = () => {
    swipe.current = null;
    setTouched(false);
  };

  return createPortal(
    <div ref={back} className={open ? "backdrop g-open" : `g-open g-closed ${live ? "" : "g-off"}`} inert={!open} onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="dialog guide" {...touch} role="dialog" aria-modal="true" aria-labelledby="guide-title">
        <div
          className={`g-stage ${live ? `g-${step}` : ""} ${ready ? "ready" : ""}`}
          aria-hidden="true"
        >
          {filmed ? (
            <GuideFilm ref={reel} still={still.current} onFail={() => setFilmed(false)} />
          ) : (
            <div className="g-world" ref={world}>
              {SCENE.map((p, i) => <div key={i} className={p.name} style={{ width: p.w, height: p.h }}>{p.what}</div>)}
            </div>
          )}
        </div>
        <div className={`g-words ${swiped ? "swiped" : ""}`} ref={words}>
          {STEPS.map(([title, text], i) => {
            const at = ((i - step + STEPS.length + 1) % STEPS.length) - 1;
            return (
              <div key={title} className={at ? "" : "g-now"} aria-hidden={at !== 0} style={at ? { transform: `translateX(calc(${at * 100}% + ${at * APART}px))` } : undefined}>
                <h2 id={at ? undefined : "guide-title"}>{title}</h2>
                <p>{text}</p>
              </div>
            );
          })}
        </div>
        <div className="g-steps">
          {STEPS.map(([title], i) => (
            <button key={title} aria-label={`${i + 1}: ${title}`} aria-current={i === step ? "step" : undefined} onClick={() => i !== step && (reel.current?.go(i, false), turn(i))} />
          ))}
        </div>
        <button className="primary" onClick={onClose}>Got it</button>
      </div>
    </div>,
    document.querySelector(".app") ?? document.body,
  );
}
