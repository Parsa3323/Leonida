import { Globe } from "lucide-react";

// Windows has no flag emoji, so flags are bundled as images. Kept as files
// rather than inlined, because the CSP doesn't allow data: images.
const FLAGS = import.meta.glob<string>("../node_modules/flag-icons/flags/4x3/??.svg", {
  query: "?url&no-inline",
  import: "default",
  eager: true,
});

/** A country's flag, or a globe when the profile doesn't name a country. */
export default function Flag({ country }: { country: string | null }) {
  const src = country && FLAGS[`../node_modules/flag-icons/flags/4x3/${country.toLowerCase()}.svg`];
  return (
    <span className="flag">
      {src ? <img src={src} alt={country} draggable={false} /> : <Globe size={16} strokeWidth={1.5} aria-hidden />}
    </span>
  );
}
