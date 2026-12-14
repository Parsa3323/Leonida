import { ArrowDownToLine } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type UpdateInfo } from "./api";

const R = 6;
const LENGTH = 2 * Math.PI * R;
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const LABEL = {
  download: "Ready to download",
  downloading: "Downloading",
  install: "Ready to install",
  installing: "Installing",
} as const;

/**
 * Nothing at all, until there's a newer panel: then a small round button
 * after its name, the same as Leonida's, that grows into a pill saying it's
 * ready to download. Nothing happens on its own. One click downloads it, and
 * the pill says it's ready to install. Another click installs it, and the page
 * loads again once the panel is back.
 */
export default function UpdateButton() {
  const [info, setInfo] = useState<UpdateInfo | null>(null);
  const [working, setWorking] = useState<"downloading" | "installing" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState(false);

  const read = () => api.update().then(setInfo, () => {});
  useEffect(() => {
    void read();
    const t = setInterval(() => void read(), 30 * 60 * 1000);
    return () => clearInterval(t);
  }, []);

  const shown = !!info && (info.available || info.ready || info.busy || working !== null);
  // Show the circle first, then let it grow into the pill.
  useEffect(() => {
    if (!shown) return setOpen(false);
    const t = setTimeout(() => setOpen(true), 400);
    return () => clearTimeout(t);
  }, [shown]);
  if (!shown || !info) return null;

  const step = working ?? (info.busy ? "downloading" : info.ready ? "install" : "download");

  const download = async () => {
    setWorking("downloading");
    setError(null);
    try {
      await api.downloadUpdate();
      await read();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
    setWorking(null);
  };

  const install = async () => {
    setWorking("installing");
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
      setWorking(null);
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const busy = step === "downloading" || step === "installing";
  const label = error ? "Try again" : LABEL[step];
  const tip = error ?? (step === "install" ? `Installs panel ${info.latest} and restarts the panel` : `Panel ${info.latest}`);
  return (
    <button
      type="button"
      className={`update ${open ? "open" : ""} ${error ? "failed" : ""}`}
      title={tip}
      aria-label={`${label}, panel ${info.latest}`}
      disabled={busy}
      onClick={() => void (step === "install" ? install() : download())}
    >
      <span className="update-icon">
        {busy ? (
          <svg width="16" height="16" viewBox="0 0 16 16" className="update-spin" role="progressbar">
            <circle cx="8" cy="8" r={R} className="update-track" />
            <circle cx="8" cy="8" r={R} className="update-ring" strokeDasharray={LENGTH} strokeDashoffset={LENGTH * 0.7} />
          </svg>
        ) : (
          <ArrowDownToLine size={14} strokeWidth={2} />
        )}
      </span>
      <span className="update-text">{label}</span>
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
