import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ArrowDown, ArrowLeft, ArrowRight, ArrowUp, ChevronDown, ChevronRight, ChevronUp, CircleHelp, List, Minus, Monitor, MonitorSmartphone, Plus, Settings2, Shield, Smartphone, Square, X } from "lucide-react";
import Earth from "./Earth";
import Flag from "./Flag";
import "./guide.css";

const STEPS = [
  ["Use the same Wi-Fi", "Leonida on one device finds the others by itself", 6000],
  ["Pair them once", "Under Devices, press Pair a device on both, and type the code one of them shows", 8400],
  ["Share one connection", "Connect on one of them. The others then go through it with one tap, under Profiles", 9400],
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
    { at: 2700, shot: PROFILES, drift: -4 },
    { at: 4500, shot: HOME, drift: -4 },
    { at: 6700, shot: { ...ALL, rx: -11, ry: 22, x: 22 }, drift: -12 },
  ],
];
const KEYS = ["x", "y", "z", "rx", "ry", "near"] as const;

const Helmet = () => <svg width="20" height="20" viewBox="24 20 208 208" fill="currentColor"><path d="M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 150 211.3V164h22a12 12 0 0 0 12-12v-6a18 18 0 0 0-18-18H90a18 18 0 0 0-18 18v6a12 12 0 0 0 12 12h22v47.3a8 8 0 0 1-13.66 5.66L52.7 177.3A16 16 0 0 1 48 166z" /></svg>;
const digit = (i: number) => ({ "--i": i }) as CSSProperties;
/** "00:00:01", and it goes on. */
const Time = () => <span className="m-time">00:00:0<span><i>{"123456789".split("").map((n) => <s key={n}>{n}</s>)}</i></span></span>;

const Device = ({ icon, name, about, className = "", children }: { icon: ReactNode; name: string; about: string; className?: string; children?: ReactNode }) => (
  <div className={`m-dev ${className}`}><span className="m-dot">{icon}</span><span><b>{name}</b><small>{about}</small></span>{children}</div>
);
/** Settings, Devices: this device, the one paired with it, and pairing. */
const Devices = ({ here, name, about, there, children }: { here: ReactNode; name: string; about: string; there: string; children: ReactNode }) => (
  <div className="m-list">
    <Device className="m-here" icon={here} name={name} about={about}><CircleHelp size={20} strokeWidth={1.5} /></Device>
    <Device className="m-there" icon={<MonitorSmartphone size={20} strokeWidth={1.5} />} name={there} about="Nearby"><span className="m-ghost">Forget</span></Device>
    <Device className="m-add" icon={<Plus size={20} strokeWidth={1.5} />} name="Pair a device" about="To use this one's connection" />
    <div className="m-panel">{children}</div>
  </div>
);
const Share = () => <div className="m-share"><span><b>Share with paired devices</b><small>They can connect through it with one tap</small></span><i /></div>;

