import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { Check, Wifi } from "lucide-react";
import "./guide.css";

const STEPS = [
  ["Use the same Wi-Fi", "Leonida on one device finds the others by itself"],
  ["Pair them once", "Open Devices on both, press Pair a device, and type the code one of them shows"],
  ["Share one connection", "Connect on one of them. The others then go through it with one tap, under Profiles"],
] as const;
const LASTS = 5200;
const CODE = "482913".split("");

/** A thing with sides: thin slices, one behind the other. */
const Slab = ({ n, gap = 1.3 }: { n: number; gap?: number }) => (
  <>
    {Array.from({ length: n }, (_, i) => (
      <i key={i} className="g-slice" style={{ transform: `translateZ(${(i - (n - 1) / 2) * gap}px)` }} />
    ))}
  </>
);

/** What both screens show: nothing yet, the code, and then the connection. */
const Screen = ({ typed }: { typed: boolean }) => (
  <div className="g-screen">
    <span className="g-find"><Wifi size={22} strokeWidth={1.75} /></span>
    <span className={`g-code ${typed ? "typed" : ""}`}>
      {CODE.map((n, i) => (
        <b key={i}><s style={{ "--i": i } as React.CSSProperties}>{n}</s></b>
      ))}
    </span>
    <span className="g-on"><Check size={22} strokeWidth={2} /></span>
  </div>
);

/** How paired devices work, shown with a computer and a phone that turn in space. */
export default function DeviceGuide({ onClose }: { onClose: () => void }) {
  const [step, setStep] = useState(0);
  useEffect(() => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const t = window.setTimeout(() => setStep((s) => (s + 1) % STEPS.length), LASTS);
    return () => clearTimeout(t);
  }, [step]);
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

  return createPortal(
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="dialog guide" role="dialog" aria-modal="true" aria-labelledby="guide-title">
        <div className={`g-stage g-${step}`} aria-hidden="true">
          <div className="g-world">
            <i className="g-floor" />
            <i className="g-ring" />
            <i className="g-ring two" />
            <span className="g-line"><i /><i /><i /><i /></span>
            <div className="g-laptop">
              <div className="g-base"><Slab n={5} gap={1.4} /><div className="g-keys" /></div>
              <div className="g-lid"><Slab n={4} gap={1.2} /><div className="g-front"><Screen typed={false} /></div></div>
            </div>
            <div className="g-phone"><Slab n={7} /><div className="g-front"><Screen typed /></div></div>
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
