import { isPhone, toggled } from "./haptics";
import { useEffect, useId, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";

interface Base {
  name: string;
  about?: string;
}

function Row({ name, about, id, error, tall, children }: Base & {
  id: string;
  error?: string | null;
  /** The control goes below. */
  tall?: boolean;
  children: React.ReactNode;
}) {
  return (
    <div className={`setting ${tall ? "tall" : ""}`}>
      <div className="setting-text">
        <span id={id}>{name}</span>
        {about && <small>{about}</small>}
        {error && <small className="error">{error}</small>}
      </div>
      {children}
    </div>
  );
}

/** `asks` when turning it off opens a question first, which then does the feel. */
export function Switch({ name, about, value, disabled, asks, onChange }: Base & { value: boolean; disabled?: boolean; asks?: boolean; onChange: (v: boolean) => void }) {
  const id = useId();
  return (
    <Row name={name} about={about} id={id}>
      <button className="switch" role="switch" aria-checked={value} aria-labelledby={id} disabled={disabled} onClick={() => (asks && value ? undefined : toggled(!value), onChange(!value))} />
    </Row>
  );
}

type Option = string | number;

export function Pick<T extends Option>({ name, about, value, options, disabled, onChange }: Base & {
  value: T;
  options: [T, string][];
  disabled?: boolean;
  onChange: (v: T) => void;
}) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const list = menu.current;
    const button = wrap.current?.getBoundingClientRect();
    list?.querySelector<HTMLElement>("[aria-checked=true], button")?.focus({ preventScroll: isPhone });
    // Phones: it opens upwards when it would end up behind the bar at the bottom.
    if (isPhone && list && button) {
      const up = button.bottom + 8 + list.offsetHeight > window.innerHeight - 104 && button.top - 8 - list.offsetHeight > 120;
      list.classList.toggle("up", up);
      const checked = list.querySelector<HTMLElement>("[aria-checked=true]");
      if (checked) list.scrollTop = checked.offsetTop - list.clientHeight / 2 + checked.offsetHeight / 2;
      if (!up) list.closest(".scroll")?.scrollBy({ top: Math.max(0, button.bottom + 8 + list.offsetHeight - (window.innerHeight - 104)), behavior: "smooth" });
    } else list?.scrollIntoView({ block: "nearest" });
    const away = (e: MouseEvent) => !wrap.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  // Android's back gives the page an Escape, not the menu.
  useEffect(() => {
    if (!open) return;
    const key = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [open]);

  const close = () => {
    setOpen(false);
    wrap.current?.querySelector("button")?.focus();
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (!open) return;
    if (e.key === "Escape") {
      // Only the menu, not the settings page.
      e.nativeEvent.stopPropagation();
      close();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const items = Array.from(menu.current?.querySelectorAll("button") ?? []);
      const at = items.indexOf(document.activeElement as HTMLButtonElement) + (e.key === "ArrowDown" ? 1 : -1);
      items[(at + items.length) % items.length]?.focus();
    } else if (e.key === "Tab") setOpen(false);
  };

  return (
    <Row name={name} about={about} id={id}>
      <div className="menu-wrap" ref={wrap} onKeyDown={onKeyDown}>
        <button
          className={`ghost ${open ? "active" : ""}`}
          aria-labelledby={`${id} ${id}v`}
          aria-haspopup="menu"
          disabled={disabled}
          aria-expanded={open}
          onClick={() => setOpen((v) => !v)}
        >
          <span id={`${id}v`}>{options.find(([v]) => v === value)?.[1] ?? value}</span>
          <ChevronDown size={16} strokeWidth={1.5} className={`chev ${open ? "up" : ""}`} />
        </button>
        {open && isPhone && <div className="menu-catch" onClick={close} />}
        {open && (
          <div className="menu pick" role="menu" aria-labelledby={id} ref={menu}>
            {options.map(([v, label]) => (
              <button
                key={v}
                role="menuitemradio"
                aria-checked={v === value}
                onClick={() => {
                  close();
                  if (v !== value) onChange(v);
                }}
              >
                {label}
                {v === value ? <Check size={16} strokeWidth={1.5} /> : null}
              </button>
            ))}
          </div>
        )}
      </div>
    </Row>
  );
}

/** What's being typed, saved when the user leaves the field. */
function useDraft(value: string, save: (text: string) => string | null | void) {
  const [draft, setDraft] = useState(value);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setDraft(value);
    setError(null);
  }, [value]);
  return {
    draft,
    setDraft,
    error,
    onBlur: () => setError(draft === value ? null : (save(draft.trim()) ?? null)),
  };
}

const onEnter = (e: React.KeyboardEvent<HTMLInputElement>) => e.key === "Enter" && e.currentTarget.blur();

export function Text({ name, about, value, placeholder, secret, wide, check, onChange }: Base & {
  value: string;
  placeholder?: string;
  secret?: boolean;
  wide?: boolean;
  /** Says what's wrong. */
  check?: (v: string) => string | null;
  onChange: (v: string) => void;
}) {
  const id = useId();
  const { draft, setDraft, error, onBlur } = useDraft(value, (text) => {
    const wrong = check?.(text);
    if (!wrong) onChange(text);
    return wrong;
  });
  return (
    <Row name={name} about={about} id={id} error={error} tall={wide}>
      <input
        className="field"
        type={secret ? "password" : "text"}
        aria-labelledby={id}
        aria-invalid={!!error}
        placeholder={placeholder}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={onBlur}
        onKeyDown={onEnter}
        spellCheck={false}
        autoComplete="off"
      />
    </Row>
  );
}

export function Num({ name, about, value, min, max, auto, unit, onChange }: Base & {
  value: number;
  min: number;
  max: number;
  /** Empty means automatic, saved as 0. */
  auto?: boolean;
  unit?: string;
  onChange: (v: number) => void;
}) {
  const id = useId();
  const { draft, setDraft, error, onBlur } = useDraft(auto && !value ? "" : String(value), (text) => {
    if (auto && (text === "" || text === "0")) {
      setDraft("");
      return void onChange(0);
    }
    const n = Number(text);
    if (!/^\d+$/.test(text) || n < min || n > max) return `A number from ${min} to ${max}`;
    onChange(n);
  });
  return (
    <Row name={name} about={about} id={id} error={error}>
      <span className="num">
        <input
          className="field"
          inputMode="numeric"
          aria-labelledby={id}
          aria-invalid={!!error}
          placeholder={auto ? "Auto" : undefined}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={onBlur}
          onKeyDown={onEnter}
          autoComplete="off"
        />
        {unit && <small>{unit}</small>}
      </span>
    </Row>
  );
}

/** One thing on each line. */
export function Lines({ name, about, value, placeholder, onChange }: Base & {
  value: string[];
  placeholder?: string;
  onChange: (v: string[]) => void;
}) {
  const id = useId();
  const { draft, setDraft, onBlur } = useDraft(value.join("\n"), (text) => {
    const lines = text.split("\n").map((l) => l.trim());
    onChange(lines.filter(Boolean));
  });
  return (
    <Row name={name} about={about} id={id} tall>
      <textarea
        className="field"
        aria-labelledby={id}
        placeholder={placeholder}
        rows={Math.min(8, Math.max(2, draft.split("\n").length))}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={onBlur}
        spellCheck={false}
      />
    </Row>
  );
}
