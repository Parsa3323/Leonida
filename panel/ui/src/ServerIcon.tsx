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
import { useMemo, useState } from "react";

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

/** Choose a symbol or a country's flag, or leave it to the name. */
export function IconPicker({ value, onChange }: { value: string; onChange: (icon: string) => void }) {
  const [open, setOpen] = useState(false);
  const [find, setFind] = useState("");
  const flags = useMemo(() => {
    const q = find.trim().toLowerCase();
    if (!q) return [];
    return CODES.filter((c) => c === q || countryName(c).toLowerCase().includes(q)).slice(0, 16);
  }, [find]);
  const current = value.startsWith("flag:") ? value.slice(5) : null;
  const label = !value ? "Automatic" : current ? countryName(current) : (SYMBOLS.find(([id]) => id === value)?.[2] ?? value);
  if (!open) {
    return (
      <div className="label">
        Icon
        <button type="button" className="field icon-pick" onClick={() => setOpen(true)} aria-expanded={false}>
          <span className="item-icon">{value ? <ServerIcon icon={value} /> : <Globe className="server-icon" size={16} strokeWidth={1.5} aria-hidden />}</span>
          <span className="icon-pick-name">{label}</span>
          <ChevronDown size={16} strokeWidth={1.5} aria-hidden />
        </button>
      </div>
    );
  }
  return (
    <div className="label">
      Icon
      <small>What Leonida shows beside it. Automatic uses the flag its name suggests</small>
      <div className="icon-grid" role="radiogroup" aria-label="Icon">
        <button type="button" role="radio" aria-checked={value === ""} className={`auto ${value === "" ? "on" : ""}`} onClick={() => (onChange(""), setOpen(false))}>
          Automatic
        </button>
        {current && (
          <button type="button" role="radio" aria-checked className="on" title={countryName(current)} onClick={() => setOpen(false)}>
            <ServerIcon icon={value} />
          </button>
        )}
        {SYMBOLS.map(([id, Icon, name]) => (
          <button type="button" key={id} role="radio" aria-checked={value === id} aria-label={name} title={name} className={value === id ? "on" : ""} onClick={() => (onChange(id), setOpen(false))}>
            <Icon size={16} strokeWidth={1.5} aria-hidden />
          </button>
        ))}
      </div>
      <input className="field" value={find} onChange={(e) => setFind(e.target.value)} placeholder="Find a country's flag" spellCheck={false} autoComplete="off" />
      {flags.length > 0 && (
        <div className="icon-grid flags">
          {flags.map((c) => (
            <button type="button" key={c} role="radio" aria-checked={value === `flag:${c}`} className={value === `flag:${c}` ? "on" : ""} onClick={() => (onChange(`flag:${c}`), setFind(""), setOpen(false))}>
              <img className="server-icon flag" src={flagUrl(c)} alt="" draggable={false} />
              <span>{countryName(c)}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
