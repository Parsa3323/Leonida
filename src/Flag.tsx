import {
  Briefcase,
  Building2,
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

// Windows has no flag emoji, so flags are bundled as images. Kept as files
// rather than inlined, because the CSP doesn't allow data: images.
const FLAGS = import.meta.glob<string>("../node_modules/flag-icons/flags/4x3/??.svg", {
  query: "?url&no-inline",
  import: "default",
  eager: true,
});

/** The symbols a Leonida Panel's owner can give a server, by the panel's names. */
const SYMBOLS: Record<string, LucideIcon> = {
  globe: Globe,
  shield: Shield,
  zap: Zap,
  rocket: Rocket,
  star: Star,
  heart: Heart,
  home: House,
  briefcase: Briefcase,
  building: Building2,
  gamepad: Gamepad2,
  film: Film,
  music: Music,
  graduation: GraduationCap,
  cloud: Cloud,
  server: Server,
  lock: Lock,
  wifi: Wifi,
  crown: Crown,
  flame: Flame,
  leaf: Leaf,
};

/** The country to show for a server and its flag's file, if there is one. */
export function flagOf(country: string | null, icon?: string): { code: string | null; src: string | undefined } {
  const chosen = icon?.startsWith("flag:") ? icon.slice(5) : null;
  // A symbol the owner chose wins over the flag the name suggests.
  const code = chosen ?? (icon && SYMBOLS[icon] ? null : country);
  return { code, src: code ? FLAGS[`../node_modules/flag-icons/flags/4x3/${code.toLowerCase()}.svg`] : undefined };
}

/**
 * A country's flag, or a globe when the profile doesn't name a country. An
 * icon chosen on the panel, a flag or a symbol, comes first.
 */
export default function Flag({ country, icon }: { country: string | null; icon?: string }) {
  const { code, src } = flagOf(country, icon);
  const Symbol = (icon && SYMBOLS[icon]) || Globe;
  return (
    <span className="flag">
      {src ? <img src={src} alt={code ?? ""} draggable={false} /> : <Symbol size={16} strokeWidth={1.5} aria-hidden />}
    </span>
  );
}
