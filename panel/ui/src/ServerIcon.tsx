import {
  Briefcase,
  Building2,
  ChevronDown,
  Cloud,
  Crown,
  Film,
  Flame,
  Gamepad2,
  Globe,
  GraduationCap,
  Heart,
  House,
  Leaf,
  Lock,
  type LucideIcon,
  Music,
  Rocket,
  Server,
  Shield,
  Star,
  Wifi,
  Zap,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

// Flags as files, the same set Leonida draws.
const FLAGS = import.meta.glob<string>("../node_modules/flag-icons/flags/4x3/??.svg", {
  query: "?url&no-inline",
  import: "default",
  eager: true,
});
const flagUrl = (code: string) => FLAGS[`../node_modules/flag-icons/flags/4x3/${code}.svg`];
const CODES = Object.keys(FLAGS)
  .map((k) => k.slice(-6, -4))
  .filter((c) => /^[a-z]{2}$/.test(c));

/** The symbols Leonida draws, by the names the panel keeps. */
export const SYMBOLS: [string, LucideIcon, string][] = [
  ["globe", Globe, "Globe"],
  ["shield", Shield, "Shield"],
  ["zap", Zap, "Fast"],
  ["rocket", Rocket, "Rocket"],
  ["star", Star, "Star"],
  ["heart", Heart, "Heart"],
  ["home", House, "Home"],
  ["briefcase", Briefcase, "Work"],
  ["building", Building2, "Office"],
  ["gamepad", Gamepad2, "Games"],
  ["film", Film, "Films"],
  ["music", Music, "Music"],
  ["graduation", GraduationCap, "School"],
  ["cloud", Cloud, "Cloud"],
  ["server", Server, "Server"],
  ["lock", Lock, "Private"],
  ["wifi", Wifi, "Wi-Fi"],
  ["crown", Crown, "Premium"],
  ["flame", Flame, "Hot"],
  ["leaf", Leaf, "Light"],
];

const regions = (() => {
  try {
    return new Intl.DisplayNames(["en"], { type: "region" });
  } catch {
    return null;
  }
})();
const countryName = (code: string) => {
  try {
    return regions?.of(code.toUpperCase()) ?? code.toUpperCase();
  } catch {
    return code.toUpperCase();
  }
};

/** A server's icon as Leonida shows it, or nothing when it's left automatic. */
export function ServerIcon({ icon }: { icon: string }) {
  if (icon.startsWith("flag:")) {
    const src = flagUrl(icon.slice(5));
    return src ? <img className="server-icon flag" src={src} alt="" draggable={false} /> : null;
  }
  const s = SYMBOLS.find(([id]) => id === icon);
  if (!s) return null;
  const Icon = s[1];
  return <Icon className="server-icon" size={16} strokeWidth={1.5} aria-hidden />;
}

/** Choose a symbol or a country's flag, or leave it to the name, from a small menu. */
export function IconPicker({ value, onChange }: { value: string; onChange: (icon: string) => void }) {
  const [open, setOpen] = useState(false);
  const [find, setFind] = useState("");
  const ref = useRef<HTMLDivElement>(null);
  const flags = useMemo(() => {
    const q = find.trim().toLowerCase();
    if (!q) return [];
    return CODES.filter((c) => c === q || countryName(c).toLowerCase().includes(q)).slice(0, 8);
  }, [find]);
  const current = value.startsWith("flag:") ? value.slice(5) : null;
  const label = !value ? "Automatic" : current ? countryName(current) : (SYMBOLS.find(([id]) => id === value)?.[2] ?? value);

  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    // Escape closes the menu, not the window it sits in.
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      setOpen(false);
    };
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", key, true);
    return () => {
      document.removeEventListener("mousedown", away);
      document.removeEventListener("keydown", key, true);
    };
  }, [open]);

  const pick = (icon: string) => {
    onChange(icon);
    setFind("");
    setOpen(false);
  };

  return (
    <div className="label">
      Icon
      <div className="menu-wrap" ref={ref}>
        <button type="button" className="field icon-pick" onClick={() => setOpen(!open)} aria-expanded={open} aria-haspopup="true">
          <span className="item-icon">{value ? <ServerIcon icon={value} /> : <Globe className="server-icon" size={16} strokeWidth={1.5} aria-hidden />}</span>
          <span className="icon-pick-name">{label}</span>
          <ChevronDown size={16} strokeWidth={1.5} className={`chev ${open ? "up" : ""}`} aria-hidden />
        </button>
        {open && (
          <div className="menu icon-menu" role="radiogroup" aria-label="Icon">
            <button type="button" role="radio" aria-checked={value === ""} className={`auto ${value === "" ? "on" : ""}`} onClick={() => pick("")}>
              Automatic, from the name
            </button>
            <div className="icon-grid">
              {SYMBOLS.map(([id, Icon, name]) => (
                <button type="button" key={id} role="radio" aria-checked={value === id} aria-label={name} title={name} className={value === id ? "on" : ""} onClick={() => pick(id)}>
                  <Icon size={16} strokeWidth={1.5} aria-hidden />
                </button>
              ))}
            </div>
            <input className="field" value={find} onChange={(e) => setFind(e.target.value)} placeholder="Find a country's flag" spellCheck={false} autoComplete="off" />
            {flags.length > 0 && (
              <div className="icon-flags">
                {flags.map((c) => (
                  <button type="button" key={c} role="radio" aria-checked={value === `flag:${c}`} className={value === `flag:${c}` ? "on" : ""} onClick={() => pick(`flag:${c}`)}>
                    <img className="server-icon flag" src={flagUrl(c)} alt="" draggable={false} />
                    <span>{countryName(c)}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
