import { useEffect, useRef } from "react";
import { step } from "./haptics";

/** How far a finger goes sideways to open the next page. */
const ENOUGH = 64;
/** The most a page gives when there's none next to it that way. */
const GIVE = 64;
/** Things that take a sideways finger themselves, or sit on top of the pages. */
const TAKEN = ".slider, .pages, .tabs, .backdrop, .menu, .scan, input, textarea, select";

/** Something between the finger and the page that scrolls sideways itself. */
function scrollsSideways(el: Element | null) {
  for (; el && !el.classList.contains("app"); el = el.parentElement) {
    if (el.scrollWidth > el.clientWidth + 1 && /auto|scroll/.test(getComputedStyle(el).overflowX)) return true;
  }
  return false;
}

/**
 * Phones: swiping sideways on a page opens the one next to it. The page gives
 * a little under the finger, and the highlight in the bar moves once letting
 * go would open the other page. `aim` shows that page there, or null.
 */
export function useSwipePages(at: number, last: number, on: boolean, aim: (i: number | null) => void, open: (i: number) => void) {
  const now = useRef({ at, last, aim, open });
  now.current = { at, last, aim, open };
  useEffect(() => {
    const app = document.querySelector<HTMLElement>(".app");
    if (!on || !app) return;
    let from: { x: number; y: number; id: number } | null = null;
    /** What the finger went down on. */
    let held: EventTarget | null = null;
    let swiping = false;
    let next: number | null = null;
    let trail: { x: number; t: number }[] = [];
    let timer = 0;

    let page: HTMLElement | null = null;

    const rest = () => {
      clearTimeout(timer);
      page?.style.removeProperty("transform");
      page?.style.removeProperty("transition");
    };
    /** The finger being followed, if this event is about it. */
    const finger = (e: TouchEvent) => [...e.changedTouches].find((t) => t.identifier === from?.id);
    // Followed on what it went down on, not on the page: when that leaves the
    // page meanwhile, like as another page opens, only it still hears the finger.
    const follow = (t: EventTarget) => {
      held = t;
      t.addEventListener("touchmove", move as EventListener, { passive: true });
      t.addEventListener("touchend", up as EventListener);
      t.addEventListener("touchcancel", up as EventListener);
    };
    const leave = () => {
      from = null;
      held?.removeEventListener("touchmove", move as EventListener);
      held?.removeEventListener("touchend", up as EventListener);
      held?.removeEventListener("touchcancel", up as EventListener);
      held = null;
    };

    const down = (e: TouchEvent) => {
      const t = e.target as Element;
      // The next finger can land before the last one lifts, swiping quickly.
      // That swipe ends there, and this finger starts its own.
      const quick = swiping;
      if (swiping) finish(false);
      leave();
      next = null;
      trail = [];
      if (e.touches.length > 1 && !quick) return;
      if (!app.contains(t) || t.closest(TAKEN) || document.querySelector(".backdrop, .menu, .scan") || scrollsSideways(t)) return;
      const { clientX: x, clientY: y, identifier: id } = e.changedTouches[0];
      from = { x, y, id };
      follow(t);
    };
    const move = (e: TouchEvent) => {
      const t = finger(e);
      if (!from || !t) return;
      const dx = t.clientX - from.x;
      const dy = Math.abs(t.clientY - from.y);
      if (!swiping) {
        // Mostly up or down is a scroll, and stays one.
        if (dy > 10 && dy > Math.abs(dx) / 1.5) return leave();
        // Holding a server opened its menu.
        if (document.documentElement.classList.contains("menu-up")) return leave();
        if (Math.abs(dx) < 12) return;
        swiping = true;
        rest();
        page = [...app.querySelectorAll<HTMLElement>(".settings, .control, .panel")].find((p) => p.offsetParent !== null || p.clientHeight > 0) ?? null;
      }
      trail.push({ x: t.clientX, t: e.timeStamp });
      if (trail.length > 6) trail.shift();
      const { at, last, aim } = now.current;
      const i = at + (dx < 0 ? 1 : -1);
      const there = i >= 0 && i <= last;
      // With no page that way it's a rubber band: it follows closely at first,
      // then less and less, however far the finger goes.
      const move = there ? dx * 0.35 : Math.sign(dx) * GIVE * (1 - Math.exp(-(Math.abs(dx) - 12) / (GIVE * 3)));
      if (page) page.style.transform = `translateX(${move}px)`;
      const to = there && Math.abs(dx) >= ENOUGH ? i : null;
      if (to === next) return;
      next = to;
      step();
      aim(to);
    };
    const up = (e: TouchEvent) => {
      if (!finger(e)) return;
      if (swiping) finish(e.type === "touchcancel");
      leave();
    };
    /** The swipe is over: its page opens, or this one goes back in place. */
    const finish = (off: boolean) => {
      if (!from) return;
      const { at, last, aim, open } = now.current;
      const end = trail[trail.length - 1];
      const start = trail.find((p) => end.t - p.t <= 80);
      const speed = start && end.t > start.t ? (end.x - start.x) / (end.t - start.t) : 0;
      const dx = end.x - from.x;
      swiping = false;
      let to = next;
      // A quick flick is enough too, and one back the other way calls it off.
      if (Math.abs(speed) > 0.4) {
        const i = at + (speed < 0 ? 1 : -1);
        if (speed * dx < 0) to = null;
        else if (to === null && i >= 0 && i <= last) {
          to = i;
          step();
        }
      }
      if (off) to = null;
      aim(null);
      if (to !== null) open(to);
      // Out of pages, it glides back in its own time.
      const i = at + (dx < 0 ? 1 : -1);
      const ms = i < 0 || i > last ? 460 : 200;
      if (page) {
        page.style.transition = `transform ${ms}ms ${ms === 200 ? "var(--ease)" : "cubic-bezier(0.32, 0.72, 0, 1)"}`;
        page.style.transform = "translateX(0)";
      }
      timer = window.setTimeout(rest, ms + 20);
    };
    document.addEventListener("touchstart", down, { passive: true });
    return () => {
      if (swiping) now.current.aim(null);
      leave();
      rest();
      document.removeEventListener("touchstart", down);
    };
  }, [on]);
}
