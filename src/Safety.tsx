import { useEffect } from "react";
import { Check, Minus, TriangleAlert } from "lucide-react";
import type { SafetyReport, Settings } from "./api";

const country = (code: string | null) => {
  try {
    return (code && new Intl.DisplayNames(["en"], { type: "region" }).of(code)) || "another country";
  } catch {
    return code ?? "another country";
  }
};

/** What each test found: fine, a problem, or that it couldn't be told. */
const FOUND: Record<string, (r: SafetyReport) => [string, string, string]> = {
  encryption: () => ["Encrypted on the way to the server", "Not encrypted, so your network can read it", "Couldn't tell if it's encrypted"],
  server: () => ["Makes sure it's the real server", "The profile doesn't check that it's the real server", "Couldn't tell if it's the real server"],
  certificates: () => ["Doesn't look inside secure sites", "Shows fake certificates, so it can read what you do", "Couldn't check secure sites"],
  pages: () => ["Doesn't change pages", "Changes pages on their way to you", "Couldn't check if it changes pages"],
  address: () => ["Hides your IP address", "Sites can still see your IP address", "Couldn't check if your IP address is hidden"],
  names: () => ["Your internet provider can't see which sites you open", "Your internet provider can see which sites you open", "Couldn't tell if site names leak"],
  country: (r) => [`Really in ${country(r.said)}`, `Says ${country(r.said)}, but it's in ${country(r.exit)}`, "Couldn't tell which country it's in"],
  usual: () => ["Acts like it did before", "Acts differently than before", "Not enough seen yet to know what's usual"],
};

export const scoreOf = (r: SafetyReport) => (r.score === null ? "Couldn't check" : `${r.score} out of 10`);

/** What the line above the slider says at each level, if anything. Only the highest one also says when all is well. */
export function verdict(r: SafetyReport, level: Settings["security"]): { warns: boolean; text: string } | null {
  const bad = r.tests.filter((t) => t.fine === false).map((t) => t.name);
  // A server does these two on purpose. The rest can be a weak setup.
  const attacks = bad.includes("certificates") || bad.includes("pages");
  const warns = level === "max" ? bad.length > 0 : level === "medium" ? r.score !== null && r.score <= 6 : attacks;
  if (!warns && level !== "max") return null;
  return { warns, text: r.score === null ? "Safety not checked" : warns ? `Safety ${scoreOf(r)}` : "Secure" };
}

interface Props {
  name: string;
  report: SafetyReport;
  /** OpenVPN on phones, where only the profile can be looked at. */
  profileOnly: boolean;
  checking: boolean;
  /** Only while connected to it. */
  onAgain?: () => void;
  onClose: () => void;
}

/** How safe a server looks, and why. */
export default function Safety({ name, report, profileOnly, checking, onAgain, onClose }: Props) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onClose]);
  const problems = report.tests.filter((t) => t.fine === false).length;
  const sum = problems ? `${problems} ${problems === 1 ? "problem" : "problems"} found` : "No problems found";
  // Problems first, then what's fine, then what couldn't be told.
  const place = (fine: boolean | null) => (fine === false ? 0 : fine ? 1 : 2);
  const tests = report.tests.filter((t) => FOUND[t.name]).sort((a, b) => place(a.fine) - place(b.fine));
  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="dialog" role="dialog" aria-modal="true" aria-labelledby="safety-title">
        <h2 id="safety-title">{scoreOf(report)}</h2>
        <p className="dialog-text">
          <bdi>{name}</bdi>. {report.score === null && !problems ? (profileOnly ? "Only the profile could be checked" : "Nothing loaded through it") : sum}
        </p>
        <ul className="safety" aria-busy={checking}>
          {tests.map((t) => {
            const [fine, bad, unknown] = FOUND[t.name](report);
            const Icon = t.fine === null ? Minus : t.fine ? Check : TriangleAlert;
            return (
              <li key={t.name} className={t.fine === false ? "bad" : t.fine ? "" : "unknown"}>
                <Icon size={16} strokeWidth={1.5} aria-hidden />
                <span>{t.fine === null ? unknown : t.fine ? fine : bad}</span>
              </li>
            );
          })}
        </ul>
        <div className="import-actions">
          {onAgain && (
            <button className="ghost" onClick={onAgain} disabled={checking}>
              {checking ? "Checking" : "Check again"}
            </button>
          )}
          <button className="primary" onClick={onClose} autoFocus>
            Done
          </button>
        </div>
      </div>
    </div>
  );
}
