import { useEffect, useRef, useState } from "react";
import { isPhone, tick } from "./haptics";

export interface MenuItem {
  label: string;
  danger?: boolean;
  disabled?: boolean;
  run: () => void;
}

interface Open {
  x: number;
  y: number;
  /** Phones: it's above the pressed box, so it grows upwards. */
  above?: boolean;
  items: MenuItem[];
  /** Phones: the box that was pressed, lit up while the menu is open. */
  spot?: DOMRect;
  /** That box itself, when it's a profile's row. */
  row?: HTMLElement | null;
}

/**
 * The box to light up: a profile's row, or a subscription's whole head, its
 * name down to its data left, without the servers under it. It never reaches
 * into the next row, which may be lit as the selected one.
 */
function spotFor(target: Element): DOMRect | undefined {
  const row = target.closest("[data-profile]");
  if (row) return row.getBoundingClientRect();
  const head = target.closest("[data-sub]");
  if (!head) return undefined;
  const group = head.closest(".group") ?? head;
  const g = group.getBoundingClientRect();
  const list = group.querySelector(":scope > .list");
  const { top, bottom: end } = head.getBoundingClientRect();
  // Stuck at the top, its servers have scrolled under it.
  const bottom = Math.max(end + 4, list ? list.getBoundingClientRect().top : g.bottom);
  return new DOMRect(g.left - 4, top - 4, g.width + 8, bottom - top + 4);
}

/** Phones: how long a press opens the menu, and how far the finger may drift meanwhile. */
const HOLD_MS = 450;
const SLOP = 14;

// Phones get a bigger menu, like Android's own, with taller rows.
/** The menu is showing, for the touch handlers set up once. */
let menuUp = false;
const WIDTH = isPhone ? 220 : 176;
const ROW = isPhone ? 48 : 32;

/**
 * Phones: the menu's place for a pressed box, the same wherever the finger
 * was: under it, along its left edge, or above it when there's no room below.
 */
function placeFor(spot: DOMRect, count: number) {
  const height = count * ROW + 16;
  const below = spot.bottom + 8;
  const above = below + height > window.innerHeight - 16;
  return { x: Math.max(12, spot.left), y: Math.max(8, above ? spot.top - 8 - height : below), above };
}

/**
 * Replaces the webview's own right-click menu (Edge's on Windows) everywhere.
 * `itemsFor` says what to show for the element that was clicked; an empty list
 * shows nothing.
 */
