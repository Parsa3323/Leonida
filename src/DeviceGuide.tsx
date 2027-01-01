import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ArrowRight, Check, Wifi } from "lucide-react";
import "./guide.css";

const STEPS = [
  ["Use the same Wi-Fi", "Leonida on one device finds the others by itself", 6200],
  ["Pair them once", "Open Devices on both, press Pair a device, and type the code one of them shows", 8200],
  ["Share one connection", "Connect on one of them. The others then go through it with one tap, under Profiles", 9200],
] as const;
const CODE = "482913".split("");

/** What the camera looks at, from which side, and how near. */
type Shot = { x: number; y: number; z: number; rx: number; ry: number; near: number };
const ALL: Shot = { x: 16, y: -24, z: -10, rx: -17, ry: -24, near: 20 };
const LAPTOP: Shot = { x: -52, y: -34, z: -84, rx: -2, ry: 7, near: 400 };
const PHONE: Shot = { x: 107, y: -32, z: 46, rx: -5, ry: 15, near: 400 };
/** The camera's way through each step: from `at` ms it goes there, and drifts on. */
const WAY: { at: number; shot: Shot; drift?: number }[][] = [
  [
    { at: 0, shot: { ...LAPTOP, rx: -24, ry: 30, near: 250 }, drift: -6 },
    { at: 1300, shot: ALL, drift: 9 },
  ],
  [
    { at: 0, shot: LAPTOP, drift: -3 },
    { at: 2300, shot: PHONE, drift: -3 },
    { at: 5300, shot: { ...ALL, ry: -20 }, drift: 14 },
  ],
  [
    { at: 0, shot: { ...LAPTOP, ry: -8 }, drift: 4 },
    { at: 2400, shot: { ...PHONE, ry: 2 }, drift: 3 },
    { at: 4500, shot: { x: 16, y: -62, z: -20, rx: -11, ry: 30, near: -60 }, drift: -15 },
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

/** What a screen shows: that it looks around, the code, and then Leonida itself. */
const Screen = () => (
  <div className="g-screen">
    <span className="g-find"><Wifi size={26} strokeWidth={1.75} /></span>
    <span className="g-code">
      {CODE.map((n, i) => (
        <b key={i} style={{ "--i": i } as React.CSSProperties}><s>{n}</s></b>
      ))}
    </span>
    <span className="g-paired"><Check size={24} strokeWidth={2.25} /></span>
    <span className="g-app">
      <svg className="g-dial" viewBox="0 0 40 40"><circle cx="20" cy="20" r="17" /><circle className="on" cx="20" cy="20" r="17" pathLength="100" /><path d="m14 20.5 4 4 8.5-8.5" /></svg>
      <span className="g-state"><em>Not connected</em><em>Connected</em></span>
      <span className="g-slide"><i><ArrowRight size={8} strokeWidth={2.5} /></i></span>
    </span>
  </div>
);

/** How paired devices work, filmed: a computer and a phone, and a camera that goes to what matters. Drag to look around. */
export default function DeviceGuide({ onClose }: { onClose: () => void }) {
  const [step, setStep] = useState(0);
  /** The laptop opens and the phone comes in only once. */
  const [first, setFirst] = useState(true);
  const world = useRef<HTMLDivElement>(null);
  const now = useRef({ step: 0, since: 0 });
  const hand = useRef({ id: -1, x: 0, turned: 0 });
  const still = useRef(matchMedia("(prefers-reduced-motion: reduce)").matches);

  const show = (n: number) => {
    setFirst(false);
    setStep(n);
  };
  useEffect(() => {
    now.current = { step, since: performance.now() };
    if (still.current) return;
    const t = window.setTimeout(() => show((step + 1) % STEPS.length), STEPS[step][2]);
    return () => clearTimeout(t);
  }, [step]);

  useEffect(() => {
    const at: Shot = { ...WAY[0][0].shot, near: 120 };
    const speed: Shot = { x: 0, y: 0, z: 0, rx: 0, ry: 0, near: 0 };
    let yaw = 0;
    const draw = () => {
      if (world.current)
        world.current.style.transform = `translateZ(${at.near}px) rotateX(${at.rx}deg) rotateY(${at.ry + yaw}deg) translate3d(${-at.x}px, ${-at.y}px, ${-at.z}px)`;
    };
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
    frame = requestAnimationFrame(film);
    return () => cancelAnimationFrame(frame);
  }, []);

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
          className={`g-stage g-${step} ${first ? "first" : ""}`}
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
          <div className="g-world" ref={world}>
            <i className="g-floor" />
            <i className="g-ring" />
            <i className="g-ring two" />
            <i className="g-ring three" />
            <span className="g-line"><i /><i /><i /><i /></span>
            <span className="g-up"><i /><i /><i /></span>
            <div className="g-globe"><i /><i /><i /><i /><i /></div>
            <div className="g-laptop">
              <div className="g-base"><Slab n={5} gap={1.4} /><div className="g-keys" /></div>
              <div className="g-lid"><Slab n={4} gap={1.2} /><div className="g-front"><Screen /></div></div>
            </div>
            <div className="g-phone"><Slab n={7} /><div className="g-front"><Screen /></div></div>
          </div>
        </div>
        <div className="g-words" key={step}>
          <h2 id="guide-title">{STEPS[step][0]}</h2>
          <p>{STEPS[step][1]}</p>
        </div>
        <div className="g-steps">
          {STEPS.map(([title], i) => (
            <button key={title} aria-label={`${i + 1}: ${title}`} aria-current={i === step ? "step" : undefined} onClick={() => show(i)} />
          ))}
        </div>
        <button className="primary" onClick={onClose}>Got it</button>
      </div>
    </div>,
    document.querySelector(".app") ?? document.body,
  );
}
