import { useEffect, useRef, useState, type RefObject } from "react";
import { RefreshCw } from "lucide-react";
import { tick } from "./haptics";

/** How far the list has to come down to refresh, and where it rests while it does. */
const READY = 80;
/** The most it moves, however far the finger goes. */
const MOST = 160;

/**
 * Pulling a list down from its top refreshes it, as on other phone apps.
 * The list follows the finger on the GPU, through a CSS variable set once a
 * frame, so nothing is laid out again while it moves. It gets harder to pull
 * the further it goes, and springs back when let go. A finger that goes back
 * up past where it started scrolls the list on, like any other scroll.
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
    let gone = false;
    let frame = 0;
    /** A list the pull's finger threw on, still gliding. */
    let glide = 0;
    /** The finger's last few positions, to tell how fast it was moving as it let go. */
    let trail: { y: number; t: number }[] = [];

    const show = (px: number) => {
      pull = px;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        el.style.setProperty("--pull", `${px}px`);
        el.style.setProperty("--pull-ready", String(working ? 1 : Math.min(1, px / READY)));
      });
    };
    const settle = (px: number) => {
      el.classList.remove("pulling");
      el.classList.add("pull-settling");
      show(px);
    };
    const settled = (e: TransitionEvent) => {
      if (e.target === el.firstElementChild && pull === 0 && !working) el.classList.remove("pull-settling", "pull-on");
    };

    const rest = () => el.classList.remove("pulling", "pull-settling", "pull-on", "pull-busy");
    /**
     * While it refreshes, the room above the list is part of what scrolls, not
     * the list moved down: it then ends and sticks where it always does.
     */
    const makeRoom = () => {
      el.classList.remove("pulling");
      el.classList.add("pull-busy");
      cancelAnimationFrame(frame);
      el.style.setProperty("--pull", `${pull - READY}px`);
      el.style.setProperty("--pull-ready", "1");
      void el.offsetHeight;
      settle(0);
    };
    /**
     * Refreshed: the list goes back up. As far as it was scrolled meanwhile,
     * the scrolling takes that over, so nothing that's being read moves.
     */
    const done = () => {
      const over = Math.min(READY, Math.max(0, el.scrollTop));
      const top = el.scrollTop - over;
      cancelAnimationFrame(frame);
      el.classList.remove("pull-settling", "pull-busy");
      el.style.setProperty("--pull", `${READY - over}px`);
      el.style.setProperty("--pull-ready", String(1 - over / READY));
      el.scrollTop = top;
      if (over) el.dispatchEvent(new CustomEvent("roomgone", { detail: over }));
      pull = READY - over;
      if (!pull) return rest();
      void el.offsetHeight;
      settle(0);
    };
    const throwOn = (speed: number) => {
      let v = speed;
      let was = performance.now();
      let at = el.scrollTop;
      const next = (now: number) => {
        const ms = Math.min(32, Math.max(0, now - was));
        was = now;
        at += v * ms;
        el.scrollTop = at;
        v *= Math.exp(-ms / 325);
        const end = at <= 0 || at >= el.scrollHeight - el.clientHeight;
        if (!end && Math.abs(v) > 0.02) glide = requestAnimationFrame(next);
      };
      glide = requestAnimationFrame(next);
    };

    const down = (e: TouchEvent) => {
      cancelAnimationFrame(glide);
      armed = !working && el.scrollTop <= 0;
      pulling = false;
      start = e.touches[0].clientY;
      startX = e.touches[0].clientX;
      trail = [];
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
      trail.push({ y: e.touches[0].clientY, t: e.timeStamp });
      if (trail.length > 6) trail.shift();
      // Back up past where it started: the rest of the way scrolls the list.
      el.scrollTop = Math.max(0, 6 - dy);
      // Rubber band: it follows closely at first, then less and less.
      const next = MOST * (1 - Math.exp(-Math.max(0, dy - 6) / (MOST * 1.28)));
      if ((pull < READY) !== (next < READY)) tick();
      show(next);
    };
    const up = () => {
      if (!armed) return;
      armed = false;
      if (!pulling) return;
      pulling = false;
      if (pull === 0) {
        rest();
        const last = trail[trail.length - 1];
        const first = trail.find((p) => last.t - p.t <= 80);
        const speed = first && last.t > first.t ? (first.y - last.y) / (last.t - first.t) : 0;
        if (el.scrollTop > 0 && Math.abs(speed) > 0.1) throwOn(speed);
        return;
      }
      if (pull >= READY) {
        working = true;
        // Without it, scrolling doesn't wait for the page, which is busy
        // showing what the refresh brings.
        el.removeEventListener("touchmove", move);
        setBusy(true);
        makeRoom();
        void latest.current().finally(() => {
          working = false;
          el.removeEventListener("touchmove", move);
          if (!gone) el.addEventListener("touchmove", move, { passive: false });
          setBusy(false);
          if (!gone) done();
        });
      } else settle(0);
    };

    el.addEventListener("touchstart", down, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", up);
    el.addEventListener("touchcancel", up);
    el.addEventListener("transitionend", settled);
    return () => {
      gone = true;
      cancelAnimationFrame(frame);
      cancelAnimationFrame(glide);
      el.removeEventListener("touchstart", down);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", up);
      el.removeEventListener("touchcancel", up);
      el.removeEventListener("transitionend", settled);
      rest();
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
