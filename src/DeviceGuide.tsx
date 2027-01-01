import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ArrowRight, List, Monitor, MonitorSmartphone, Settings2, Shield, Smartphone } from "lucide-react";
import Earth from "./Earth";
import "./guide.css";

const STEPS = [
  ["Use the same Wi-Fi", "Leonida on one device finds the others by itself", 6000],
  ["Pair them once", "Under Devices, press Pair a device on both, and type the code one of them shows", 8400],
  ["Share one connection", "Connect on one of them. The others then go through it with one tap, under Profiles", 9400],
] as const;
const CODE = "482913".split("");

/** What the camera looks at, from which side, and how near. */
type Shot = { x: number; y: number; z: number; rx: number; ry: number; near: number };
const ALL: Shot = { x: 16, y: -18, z: -10, rx: -14, ry: -20, near: 40 };
/** The laptop's Devices page, its slider, and the phone. */
const PAGE: Shot = { x: -24, y: -34, z: -84, rx: -3, ry: 6, near: 500 };
const SLIDER: Shot = { x: -84, y: -32, z: -84, rx: -3, ry: -7, near: 480 };
const PHONE: Shot = { x: 107, y: -30, z: 46, rx: -4, ry: 15, near: 430 };
/** The camera's way through each step: from `at` ms it goes there, and drifts on. */
const WAY: { at: number; shot: Shot; drift?: number }[][] = [
  [{ at: 0, shot: ALL, drift: 12 }],
  [
    { at: 0, shot: PAGE, drift: -3 },
    { at: 2500, shot: PHONE, drift: -3 },
    { at: 5500, shot: ALL, drift: 14 },
  ],
  [
    { at: 0, shot: SLIDER, drift: 4 },
    { at: 2700, shot: PHONE, drift: -4 },
    { at: 5900, shot: { ...ALL, rx: -10, ry: 24, x: 22 }, drift: -12 },
  ],
];
const KEYS = ["x", "y", "z", "rx", "ry", "near"] as const;

/** A thing with sides: thin slices, one behind the other. */
const Slab = ({ n, gap = 1.3 }: { n: number; gap?: number }) => (
  <>
    {Array.from({ length: n }, (_, i) => (
      <i key={i} className="g-slice" style={{ transform: `translateZ(${(i - (n - 1) / 2) * gap}px)` }} />
    ))}
  </>
);

/** A text of the app. Only in the steps of `on` it can be read, otherwise it's a bar. */
const T = ({ on = "", className = "", children }: { on?: string; className?: string; children: string }) => (
  <span className={`t ${[...on].map((n) => `t${n}`).join(" ")} ${className}`}><span>{children}</span></span>
);
const Bar = ({ w, h = 9 }: { w: number; h?: number }) => <i className="bar" style={{ width: w, height: h }} />;

const Helmet = () => <svg width="17" height="17" viewBox="24 20 208 208" fill="currentColor"><path d="M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 150 211.3V164h22a12 12 0 0 0 12-12v-6a18 18 0 0 0-18-18H90a18 18 0 0 0-18 18v6a12 12 0 0 0 12 12h22v47.3a8 8 0 0 1-13.66 5.66L52.7 177.3A16 16 0 0 1 48 166z" /></svg>;

/** "Not connected", and "Connected" once it is. */
const State = () => (
  <span className="u-state"><T on="2">Not connected</T><b>Connected</b></span>
);
const Slider = () => (
  <span className="u-slider"><i /><T on="2">Slide to connect</T><b><ArrowRight size={16} strokeWidth={2} /></b></span>
);
/** The Devices page: this device, the one it finds, and the pairing. */
const Devices = ({ here, there, children }: { here: ReactNode; there: string; children: ReactNode }) => (
  <>
    <div className="u-tabs"><Bar w={30} /><Bar w={38} /><span className="u-tab"><T on="012">Devices</T></span><Bar w={34} /><Bar w={34} /></div>
    <div className="u-card u-list">
      <div className="u-row u-here"><span className="u-dot">{here}</span><span><Bar w={84} /><Bar w={52} h={7} /></span></div>
      <div className="u-row u-there">
        <span className="u-dot"><MonitorSmartphone size={15} strokeWidth={1.75} /></span>
        <span><T on="012">{there}</T><Bar w={60} h={7} /></span>
      </div>
      {children}
    </div>
  </>
);

/** Leonida on the computer, as it is there. */
const Desktop = () => (
  <div className="u u-pc">
    <div className="u-side">
      <span className="u-brand"><Helmet /><Bar w={44} /></span>
      <Bar w={66} h={7} />
      <State />
      <span className="u-route"><i /><Bar w={70} /><i /><Bar w={54} /></span>
      {[44, 36, 24, 46, 40].map((w, i) => <span key={i} className="u-fact"><Bar w={w} h={8} /><Bar w={68 - w} h={8} /></span>)}
      <Slider />
    </div>
    <div className="u-main">
      <Bar w={72} h={13} />
      <Devices here={<Monitor size={15} strokeWidth={1.75} />} there="Your phone">
        <div className="u-pair">
          <T on="1">Type this on the other device</T>
          <span className="u-code">{CODE.map((n, i) => <b key={i} style={{ "--i": i } as CSSProperties}>{n}</b>)}</span>
        </div>
      </Devices>
    </div>
  </div>
);

