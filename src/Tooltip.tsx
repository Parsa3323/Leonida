import { useEffect, useState } from "react";
import { isPhone } from "./haptics";

interface Tip {
  text: string;
  right: number;
  y: number;
}

const DELAY = 250;

/** Shows the `data-tip` text of whatever is hovered or focused by keyboard. */
export default function Tooltip() {
  const [tip, setTip] = useState<Tip | null>(null);

  useEffect(() => {
    // A long press counts as hovering on a phone, and the tip would stay.
    if (isPhone) return;
    let timer: number | undefined;
    let over: Element | null = null;
    const hide = () => {
      clearTimeout(timer);
      over = null;
      setTip(null);
    };
    const show = (e: Event) => {
      const el = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-tip]") : null;
      if (el === over) return;
      hide();
      if (!el || (e.type === "focusin" && !el.matches(":focus-visible"))) return;
      over = el;
      timer = window.setTimeout(() => {
        const r = el.getBoundingClientRect();
        if ("tipBelow" in el.dataset) {
          setTip({ text: el.dataset.tip!, right: window.innerWidth - r.right, y: r.bottom + 16 });
          return;
        }
        // Sits inside the row, left of the ping, so it never covers a neighbour.
        setTip({ text: el.dataset.tip!, right: window.innerWidth - r.right + 80, y: r.top + r.height / 2 });
      }, DELAY);
    };
    document.addEventListener("mouseover", show);
    document.addEventListener("focusin", show);
    document.addEventListener("focusout", hide);
    document.addEventListener("mousedown", hide);
    document.addEventListener("scroll", hide, true);
    document.documentElement.addEventListener("mouseleave", hide);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("mouseover", show);
      document.removeEventListener("focusin", show);
      document.removeEventListener("focusout", hide);
      document.removeEventListener("mousedown", hide);
      document.removeEventListener("scroll", hide, true);
      document.documentElement.removeEventListener("mouseleave", hide);
    };
  }, []);

  if (!tip) return null;
  return (
    <div
      className="tip"
      role="tooltip"
      style={{ right: tip.right, top: tip.y }}
    >
      {tip.text}
    </div>
  );
}