export default function ContextMenu({ itemsFor }: { itemsFor: (target: Element) => MenuItem[] }) {
  const [open, setOpen] = useState<Open | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const latest = useRef(itemsFor);
  useEffect(() => {
    menuUp = !!open;
    document.documentElement.classList.toggle("menu-up", !!open);
    // The held row stays at full strength, also one that's greyed out.
    const row = open?.row;
    row?.setAttribute("data-held", "");
    return () => row?.removeAttribute("data-held");
  }, [open]);
  latest.current = itemsFor;

  useEffect(() => {
    const openAt = (target: EventTarget | null, x: number, y: number) => {
      if (root.current?.contains(target as Node)) return false;
      const items = target instanceof Element ? latest.current(target) : [];
      const spot = isPhone && target instanceof Element ? spotFor(target) : undefined;
      setOpen(
        items.length
          ? {
              x: Math.max(8, Math.min(x, window.innerWidth - WIDTH - 8)),
              y: Math.max(8, Math.min(y, window.innerHeight - items.length * ROW - 16)),
              ...(spot && placeFor(spot, items.length)),
              items,
              spot,
              row: isPhone && target instanceof Element ? target.closest<HTMLElement>("[data-profile]") : null,
            }
          : null,
      );
      // At once, so the page can't scroll between the press and the menu.
      menuUp = items.length > 0;
      document.documentElement.classList.toggle("menu-up", menuUp);
      // A long press on a phone lands with one light tap.
      if (items.length && isPhone) tick();
      return items.length > 0;
    };
    const typing = (t: EventTarget | null) => t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement;
    const show = (e: MouseEvent) => {
      e.preventDefault();
      // Phones time their own long press, which allows a finger that drifts a
      // little. Fields keep the system's, which also selects text.
      if (isPhone && !typing(e.target)) return;
      openAt(e.target, e.clientX, e.clientY);
    };
    let hold: { x: number; y: number; timer: number } | null = null;
    let swallowClick = false;
    const cancelHold = () => {
      if (hold) clearTimeout(hold.timer);
      hold = null;
    };
    const touchStart = (e: TouchEvent) => {
      cancelHold();
      swallowClick = false;
      if (e.touches.length !== 1 || typing(e.target)) return;
      const { clientX: x, clientY: y } = e.touches[0];
      const target = e.target;
      hold = {
        x,
        y,
        timer: window.setTimeout(() => {
          hold = null;
          // The finger lifting afterwards mustn't also tap what was held.
          if (openAt(target, x, y)) swallowClick = true;
        }, HOLD_MS),
      };
    };
    const touchMove = (e: TouchEvent) => {
      // With the menu open, the page holds still under the finger.
      if (menuUp && e.cancelable) e.preventDefault();
      if (hold && Math.hypot(e.touches[0].clientX - hold.x, e.touches[0].clientY - hold.y) > SLOP) cancelHold();
    };
    const click = (e: MouseEvent) => {
      if (!swallowClick) return;
      swallowClick = false;
      if (root.current?.contains(e.target as Node)) return;
      e.preventDefault();
      e.stopPropagation();
    };
    if (isPhone) {
      document.addEventListener("touchstart", touchStart, { passive: true });
      document.addEventListener("touchmove", touchMove, { passive: false });
      document.addEventListener("touchend", cancelHold);
      document.addEventListener("touchcancel", cancelHold);
      document.addEventListener("click", click, true);
    }
    const down = (e: MouseEvent) => {
      // The finger lifting off a long press can send a mouse press too.
      if (swallowClick) return;
      if (!root.current?.contains(e.target as Node)) setOpen(null);
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && setOpen(null);
    const close = () => setOpen(null);
    document.addEventListener("contextmenu", show);
    document.addEventListener("mousedown", down);
    document.addEventListener("keydown", key);
    document.addEventListener("scroll", close, true);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    return () => {
      cancelHold();
      document.removeEventListener("touchstart", touchStart);
      document.removeEventListener("touchmove", touchMove);
      document.removeEventListener("touchend", cancelHold);
      document.removeEventListener("touchcancel", cancelHold);
      document.removeEventListener("click", click, true);
      document.removeEventListener("contextmenu", show);
      document.removeEventListener("mousedown", down);
      document.removeEventListener("keydown", key);
      document.removeEventListener("scroll", close, true);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
    };
  }, []);

  if (!open) return null;
  return (
    <>
    {isPhone && (
      <div className={`menu-scrim ${open.spot ? "lit" : ""}`} onClick={() => setOpen(null)}>
        {open.spot && (
          <span
            className="menu-spot"
            style={{ left: open.spot.left, top: open.spot.top, width: open.spot.width, height: open.spot.height, borderRadius: open.row ? getComputedStyle(open.row).borderRadius : undefined }}
          />
        )}
      </div>
    )}
    <div ref={root} className="menu context" role="menu" style={{ left: open.x, top: open.y, width: WIDTH, transformOrigin: open.above ? "bottom left" : undefined }}>
      {open.items.map((i) => (
        <button
          key={i.label}
          role="menuitem"
          className={i.danger ? "danger" : ""}
          disabled={i.disabled}
          // Keep focus and the text selection in the field behind the menu.
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => {
            setOpen(null);
            i.run();
          }}
        >
          {i.label}
        </button>
      ))}
    </div>
    </>
  );
}
