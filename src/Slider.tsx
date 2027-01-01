import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { ArrowLeft, ArrowRight, LoaderCircle } from "lucide-react";
import { isPhone, press, thud, tick } from "./haptics";

interface Props {
  on: boolean;
  disabled?: boolean;
  /** A toggle is in flight: hold the knob where it was released. */
  pending?: "on" | "off" | null;
  /** The last toggle just failed: the knob glides back in red. */
  refused?: "on" | "off" | null;
  label: string;
  onChange: (on: boolean) => void;
  /** How far along letting go still toggles: phones finish the slide from 65%. */
  threshold?: number;
}

const PAD = 4;
const THRESHOLD = 0.85;
/** Phones: a quick throw toward the end toggles from this far along... */
const FLING_FROM = 0.3;
/** ...when the finger is moving at least this fast as it lets go, in px per ms. */
const FLING_SPEED = 1;

/** Slide-to-connect control. Drag the knob to the far end to toggle. */
export default function Slider({ on, disabled, pending, refused, label, onChange, threshold = THRESHOLD }: Props) {
  const track = useRef<HTMLDivElement>(null);
  const knob = useRef<HTMLButtonElement>(null);
  const start = useRef<{ x: number; from: number; finger: number } | null>(null);
  /** Which quarter of the track the knob was last in, to tick as it passes each. */
  const step = useRef(0);
  /** The finger's last few positions, to tell how fast it was moving as it let go. */
  const trail = useRef<{ x: number; t: number }[]>([]);
  const [offset, setOffset] = useState(0);
  const [dragging, setDragging] = useState(false);
  /** Set for a frame while the knob jumps into place without sliding. */
  const [instant, setInstant] = useState(false);

  /**
   * Disconnecting mostly takes a moment, shorter than the knob's own glide.
   * Only a longer one says so and turns, or both would flash by.
   */
  const [long, setLong] = useState(false);
  useEffect(() => {
    if (pending !== "off") return setLong(false);
    const t = window.setTimeout(() => setLong(true), 600);
    return () => clearTimeout(t);
  }, [pending]);
  const working = pending === "on" || (pending === "off" && long);

  /**
   * Phones, a test: as it connects, one soft ring runs over the green. Played
   * once from here, not by a class, so nothing that draws again restarts it.
   */
  const ring = useRef<HTMLSpanElement>(null);
  const played = useRef(on);
  const running = useRef<Animation[]>([]);
  /**
   * Ends the ring for good: its page went away or the knob was taken. Left
   * running, it would show up again on the way back, or over the next slide.
   */
  const hush = (soft: boolean) => {
    const el = ring.current;
    if (el && soft && running.current.some((a) => a.playState === "running")) {
      const { opacity, transform } = getComputedStyle(el);
      el.animate([{ opacity, transform }, { opacity: 0, transform }], { duration: 140, easing: "linear" });
    }
    running.current.forEach((a) => a.cancel());
    running.current = [];
  };
  useEffect(() => {
    if (!on || pending) hush(true);
    if (!on) played.current = false;
    if (!on || pending || played.current) return;
    // Until it's off again: a disconnect that fails isn't a new connection.
    played.current = true;
    const el = ring.current;
    // Connected from another page: nobody is there to see it.
    if (!el || !track.current?.clientWidth || matchMedia("(prefers-reduced-motion: reduce)").matches || document.documentElement.classList.contains("saving")) return;
    const time = { duration: 1300, delay: 110, fill: "backwards" } as const;
    // One curve for the size from start to end, and the light on its own.
    running.current = [
      el.animate({ transform: ["scale(0.75)", "scale(8.4)"] }, { ...time, easing: "cubic-bezier(0.25, 0.4, 0.35, 1)" }),
      el.animate({ opacity: [0, 0.35, 0.8, 1, 0.92, 0.7, 0.36, 0.1, 0], offset: [0, 0.05, 0.13, 0.22, 0.36, 0.52, 0.7, 0.86, 1] }, time),
    ];
  }, [on, pending]);

  const max = () => {
    const t = track.current, k = knob.current;
    return t && k ? t.clientWidth - k.offsetWidth - PAD * 2 : 0;
  };

  useEffect(() => {
    // Under a finger it stays with the finger, and settles once let go.
    if (start.current) return;
    // While connecting, stay put. Once it settles, sync to the real state,
    // so only a failed attempt slides back.
    if (pending) {
      if (pending === "on") setOffset(max());
      return;
    }
    setOffset(on ? max() : 0);
  }, [on, pending]);

  // The track has no width while its page is hidden, so the knob is measured
  // again whenever its size changes, and put back without sliding there.
  useEffect(() => {
    const t = track.current;
    if (!t) return;
    let was = t.clientWidth;
    const fit = () => {
      const now = t.clientWidth;
      if (now === 0) hush(false);
      if (now === was || start.current) return;
      const shown = was === 0;
      was = now;
      if (now === 0) return;
      if (shown) {
        setInstant(true);
        requestAnimationFrame(() => requestAnimationFrame(() => setInstant(false)));
      }
      setOffset(pending === "on" || (!pending && on) ? max() : 0);
    };
    const o = new ResizeObserver(fit);
    o.observe(t);
    return () => o.disconnect();
  }, [on, pending]);

  /** Phones: a finger down beside the knob, which takes the knob once it slides sideways. */
  const near = useRef<{ x: number; y: number; finger: number } | null>(null);

  /** Only tapped, it doesn't slide: its arrow shows the way, a little forward and back. */
  const arrow = useRef<SVGSVGElement>(null);
  const moved = useRef(false);
  const nudging = useRef<Animation | null>(null);
  const nudge = () => {
    nudging.current?.cancel();
    if (!isPhone || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const far = `translateX(${on ? -9 : 9}px)`;
    nudging.current =
      arrow.current?.animate(
        [
          { transform: "none", easing: "cubic-bezier(0.3, 0, 0.2, 1)" },
          { transform: far, offset: 0.4, easing: "cubic-bezier(0.4, 0, 0.2, 1)" },
          { transform: "none" },
        ],
        { duration: 480 },
      ) ?? null;
  };

  const grab = (e: PointerEvent<HTMLElement>) => {
    if (!knob.current) return;
    moved.current = false;
    nudging.current?.cancel();
    e.currentTarget.setPointerCapture(e.pointerId);
    // Caught while it still glides, it goes on from where it is, not from
    // where it was going.
    const from = new DOMMatrixReadOnly(getComputedStyle(knob.current).transform).m41;
    setOffset(from);
    start.current = { x: e.clientX, from, finger: e.pointerId };
    trail.current = [{ x: e.clientX, t: e.timeStamp }];
    step.current = Math.round((from / (max() || 1)) * 4);
    setDragging(true);
    hush(true);
    press();
  };

  const down = (e: PointerEvent<HTMLElement>) => {
    // A second finger doesn't take the knob from the first.
    if (disabled || pending || start.current) return;
    if (knob.current?.contains(e.target as Node)) grab(e);
    else if (isPhone && !near.current) near.current = { x: e.clientX, y: e.clientY, finger: e.pointerId };
  };

  const move = (e: PointerEvent<HTMLElement>) => {
    const by = near.current;
    if (by?.finger === e.pointerId) {
      const dx = Math.abs(e.clientX - by.x), dy = Math.abs(e.clientY - by.y);
      if (Math.max(dx, dy) < 8) return;
      near.current = null;
      // Up or down is a scroll. Leonida may have started connecting meanwhile.
      if (dx > dy && !disabled && !pending) grab(e);
      return;
    }
    if (start.current?.finger !== e.pointerId) return;
    const next = start.current.from + e.clientX - start.current.x;
    if (Math.abs(e.clientX - start.current.x) > 6) moved.current = true;
    trail.current.push({ x: e.clientX, t: e.timeStamp });
    if (trail.current.length > 6) trail.current.shift();
    const m = max();
    // Rubber-band past either end, like iOS scroll edges
    const band = (over: number) => Math.sign(over) * Math.min(24, Math.abs(over) * 0.25);
    setOffset(next < 0 ? band(next) : next > m ? m + band(next - m) : next);
    // A tick at each quarter, and a firmer one where letting go connects.
    const at = Math.round((Math.min(m, Math.max(0, next)) / (m || 1)) * 4);
    if (at !== step.current) {
      step.current = at;
      if ((on && at === 0) || (!on && at === 4)) thud();
      else tick();
    }
  };

  const up = (e: PointerEvent<HTMLElement>) => {
    if (near.current?.finger === e.pointerId) near.current = null;
    if (start.current?.finger !== e.pointerId) return;
    start.current = null;
    setDragging(false);
    const m = max();
    // The system took the touch away, or Leonida started connecting by itself
    // meanwhile: the knob goes where it belongs, and nothing toggles.
    if (e.type === "pointercancel" || disabled || pending) {
      setOffset(pending === "on" || (!pending && on) ? m : 0);
      return;
    }
    const progress = m ? offset / m : 0;
    // How fast the finger was going over its last moments: a throw on a
    // phone finishes the slide, but only a real one and not from the start.
    const tr = trail.current;
    const recent = tr.filter((p) => tr[tr.length - 1].t - p.t <= 80);
    const first = recent[0], last = recent[recent.length - 1];
    const speed = first && last && last.t > first.t ? (last.x - first.x) / (last.t - first.t) : 0;
    const flingOn = isPhone && speed >= FLING_SPEED && progress >= FLING_FROM;
    const flingOff = isPhone && speed <= -FLING_SPEED && progress <= 1 - FLING_FROM;
    // Past the threshold, the knob glides the rest of the way by itself, and
    // the firm tap of reaching the end plays if the finger stopped short of it.
    if (!on && (progress >= threshold || flingOn)) {
      if (step.current !== 4) thud();
      setOffset(m);
      onChange(true);
    } else if (on && (progress <= 1 - threshold || flingOff)) {
      if (step.current !== 0) thud();
      setOffset(0);
      onChange(false);
    } else {
      setOffset(on ? m : 0);
      if (!moved.current) nudge();
    }
  };

  const key = (e: KeyboardEvent<HTMLButtonElement>) => {
    if (disabled || pending) return;
    if ((e.key === "ArrowRight" && !on) || (e.key === "ArrowLeft" && on) || e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      thud();
      onChange(!on);
    }
  };

  const m = max() || 1;
  const progress = Math.min(1, Math.max(0, offset / m));

  const touch = { onPointerDown: down, onPointerMove: move, onPointerUp: up, onPointerCancel: up };

  return (
    <div className="slider-place">
    {/* A finger that just misses the slider still means the slider. */}
    {isPhone && <div className="slider-reach" aria-hidden="true" {...touch} />}
    <div
      ref={track}
      {...touch}
      className={`slider ${on ? "on" : ""} ${dragging || instant ? "dragging" : ""} ${dragging ? "held-knob" : ""} ${pending ? "pending" : ""} ${refused ? "refused" : ""} ${disabled && !pending && !refused ? "disabled" : ""}`}
    >
      <div className="slider-clip">
        <div className="slider-fill" style={{ transform: `translateX(min(0px, calc(-100% + ${Math.max(0, offset) + (knob.current?.offsetWidth ?? 48) + PAD}px)))` }} />
        {/* Always there, so nothing has to be made at the moment it plays. */}
        {isPhone && <span ref={ring} className="slider-ring" aria-hidden="true" />}
      </div>
      <span
        className="slider-label"
        style={
          working || refused
            ? undefined
            : { opacity: on ? progress : 1 - progress, transform: `translateX(${(on ? progress - 1 : progress) * 24}px)` }
        }
      >
        {pending === "off" && !long ? "" : label}
      </span>
      <button
        ref={knob}
        className="slider-knob"
        role="switch"
        aria-checked={on}
        aria-label={on ? "Slide to disconnect" : "Slide to connect"}
        disabled={disabled && !pending}
        aria-busy={!!pending}
        style={{ transform: `translateX(${offset}px)` }}
        onKeyDown={key}
      >
        {isPhone && <span className="slider-grow" aria-hidden="true" />}
        {working ? (
          <LoaderCircle size={18} strokeWidth={1.5} className="spin" />
        ) : on ? (
          <ArrowLeft ref={arrow} size={18} strokeWidth={1.5} />
        ) : (
          <ArrowRight ref={arrow} size={18} strokeWidth={1.5} />
        )}
      </button>
    </div>
    </div>
  );
}
