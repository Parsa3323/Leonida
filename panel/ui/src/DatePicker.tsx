import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { CalendarDays, ChevronLeft, ChevronRight } from "lucide-react";

/** `YYYY-MM-DD` in local time. */
const iso = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
const parse = (v: string) => {
  const [y, m, d] = v.split("-").map(Number);
  return new Date(y, m - 1, d);
};
const addMonths = (d: Date, n: number) => {
  const r = new Date(d.getFullYear(), d.getMonth() + n, 1);
  r.setDate(Math.min(d.getDate(), new Date(r.getFullYear(), r.getMonth() + 1, 0).getDate()));
  return r;
};

const monthName = new Intl.DateTimeFormat(undefined, { month: "long", year: "numeric" });
const longDate = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "long", year: "numeric" });
const weekdays = Array.from({ length: 7 }, (_, i) =>
  new Intl.DateTimeFormat(undefined, { weekday: "narrow" }).format(new Date(2024, 0, 7 + i)),
);

interface Props {
  value: string;
  onChange: (v: string) => void;
  /** Shown when there's no date. */
  empty: string;
}

/** A date field with the app's own calendar instead of the browser's. */
export default function DatePicker({ value, onChange, empty }: Props) {
  const [open, setOpen] = useState(false);
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const [month, setMonth] = useState(() => (value ? parse(value) : today));
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const pop = useRef<HTMLDivElement>(null);

  // Fixed to the window, so a scrolling dialog doesn't cut it off.
  useLayoutEffect(() => {
    if (!open || !button.current || !pop.current) return;
    const b = button.current.getBoundingClientRect();
    const h = pop.current.offsetHeight;
    const below = b.bottom + 8 + h <= window.innerHeight - 8;
    setPos({ left: Math.min(b.left, window.innerWidth - pop.current.offsetWidth - 8), top: below ? b.bottom + 8 : Math.max(8, b.top - 8 - h) });
  }, [open, month]);

  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => {
      const t = e.target as Node;
      if (!pop.current?.contains(t) && !button.current?.contains(t)) setOpen(false);
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  const pick = (d: Date) => {
    onChange(iso(d));
    setOpen(false);
    button.current?.focus();
  };

  // Six weeks, starting on the Sunday on or before the 1st.
  const first = new Date(month.getFullYear(), month.getMonth(), 1);
  const start = new Date(first);
  start.setDate(1 - first.getDay());
  const days = Array.from({ length: 42 }, (_, i) => new Date(start.getFullYear(), start.getMonth(), start.getDate() + i));
  const chosen = value ? iso(parse(value)) : "";

  return (
    <>
      <button
        type="button"
        ref={button}
        className={`field date-field ${value ? "" : "placeholder"}`}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => {
          setMonth(value ? parse(value) : today);
          setPos(null);
          setOpen((v) => !v);
        }}
      >
        <span>{value ? longDate.format(parse(value)) : empty}</span>
        <CalendarDays size={16} strokeWidth={1.5} />
      </button>
      {open && (
        <div
          ref={pop}
          className="calendar"
          role="dialog"
          aria-label="Choose a date"
          style={pos ? { left: pos.left, top: pos.top } : { visibility: "hidden" }}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              // Closes the calendar, not the dialog under it.
              e.stopPropagation();
              setOpen(false);
              button.current?.focus();
            }
          }}
        >
          <div className="calendar-head">
            <span>{monthName.format(month)}</span>
            <button type="button" className="icon-btn" aria-label="Previous month" onClick={() => setMonth((m) => addMonths(m, -1))}>
              <ChevronLeft size={16} strokeWidth={1.5} />
            </button>
            <button type="button" className="icon-btn" aria-label="Next month" onClick={() => setMonth((m) => addMonths(m, 1))}>
              <ChevronRight size={16} strokeWidth={1.5} />
            </button>
          </div>
          <div className="calendar-grid" role="grid">
            {weekdays.map((w, i) => (
              <span key={i} className="weekday" aria-hidden="true">{w}</span>
            ))}
            {days.map((d) => {
              const key = iso(d);
              const past = d < today;
              return (
                <button
                  type="button"
                  key={key}
                  className={`day ${d.getMonth() !== month.getMonth() ? "other" : ""} ${key === iso(today) ? "today" : ""} ${key === chosen ? "chosen" : ""}`}
                  disabled={past}
                  aria-pressed={key === chosen}
                  aria-label={longDate.format(d)}
                  onClick={() => pick(d)}
                >
                  {d.getDate()}
                </button>
              );
            })}
          </div>
          <div className="calendar-foot">
            {[
              ["1 month", 1],
              ["1 year", 12],
            ].map(([label, n]) => (
              <button type="button" key={label} className="chip" onClick={() => pick(addMonths(today, n as number))}>
                {label}
              </button>
            ))}
            <button
              type="button"
              className="chip push"
              onClick={() => {
                onChange("");
                setOpen(false);
              }}
            >
              No end
            </button>
          </div>
        </div>
      )}
    </>
  );
}
