import { useEffect, useRef, useState } from "react";

export interface MenuItem {
  label: string;
  danger?: boolean;
  disabled?: boolean;
  run: () => void;
}

interface Open {
  x: number;
  y: number;
  items: MenuItem[];
}

const WIDTH = 176;

/**
 * Replaces the webview's own right-click menu (Edge's on Windows) everywhere.
 * `itemsFor` says what to show for the element that was clicked; an empty list
 * shows nothing.
 */
export default function ContextMenu({ itemsFor }: { itemsFor: (target: Element) => MenuItem[] }) {
  const [open, setOpen] = useState<Open | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const latest = useRef(itemsFor);
  latest.current = itemsFor;

  useEffect(() => {
    const show = (e: MouseEvent) => {
      e.preventDefault();
      if (root.current?.contains(e.target as Node)) return;
      const items = e.target instanceof Element ? latest.current(e.target) : [];
      setOpen(
        items.length
          ? {
              x: Math.max(8, Math.min(e.clientX, window.innerWidth - WIDTH - 8)),
              y: Math.max(8, Math.min(e.clientY, window.innerHeight - items.length * 32 - 16)),
              items,
            }
          : null,
      );
    };
    const down = (e: MouseEvent) => {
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
    <div ref={root} className="menu context" role="menu" style={{ left: open.x, top: open.y, width: WIDTH }}>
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
  );
}
