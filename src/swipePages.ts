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
    let from: { x: number; y: number } | null = null;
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
    const down = (e: TouchEvent) => {
      const t = e.target as Element;
      swiping = false;
      next = null;
      trail = [];
      from =
        e.touches.length === 1 && app.contains(t) && !t.closest(TAKEN) && !document.querySelector(".backdrop, .menu, .scan") && !scrollsSideways(t)
          ? { x: e.touches[0].clientX, y: e.touches[0].clientY }
          : null;
    };
    const move = (e: TouchEvent) => {
      if (!from) return;
      const dx = e.touches[0].clientX - from.x;
      const dy = Math.abs(e.touches[0].clientY - from.y);
      if (!swiping) {
        // Mostly up or down is a scroll, and stays one.
        if (dy > 10 && dy > Math.abs(dx) / 1.5) from = null;
        // Holding a server opened its menu.
        if (document.documentElement.classList.contains("menu-up")) from = null;
        if (!from || Math.abs(dx) < 12) return;
        swiping = true;
        rest();
        page = [...app.querySelectorAll<HTMLElement>(".settings, .control, .panel")].find((p) => p.offsetParent !== null || p.clientHeight > 0) ?? null;
      }
      trail.push({ x: e.touches[0].clientX, t: e.timeStamp });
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
      if (!from || !swiping) return void (from = null);
      const { at, last, aim, open } = now.current;
      const end = trail[trail.length - 1];
      const start = trail.find((p) => end.t - p.t <= 80);
      const speed = start && end.t > start.t ? (end.x - start.x) / (end.t - start.t) : 0;
      const dx = end.x - from.x;
      from = null;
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
      if (e.type === "touchcancel") to = null;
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
    document.addEventListener("touchmove", move, { passive: true });
    document.addEventListener("touchend", up);
    document.addEventListener("touchcancel", up);
    return () => {
      clearTimeout(timer);
      rest();
      document.removeEventListener("touchstart", down);
      document.removeEventListener("touchmove", move);
      document.removeEventListener("touchend", up);
      document.removeEventListener("touchcancel", up);
    };
  }, [on]);
}