/** Leonida on the phone: its Devices page, Profiles and then the Connection page. */
const Mobile = () => (
  <div className="u u-phone">
    <div className="u-page u-settings">
      <span className="u-brand"><Helmet /><Bar w={40} /></span>
      <Bar w={74} h={15} />
      <Devices here={<Smartphone size={15} strokeWidth={1.75} />} there="Your computer">
        <div className="u-pair">
          <T on="1">Type its code</T>
          <span className="u-code">{CODE.map((n, i) => <b key={i} style={{ "--i": i } as CSSProperties}><s>{n}</s></b>)}</span>
        </div>
      </Devices>
    </div>
    <div className="u-page u-profiles">
      <span className="u-brand"><Helmet /><Bar w={40} /></span>
      <Bar w={74} h={15} />
      <div className="u-card u-through">
        <div className="u-row"><span className="u-dot"><MonitorSmartphone size={15} strokeWidth={1.75} /></span><span><T on="2">Your computer</T><em><T on="2">Connected</T></em></span></div>
        <span className="u-button">Connect through it</span>
        <i className="u-finger" />
      </div>
      {[62, 78, 54, 70].map((w) => <div key={w} className="u-server"><i /><Bar w={w} /></div>)}
    </div>
    <div className="u-page u-home">
      <span className="u-brand"><Helmet /><Bar w={40} /></span>
      <span className="u-dial"><Earth country={null} /><svg viewBox="0 0 100 100"><circle cx="50" cy="50" r="45" /><circle className="on" cx="50" cy="50" r="45" pathLength="100" /></svg></span>
      <b className="u-connected">Connected</b>
      <div className="u-card u-server"><i /><Bar w={70} /></div>
      <span className="u-slider done"><i /><b><ArrowRight size={16} strokeWidth={2} /></b></span>
    </div>
    <div className="u-nav"><i /><Shield size={15} strokeWidth={1.75} /><List size={15} strokeWidth={1.75} /><Settings2 size={15} strokeWidth={1.75} /></div>
  </div>
);

/** How paired devices work, filmed: a computer and a phone, and a camera that goes to what matters. Drag to look around. */
export default function DeviceGuide({ onClose }: { onClose: () => void }) {
  const [step, setStep] = useState(0);
  /** Nothing starts before all of it is drawn: no screen comes in late. */
  const [ready, setReady] = useState(false);
  const world = useRef<HTMLDivElement>(null);
  const now = useRef({ step: 0, since: 0 });
  const hand = useRef({ id: -1, x: 0, turned: 0 });
  const still = useRef(matchMedia("(prefers-reduced-motion: reduce)").matches);

  /** The dialog opens first, and the scene is made once that's over, so neither holds up the other. */
  const [made, setMade] = useState(false);
  useEffect(() => {
    const t = window.setTimeout(() => setMade(true), 240);
    return () => clearTimeout(t);
  }, []);
  useEffect(() => {
    if (!made) return;
    let frame = 0;
    void document.fonts.ready.then(() => {
      // The first two are for laying it out and painting it.
      let n = 3;
      const wait = () => (--n ? (frame = requestAnimationFrame(wait)) : setReady(true));
      frame = requestAnimationFrame(wait);
    });
    return () => cancelAnimationFrame(frame);
  }, [made]);
  useEffect(() => {
    if (!ready) return;
    now.current = { step, since: performance.now() };
    if (still.current) return;
    const t = window.setTimeout(() => setStep((step + 1) % STEPS.length), STEPS[step][2]);
    return () => clearTimeout(t);
  }, [step, ready]);

  useEffect(() => {
    const at: Shot = { ...ALL, rx: -24, ry: -46, near: -130 };
    const speed: Shot = { x: 0, y: 0, z: 0, rx: 0, ry: 0, near: 0 };
    let yaw = 0;
    const draw = () => {
      if (world.current)
        world.current.style.transform = `translateZ(${at.near}px) rotateX(${at.rx}deg) rotateY(${at.ry + yaw}deg) translate3d(${-at.x}px, ${-at.y}px, ${-at.z}px)`;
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
      const h = hand.current;
      yaw += (h.turned - yaw) * Math.min(1, dt * (h.id < 0 ? 4 : 18));
      if (h.id < 0) h.turned = 0;
      draw();
    };
    if (ready) frame = requestAnimationFrame(film);
    return () => cancelAnimationFrame(frame);
  }, [ready, made]);

  useEffect(() => {
    // Before Settings hears it, which would close as well.
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopImmediatePropagation();
      onClose();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [onClose]);

  const drop = () => void (hand.current.id = -1);
  return createPortal(
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="dialog guide" role="dialog" aria-modal="true" aria-labelledby="guide-title">
        <div
          className={`g-stage g-${step} ${ready ? "ready" : ""}`}
          aria-hidden="true"
          onPointerDown={(e) => {
            hand.current = { id: e.pointerId, x: e.clientX, turned: 0 };
            e.currentTarget.setPointerCapture(e.pointerId);
          }}
          onPointerMove={(e) => {
            const h = hand.current;
            if (h.id === e.pointerId) h.turned = Math.max(-80, Math.min(80, (e.clientX - h.x) * 0.45));
          }}
          onPointerUp={drop}
          onPointerCancel={drop}
        >
          {made && <div className="g-world" ref={world}>
            <i className="g-floor" />
            <i className="g-ring" />
            <i className="g-ring two" />
            <i className="g-ring three" />
            <span className="g-line"><i /><i /><i /><i /></span>
            <div className="g-laptop">
              <i className="g-shade" />
              <div className="g-base"><Slab n={4} gap={1.6} /><div className="g-keys" /></div>
              <div className="g-lid"><Slab n={3} gap={1.3} /><div className="g-front"><Desktop /></div></div>
            </div>
            <div className="g-phone"><i className="g-shade" /><Slab n={7} /><div className="g-front"><Mobile /></div></div>
          </div>}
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
