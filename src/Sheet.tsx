import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** How far down a finger pulls a sheet to close it. */
const ENOUGH = 72;

/** Phones: comes up from the bottom, and a finger pulls it down again. With a `head`, only that is pulled, as the rest scrolls. */
export default function Sheet({ label, className = "", head, onClose, children }: { label: string; className?: string; head?: (close: () => void) => ReactNode; onClose: () => void; children: ReactNode }) {
  const sheet = useRef<HTMLDivElement>(null);
  const from = useRef<number | null>(null);
  /** Where the finger was a moment ago, for a quick flick down. */
  const trail = useRef<{ y: number; t: number }[]>([]);
  const [closing, setClosing] = useState(false);
  const close = () => {
    const el = sheet.current;
    if (el && !el.closest(".closing")) {
      // Down from where it is, also while it's still on its way up.
      el.style.transform = getComputedStyle(el).transform;
      el.style.transition = el.style.animation = "none";
      void el.offsetWidth;
      el.style.removeProperty("transition");
      el.style.removeProperty("transform");
    }
    setClosing(true);
  };
  useEffect(() => {
    if (!closing) return;
    const t = setTimeout(onClose, 300);
    return () => clearTimeout(t);
  }, [closing]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && close();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, []);
  const move = (e: React.TouchEvent) => {
    const el = sheet.current;
    if (!el) return;
    from.current ??= e.touches[0].clientY;
    trail.current = [...trail.current.slice(-4), { y: e.touches[0].clientY, t: e.timeStamp }];
    el.style.transition = "none";
    el.style.transform = `translateY(${Math.max(0, e.touches[0].clientY - from.current)}px)`;
  };
  const up = (e: React.TouchEvent) => {
    const gone = from.current === null ? 0 : e.changedTouches[0].clientY - from.current;
    from.current = null;
    const [first] = trail.current;
    const flicked = gone > 12 && first && e.timeStamp > first.t && (e.changedTouches[0].clientY - first.y) / (e.timeStamp - first.t) > 0.5;
    trail.current = [];
    if (e.type === "touchend" && (gone > ENOUGH || flicked)) return close();
    sheet.current?.style.removeProperty("transition");
    sheet.current?.style.removeProperty("transform");
  };
  const pull = { onTouchMove: move, onTouchEnd: up, onTouchCancel: up };
  return createPortal(
    <div className={`backdrop sheet-back ${closing ? "closing" : ""}`} onClick={(e) => e.target === e.currentTarget && close()}>
      <div className={`sheet ${className}`} ref={sheet} role="dialog" aria-modal="true" aria-label={label} {...(head ? {} : pull)}>
        {head ? (
          <div className="sheet-head" {...pull}>
            <span className="sheet-grip" aria-hidden="true" />
            {head(close)}
          </div>
        ) : (
          <span className="sheet-grip" aria-hidden="true" />
        )}
        {children}
      </div>
    </div>,
    document.querySelector(".app") ?? document.body,
  );
}