const FACTS = [["Protocol", "VLESS"], ["Server", "de.example.net"], ["Port", "443"], ["Latency", "32 ms"], ["Data left", "70.7 GB"], ["Expires", "22 days"]];
/** Leonida on the computer, as it is there. */
const Desktop = () => (
  <div className="m m-pc">
    <div className="m-side">
      <span className="m-brand"><Helmet />Leonida<ChevronUp size={14} strokeWidth={1.5} /></span>
      <span className="m-state"><span><small>Your connection</small><b>Not connected</b></span><span><small>Connected for</small><b><Time /></b></span></span>
      <span className="m-route"><i /><span>This computer</span><i /><span><b>Germany</b><small>Example</small></span></span>
      {FACTS.map(([k, v]) => <span key={k} className="m-fact"><span>{k}</span><b className={k === "Latency" ? "m-green" : ""}>{v}</b></span>)}
      <span className="m-slider"><i /><em>Slide to connect</em><em>Slide to disconnect</em><b><ArrowRight size={18} strokeWidth={1.5} /><ArrowLeft size={18} strokeWidth={1.5} /></b></span>
    </div>
    <div className="m-main">
      <span className="m-window"><Minus size={14} strokeWidth={1.5} /><Square size={11} strokeWidth={1.5} /><X size={15} strokeWidth={1.5} /></span>
      <h3>Settings<X size={16} strokeWidth={1.5} /></h3>
      <div className="m-tabs"><span>Tunnel</span><span>General</span><b>Devices</b><span>Proxy</span><span>Sites</span><span>V2Ray</span><span>OpenVPN</span></div>
      <Devices here={<Monitor size={20} strokeWidth={1.5} />} name="Your computer" about="This computer" there="Your phone">
        <div className="m-code">
          <span>Type this on the other device</span>
          <span>{CODE.map((n, i) => <b key={i} style={digit(i)}>{n}</b>)}</span>
          <small>There, open Settings, Devices, Pair a device, and pick this one</small>
        </div>
        <span className="m-ghost"><X size={14} strokeWidth={1.5} />Stop pairing</span>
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
      <h3>Settings</h3>
      <div className="m-tabs"><span>Tunnel</span><span>General</span><b>Devices</b><span>Sites</span><span>V2Ray</span></div>
      <div className="m-card">
        <Devices here={<Smartphone size={20} strokeWidth={1.5} />} name="Your phone" about="This phone" there="Your computer">
          <small>The code Your computer shows</small>
          <span className="m-field">{CODE.map((n, i) => <s key={i} style={digit(i)}>{n}</s>)}</span>
          <span className="m-pair"><span className="m-ghost">Back</span><span className="m-primary">Pair<i className="m-finger" /></span></span>
        </Devices>
      </div>
      <div className="m-card"><Share /></div>
    </div>
    <div className="m-page m-profiles">
      <h3>Profiles<span className="m-plus"><Plus size={18} strokeWidth={1.75} /><ChevronDown size={14} strokeWidth={1.75} /></span></h3>
      <div className="m-card m-through">
        <span className="m-box"><MonitorSmartphone size={20} strokeWidth={1.5} /></span>
        <span><b>Your computer</b><small>Connected to Germany</small></span>
        <span className="m-primary">Connect through it<i className="m-finger" /></span>
      </div>
      <div className="m-sub"><b>Example<ChevronUp size={14} strokeWidth={1.5} /></b><small>Updated just now</small><span><span><b>70.7 GB</b> left of 100 GB</span><span><b>22</b> days left</span></span><i /></div>
      <div className="m-card m-servers">
        {SERVERS.map(([country, name, kind, ms]) => <div key={name}><Flag country={country} /><span><b>{name}</b><small>{kind}</small></span><em>{ms} ms</em></div>)}
      </div>
    </div>
    <div className="m-page m-home">
      <span className="m-dial"><Earth country="DE" /><svg viewBox="0 0 100 100">{Array.from({ length: 60 }, (_, i) => <path key={i} className={i < 5 ? "on" : ""} style={digit(i)} d="M50 2.4v4.2" transform={`rotate(${i * 6} 50 50)`} />)}</svg></span>
      <Time />
      <span className="m-speed"><span><ArrowDown size={16} strokeWidth={1.5} />4.2 MB/s</span><span><ArrowUp size={16} strokeWidth={1.5} />310 KB/s</span></span>
      <div className="m-card m-server"><div><Flag country="DE" /><span><b>Germany via Your computer</b><small>Paired device</small></span><ChevronRight size={18} strokeWidth={1.5} /></div></div>
      <span className="m-slider"><i /><em>Slide to disconnect</em><b><ArrowLeft size={20} strokeWidth={1.5} /></b></span>
    </div>
    <span className="m-brand"><Helmet />Leonida</span>
    <div className="m-nav"><i /><span><Shield size={20} strokeWidth={1.5} />Connection</span><span><List size={20} strokeWidth={1.5} />Profiles</span><span><Settings2 size={20} strokeWidth={1.5} />Settings</span></div>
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

const slices = (n: number, gap: number, name: string, w: number, h: number, place: (deep: number) => DOMMatrix): Plane[] =>
  Array.from({ length: n }, (_, i) => ({ name: `g-slice ${name} ${i === 0 || i === n - 1 ? "edge" : ""}`, w, h, at: place((i - (n - 1) / 2) * gap) }));

/**
 * The scene, from what's behind to what's in front. Each piece is placed by
 * itself and drawn in this order. In one shared 3D space the browser cuts
 * pieces along each other's planes, and the cuts show as thin lines.
 */
const SCENE: Plane[] = [
  { name: "g-floor", w: 660, h: 660, at: at(0, 33, 0, 90, 0, 660, 660) },
  { name: "g-rings", w: 440, h: 440, at: at(0, 32, 0, 90, 0, 440, 440), what: <><i /><i /><i /></> },
  { name: "g-shade", w: 260, h: 196, at: at(-52, 31, -14, 90, 0, 260, 196) },
  { name: "g-shade", w: 100, h: 54, at: at(107, 32, 46, 90, -10, 100, 54) },
  ...slices(4, 1.5, "g-base", 176, 116, (up) => at(-52, 26 - up, -14, 90, 0, 176, 116)),
  { name: "g-deck", w: 352, h: 232, at: at(-52, 23.7, -14, 90, 0, 352, 232, 0.5), what: <Deck /> },
  { name: "g-hinge", w: 120, h: 5, at: at(-52, 22.5, -69, 0, 0, 120, 5) },
  ...slices(3, 1.2, "g-lid", 176, 116, (deep) => lid(deep, 176, 116)),
  { name: "g-screen g-of-pc", w: 176 * 3, h: 116 * 3, at: lid(1.3, 176 * 3, 116 * 3, 1 / 3), what: <Desktop /> },
  { name: "g-line", w: 118, h: 7, at: new DOMMatrix().translate(106, 0, 46).rotate(0, -18, 0).translate(-118, -3.5), what: <><b /><i /><i /><i /><i /></> },
  ...slices(7, 1.2, "g-phone", 62, 126, (deep) => phone(deep, 62, 126)),
  { name: "g-screen g-of-phone", w: 62 * 5, h: 126 * 5, at: phone(3.7, 62 * 5, 126 * 5, 1 / 5), what: <Mobile /> },
];

/** How paired devices work, filmed: a computer and a phone, and a camera that goes to what matters. */
/** Made while it's still closed, so it opens complete. */
export default function DeviceGuide({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [step, setStep] = useState(0);
  /** Nothing starts before all of it is drawn: no screen comes in late. */
  const [ready, setReady] = useState(false);
  /** It stays as it is while it fades out. */
  const [tail, setTail] = useState(false);
  const live = open || tail;
  const world = useRef<HTMLDivElement>(null);
  const now = useRef({ step: 0, since: 0 });
  const still = useRef(matchMedia("(prefers-reduced-motion: reduce)").matches);

  useEffect(() => {
    if (!open) {
      // Once it faded out.
      const t = window.setTimeout(() => (setTail(false), setReady(false), setStep(0)), 240);
      return () => clearTimeout(t);
    }
    setTail(true);
    let frame = 0;
    void document.fonts.ready.then(() => {
      // The first two are for laying it out and painting it.
      let n = 3;
      const wait = () => (--n ? (frame = requestAnimationFrame(wait)) : setReady(true));
      frame = requestAnimationFrame(wait);
    });
    return () => cancelAnimationFrame(frame);
  }, [open]);
  useEffect(() => {
    if (!ready || !open) return;
    now.current = { step, since: performance.now() };
    if (still.current) return;
    const t = window.setTimeout(() => setStep((step + 1) % STEPS.length), STEPS[step][2]);
    return () => clearTimeout(t);
  }, [step, ready, open]);

  useEffect(() => {
    const at: Shot = { ...ALL, rx: ALL.rx - 4, ry: ALL.ry - 16 };
    const speed: Shot = { x: 0, y: 0, z: 0, rx: 0, ry: 0, near: 0 };
    const pieces = Array.from(world.current?.children ?? []) as HTMLElement[];
    // On a narrow phone the near shots stay a little further back.
    const fit = Math.min(1, (world.current?.parentElement?.clientWidth || 460) / 430);
    const draw = () => {
      const near = 1000 - (1000 - at.near) / (1 + (fit - 1) * Math.max(0, Math.min(1, at.near / 600)));
      const camera = new DOMMatrix().translate(0, 0, near).rotate(at.rx, 0, 0).rotate(0, at.ry, 0).translate(-at.x, -at.y, -at.z);
      pieces.forEach((piece, i) => (piece.style.transform = camera.multiply(SCENE[i].at).toString()));
    };
    draw();
    if (still.current) {
      Object.assign(at, ALL);
      return draw();
    }
    let frame = 0;
    let last = 0;
    const film = (t: number) => {
      frame = requestAnimationFrame(film);
      const dt = Math.min(0.05, (t - (last || t)) / 1000);
      last = t;
      const { step, since } = now.current;
      const gone = t - since;
      const way = WAY[step];
      let i = way.length - 1;
      while (i && way[i].at > gone) i--;
      const { shot, drift = 0 } = way[i];
      // A camera with weight: it speeds up, and settles without going past.
      for (const k of KEYS) {
        const to = shot[k] + (k === "ry" ? (drift * (gone - way[i].at)) / 4000 : 0);
        const w = k === "near" ? 3.3 : 4;
        speed[k] += (w * w * (to - at[k]) - 2 * w * speed[k]) * dt;
        at[k] += speed[k] * dt;
      }
      draw();
    };
    if (ready && live) frame = requestAnimationFrame(film);
    return () => cancelAnimationFrame(frame);
  }, [ready, live]);

  useEffect(() => {
    if (!open) return;
    // Before Settings hears it, which would close as well.
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopImmediatePropagation();
      onClose();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [open, onClose]);

  return createPortal(
    <div className={open ? "backdrop g-open" : `g-open g-closed ${live ? "" : "g-off"}`} inert={!open} onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="dialog guide" role="dialog" aria-modal="true" aria-labelledby="guide-title">
        <div
          className={`g-stage ${live ? `g-${step}` : ""} ${ready ? "ready" : ""}`}
          aria-hidden="true"
        >
          <div className="g-world" ref={world}>
            {SCENE.map((p, i) => <div key={i} className={p.name} style={{ width: p.w, height: p.h }}>{p.what}</div>)}
          </div>
        </div>
        <div className="g-words" key={step}>
          <h2 id="guide-title">{STEPS[step][0]}</h2>
          <p>{STEPS[step][1]}</p>
        </div>
        <div className="g-steps">
          {STEPS.map(([title], i) => (
            <button key={title} aria-label={`${i + 1}: ${title}`} aria-current={i === step ? "step" : undefined} onClick={() => setStep(i)} />
          ))}
        </div>
        <button className="primary" onClick={onClose}>Got it</button>
      </div>
    </div>,
    document.querySelector(".app") ?? document.body,
  );
}
