import { useEffect, useRef } from "react";
import { step } from "./haptics";

/** How far a finger goes sideways to open the next page. */
const ENOUGH = 64;
/** The most a page gives when there's none next to it that way. */
const GIVE = 64;
/** Things that take a sideways finger themselves, or sit on top of the pages. */
const TAKEN = ".slider, .slider-reach, .pages, .tabs, .backdrop, .menu, .menu-catch, .scan, input, textarea, select";

/** Something between the finger and the page that scrolls sideways itself. */
function scrollsSideways(el: Element | null) {
  for (; el && !el.classList.contains("app"); el = el.parentElement) {
    if (el.scrollWidth > el.clientWidth + 1 && /auto|scroll/.test(getComputedStyle(el).overflowX)) return true;
  }
  return false;
}

/**
 * Phones: swiping sideways on a page opens the one next to it. The page gives
 * a little under the finger. Only letting go opens the other page, with the
 * tick and the highlight in the bar.
 */
export function useSwipePages(at: number, last: number, on: boolean, open: (i: number) => void) {
  const now = useRef({ at, last, open });
  now.current = { at, last, open };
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
    /** Where the page already was when the finger caught it, still sliding in. */
    let caught = 0;
    let going = 0;

    const rest = () => {
      clearTimeout(timer);
      cancelAnimationFrame(going);
      page?.style.removeProperty("transform");
      page?.style.removeProperty("transition");
    };
    const seen = (p: HTMLElement) => p.offsetParent !== null || p.clientHeight > 0;
    /**
     * The page on screen, to move with the finger. After a quick swipe the
     * next one may only just be opening, and takes over from the last. The
     * finger catches it where it is, rather than it jumping into place.
     */
    const take = () => {
      const top = [...app.querySelectorAll<HTMLElement>(".settings, .control, .panel")].find(seen) ?? null;
      if (top !== page) {
        rest();
        page = top;
        caught = 0;
      }
      const sliding = page?.getAnimations().filter((a) => a instanceof CSSAnimation && a.playState === "running") ?? [];
      if (!page || !sliding.length) return;
      const { transform, opacity } = getComputedStyle(page);
      caught = transform === "none" ? 0 : new DOMMatrix(transform).m41;
      sliding.forEach((a) => a.cancel());
      page.animate([{ opacity }, { opacity: 1 }], { duration: 160, easing: "linear" });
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
      if (!app.contains(t) || t.closest(TAKEN) || document.querySelector(".backdrop:not(.leaving), .menu:not(.leaving), .scan") || scrollsSideways(t)) return;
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
        caught = 0;
        rest();
      }
      take();
      trail.push({ x: t.clientX, t: e.timeStamp });
      if (trail.length > 6) trail.shift();
      const { at, last } = now.current;
      const i = at + (dx < 0 ? 1 : -1);
      const there = i >= 0 && i <= last;
      // With no page that way it's a rubber band: it follows closely at first,
      // then less and less, however far the finger goes.
      const move = there ? dx * 0.35 : Math.sign(dx) * GIVE * (1 - Math.exp(-(Math.abs(dx) - 12) / (GIVE * 3)));
      if (page) page.style.transform = `translateX(${caught + move}px)`;
      next = there && Math.abs(dx) >= ENOUGH ? i : null;
    };
    const up = (e: TouchEvent) => {
      if (!finger(e)) return;
      if (swiping) finish(e.type === "touchcancel");
      leave();
    };
    /** The swipe is over: its page opens, or this one goes back in place. */
    const finish = (off: boolean) => {
      if (!from) return;
      const { at, last, open } = now.current;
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
        else if (to === null && i >= 0 && i <= last) to = i;
      }
      if (off) to = null;
      if (to !== null) {
        step();
        open(to);
      }
      // Out of pages, it glides back in its own time.
      const i = at + (dx < 0 ? 1 : -1);
      const ms = i < 0 || i > last ? 460 : 200;
      if (to !== null) {
        // The next page slides in by itself once it's ready. Until then this one
        // stays where the finger left it, instead of going back for a moment.
        const old = page;
        const until = performance.now() + 1000;
        const wait = () => {
          if (page !== old) return;
          if (!old || !seen(old) || performance.now() > until) rest();
          else going = requestAnimationFrame(wait);
        };
        going = requestAnimationFrame(wait);
        return;
      }
      if (page) {
        page.style.transition = `transform ${ms}ms ${ms === 200 ? "var(--ease)" : "cubic-bezier(0.32, 0.72, 0, 1)"}`;
        page.style.transform = "translateX(0)";
      }
      timer = window.setTimeout(rest, ms + 20);
    };
    document.addEventListener("touchstart", down, { passive: true });
    return () => {
      leave();
      rest();
      document.removeEventListener("touchstart", down);
    };
  }, [on]);
}
