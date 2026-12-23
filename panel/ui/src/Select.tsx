import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown } from "lucide-react";

export interface Choice {
  value: string;
  name: string;
  /** Choices next to each other in the same group share its title. */
  group?: string;
}

/** A field that picks one of a list, with Leonida's own menu instead of the browser's. */
export default function Select({ label, value, options, onChange }: { label: string; value: string; options: Choice[]; onChange: (v: string) => void }) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ left: number; width: number; top?: number; bottom?: number; most: number } | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const typed = useRef({ text: "", at: 0 });

  // Fixed to the window, so a scrolling side doesn't cut it off.
  useLayoutEffect(() => {
    if (!open || !button.current || !menu.current) return;
    const b = button.current.getBoundingClientRect();
    const [above, below] = [b.top - 16, window.innerHeight - b.bottom - 16];
    const down = below >= Math.min(menu.current.scrollHeight, 280) || below >= above;
    setPos({ left: b.left, width: b.width, most: Math.min(320, down ? below : above), ...(down ? { top: b.bottom + 8 } : { bottom: window.innerHeight - b.top + 8 }) });
  }, [open]);
  useEffect(() => {
    if (!open || !pos) return;
    const now = menu.current?.querySelector<HTMLElement>("[aria-selected=true]") ?? menu.current?.querySelector<HTMLElement>("button");
    now?.focus({ preventScroll: true });
    now?.scrollIntoView({ block: "center" });
  }, [open, pos]);
  useEffect(() => {
    if (!open) return;
    const away = (e: Event) => {
      const t = e.target as Node;
      if (!menu.current?.contains(t) && !button.current?.contains(t)) setOpen(false);
    };
    const moved = () => setOpen(false);
    document.addEventListener("pointerdown", away, true);
    document.addEventListener("scroll", away, true);
    window.addEventListener("resize", moved);
    return () => {
      document.removeEventListener("pointerdown", away, true);
      document.removeEventListener("scroll", away, true);
      window.removeEventListener("resize", moved);
    };
  }, [open]);

  const close = () => {
    setOpen(false);
    button.current?.focus();
  };
  const show = () => (setPos(null), setOpen(true));
  const onKeyDown = (e: React.KeyboardEvent) => {
    const items = Array.from(menu.current?.querySelectorAll("button") ?? []);
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    // Only for the menu, not for what's under it.
    e.nativeEvent.stopImmediatePropagation();
    if (e.key === "Escape") close();
    else if (e.key === "Tab") setOpen(false);
    else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      items[(at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
    } else if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      items[e.key === "Home" ? 0 : items.length - 1]?.focus();
    } else if (e.key.length === 1 && e.key !== " " && !e.ctrlKey && !e.metaKey) {
      // Typing goes to what starts with it.
      typed.current = { text: e.timeStamp - typed.current.at < 800 ? typed.current.text + e.key.toLowerCase() : e.key.toLowerCase(), at: e.timeStamp };
      const i = options.findIndex((o) => o.name.toLowerCase().startsWith(typed.current.text));
      if (i >= 0) items[i]?.focus();
    }
  };

  return (
    <>
      <button
        type="button"
        ref={button}
        className="field select"
        aria-label={`${label}: ${options.find((o) => o.value === value)?.name ?? ""}`}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => (open ? setOpen(false) : show())}
        onKeyDown={(e) => {
          if (open || (e.key !== "ArrowDown" && e.key !== "ArrowUp")) return;
          e.preventDefault();
          show();
        }}
      >
        <span><bdi>{options.find((o) => o.value === value)?.name}</bdi></span>
        <ChevronDown size={16} strokeWidth={1.5} className={`chev ${open ? "up" : ""}`} />
      </button>
      {open && createPortal(
        <div
          ref={menu}
          className="menu select-menu"
          role="listbox"
          aria-label={label}
          onKeyDown={onKeyDown}
          style={pos ? { left: pos.left, width: pos.width, top: pos.top ?? "auto", bottom: pos.bottom, maxHeight: pos.most } : { visibility: "hidden" }}
        >
          {options.map((o, i) => (
            <div key={o.value} role="presentation">
              {o.group && o.group !== options[i - 1]?.group && <small>{o.group}</small>}
              <button
                type="button"
                role="option"
                aria-selected={o.value === value}
                onClick={() => {
                  close();
                  if (o.value !== value) onChange(o.value);
                }}
              >
                <bdi>{o.name}</bdi>
                {o.value === value && <Check size={16} strokeWidth={1.5} />}
              </button>
            </div>
          ))}
        </div>,
        document.body,
      )}
    </>
  );
}
