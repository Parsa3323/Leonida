import { ArrowDownToLine } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type UpdateInfo } from "./api";

const R = 6;
const LENGTH = 2 * Math.PI * R;
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

/**
 * Nothing at all, until there's a newer panel: then a small button after
 * its name, the same as Leonida's. Clicked, a ring turns while the panel
 * fetches it and restarts, and the page loads again once it's back.
 */
export default function UpdateButton() {
  const [info, setInfo] = useState<UpdateInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const read = () => api.update().then(setInfo, () => {});
    read();
    const t = setInterval(read, 30 * 60 * 1000);
    return () => clearInterval(t);
  }, []);

  if (busy || info?.busy) {
    return (
      <span className="update" role="progressbar" aria-label="Updating the panel">
        <span className="update-dot">
          <svg width="16" height="16" viewBox="0 0 16 16" className="update-spin">
            <circle cx="8" cy="8" r={R} className="update-track" />
            <circle cx="8" cy="8" r={R} className="update-ring" strokeDasharray={LENGTH} strokeDashoffset={LENGTH * 0.7} />
          </svg>
        </span>
      </span>
    );
  }
  if (!info?.available) return null;

  const install = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.installUpdate();
      // The panel restarts into the new one. Wait until it answers again.
      await wait(1500);
      for (let i = 0; i < 60; i++) {
        try {
          await api.status();
          break;
        } catch {
          await wait(1000);
        }
      }
      location.reload();
    } catch (e) {
      setBusy(false);
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const tip = error ?? `Panel ${info.latest} is ready. Restarts the panel`;
  return (
    <button type="button" className={`update ${error ? "failed" : ""}`} title={tip} aria-label={`Update to panel ${info.latest}. Restarts the panel`} onClick={() => void install()}>
      <span className="update-dot">
        <ArrowDownToLine size={14} strokeWidth={2} />
      </span>
    </button>
  );
}

/** The panel's build, quietly, at the foot of the sidebar. */
export function BuildNumber() {
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    api.update().then((i) => setVersion(i.version), () => {});
  }, []);
  if (!version) return null;
  return <p className="build">Build {version}</p>;
}
