import type { Profile } from "./api";

const FLAG = /([\u{1F1E6}-\u{1F1FF}])([\u{1F1E6}-\u{1F1FF}])/u;
const EMOJI = /[\p{Extended_Pictographic}\u{1F1E6}-\u{1F1FF}\u{FE0F}\u{200D}\u{20E3}]/gu;

/** Split a provider's profile name into a country code and plain text. */
export function cleanName(raw: string): { country: string | null; text: string } {
  const m = raw.match(FLAG);
  const country = m
    ? String.fromCharCode(m[1].codePointAt(0)! - 0x1f1e6 + 65, m[2].codePointAt(0)! - 0x1f1e6 + 65)
    : null;
  const text = raw
    .replace(EMOJI, " ")
    .replace(/[|•·]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  return { country, text: text || raw.trim() };
}

const INFO_HOSTS = new Set(["1.1.1.1", "0.0.0.0", "127.0.0.1", "8.8.8.8", "localhost", "1.0.0.1"]);

/**
 * Many panels add fake entries that only carry a message, like data left or
 * the client version, pointed at an address that isn't a real server.
 */
export function isInfoEntry(p: Profile) {
  return !!p.subscription_id && !!p.host && INFO_HOSTS.has(p.host);
}

export function hostOf(url: string) {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

export function timeAgo(ms: number, now = Date.now()) {
  const m = Math.round((now - ms) / 60000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  return `${Math.round(h / 24)} d ago`;
}
