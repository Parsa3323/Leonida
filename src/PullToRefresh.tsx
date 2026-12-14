import { useEffect, useRef, useState, type RefObject } from "react";
import { RefreshCw } from "lucide-react";
import { tick } from "./haptics";

const READY = 72;

/**
 * Pulling a list down from its top refreshes it, as on other phone apps.
 * The list itself moves with the finger; the arrow turns as it nears READY.
 */
export function usePullToRefresh(scroll: RefObject<HTMLElement | null>, run: () => Promise<unknown>, on: boolean) {
  const [pull, setPull] = useState(0);
  const [busy, setBusy] = useState(false);
  const [dragging, setDragging] = useState(false);
  const live = useRef({ start: 0, pull: 0, armed: false, busy: false });
  const latest = useRef(run);
  latest.current = run;

  useEffect(() => {
    const el = scroll.current;
    if (!el || !on) return;
    const s = live.current;
    const down = (e: TouchEvent) => {
      s.armed = !s.busy && el.scrollTop <= 0;
      s.start = e.touches[0].clientY;
      s.pull = 0;
    };
    const move = (e: TouchEvent) => {
      if (!s.armed) return;
      const dy = e.touches[0].clientY - s.start;
      if (dy <= 0 || el.scrollTop > 0) {
        if (s.pull) setPull((s.pull = 0));
        return;
      }
      e.preventDefault();
      setDragging(true);
      // Harder to pull the further it goes.
      const next = Math.min(120, dy * 0.5);
      if ((s.pull < READY) !== (next < READY)) tick();
      setPull((s.pull = next));
    };
    const up = () => {
      if (!s.armed) return;
      s.armed = false;
      setDragging(false);
      if (s.pull >= READY) {
        s.busy = true;
        setBusy(true);
        setPull(READY);
        void latest.current().finally(() => {
          s.busy = false;
          setBusy(false);
          setPull(0);
        });
      } else setPull((s.pull = 0));
    };
    el.addEventListener("touchstart", down, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", up);
    el.addEventListener("touchcancel", up);
    return () => {
      el.removeEventListener("touchstart", down);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", up);
      el.removeEventListener("touchcancel", up);
    };
  }, [on]);

  return { pull, busy, dragging };
}

export function PullIndicator({ pull, busy, dragging }: { pull: number; busy: boolean; dragging: boolean }) {
  const ready = Math.min(1, pull / READY);
  return (
    <div className="pull" aria-hidden={!busy} style={{ height: pull, opacity: ready, transition: dragging ? "none" : undefined }}>
      <span className="pull-dot" role={busy ? "status" : undefined} aria-label={busy ? "Refreshing" : undefined}>
        <RefreshCw size={16} strokeWidth={1.5} className={busy ? "spin" : undefined} style={busy ? undefined : { transform: `rotate(${ready * 270}deg)` }} />
      </span>
    </div>
  );
}
