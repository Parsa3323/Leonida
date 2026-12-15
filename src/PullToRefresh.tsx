import { useEffect, useRef, useState, type RefObject } from "react";
import { RefreshCw } from "lucide-react";
import { tick } from "./haptics";

/** How far the list has to come down to refresh, and where it rests while it does. */
const READY = 64;
/** The most it moves, however far the finger goes. */
const MOST = 128;

/**
 * Pulling a list down from its top refreshes it, as on other phone apps.
 * The list follows the finger on the GPU, through a CSS variable set once a
 * frame, so nothing is laid out again while it moves. It gets harder to pull
 * the further it goes, and springs back when let go.
 */
export function usePullToRefresh(scroll: RefObject<HTMLElement | null>, run: () => Promise<unknown>, on: boolean) {
  const [busy, setBusy] = useState(false);
  const latest = useRef(run);
  latest.current = run;

  useEffect(() => {
    const el = scroll.current;
    if (!el || !on) return;
    let start = 0;
    let startX = 0;
    let pull = 0;
    let armed = false;
    let pulling = false;
    let working = false;
    let frame = 0;

    const show = (px: number) => {
      pull = px;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        el.style.setProperty("--pull", `${px}px`);
        el.style.setProperty("--pull-ready", String(Math.min(1, px / READY)));
      });
    };
    const settle = (px: number) => {
      el.classList.remove("pulling");
      el.classList.add("pull-settling");
      show(px);
    };
    const settled = (e: TransitionEvent) => {
      if (e.target === el.firstElementChild && pull === 0) el.classList.remove("pull-settling", "pull-on");
    };

    const down = (e: TouchEvent) => {
      armed = !working && el.scrollTop <= 0;
      pulling = false;
      start = e.touches[0].clientY;
      startX = e.touches[0].clientX;
    };
    const move = (e: TouchEvent) => {
      if (!armed) return;
      const dy = e.touches[0].clientY - start;
      const dx = Math.abs(e.touches[0].clientX - startX);
      if (!pulling) {
        // A sideways swipe or a scroll up is left alone.
        if (dy < 6 || dx > dy || el.scrollTop > 0) {
          if (dy < -6 || dx > 12) armed = false;
          return;
        }
        pulling = true;
        el.classList.remove("pull-settling");
        el.classList.add("pulling", "pull-on");
      }
      e.preventDefault();
      // Rubber band: it follows closely at first, then less and less.
      const next = MOST * (1 - Math.exp(-Math.max(0, dy - 6) / (MOST * 1.6)));
      if ((pull < READY) !== (next < READY)) tick();
      show(next);
    };
    const up = () => {
      if (!armed) return;
      armed = false;
      if (!pulling) return;
      pulling = false;
      if (pull >= READY) {
        working = true;
        setBusy(true);
        settle(READY);
        void latest.current().finally(() => {
          working = false;
          setBusy(false);
          settle(0);
        });
      } else settle(0);
    };

    el.addEventListener("touchstart", down, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", up);
    el.addEventListener("touchcancel", up);
    el.addEventListener("transitionend", settled);
    return () => {
      cancelAnimationFrame(frame);
      el.removeEventListener("touchstart", down);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", up);
      el.removeEventListener("touchcancel", up);
      el.removeEventListener("transitionend", settled);
      el.classList.remove("pulling", "pull-settling", "pull-on");
    };
  }, [on]);

  return { busy };
}

/** The ring above the list: it turns as the list comes down, and spins while refreshing. */
export function PullIndicator({ busy }: { busy: boolean }) {
  return (
    <div className="pull" aria-hidden={!busy}>
      <span className="pull-dot" role={busy ? "status" : undefined} aria-label={busy ? "Refreshing" : undefined}>
        <RefreshCw size={16} strokeWidth={1.5} className={busy ? "spin" : "pull-turn"} />
      </span>
    </div>
  );
}
