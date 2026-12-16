import { ArrowDownToLine } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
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
 * ready to download when hovered. Nothing happens on its own. One click downloads it, and
 * the pill says it's ready to install. Another click installs it, and the page
 * loads again once the panel is back.
 */
export default function UpdateButton() {
  const [info, setInfo] = useState<UpdateInfo | null>(null);
  const [working, setWorking] = useState<"downloading" | "installing" | null>(null);
  const [error, setError] = useState<string | null>(null);
  // The pill's full width, for it to grow or shrink to smoothly each time
  // its words change.
  const inner = useRef<HTMLSpanElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (inner.current && button.current) button.current.style.setProperty("--full", `${inner.current.offsetWidth}px`);
  });

  const read = () => api.update().then(setInfo, () => {});
  useEffect(() => {
    void read();
    const t = setInterval(() => void read(), 30 * 60 * 1000);
    return () => clearInterval(t);
  }, []);

  const shown = !!info && (info.available || info.ready || info.busy || working !== null);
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
  // A circle until hovered, but a pill while it works and once it's ready to install.
  const open = busy || step === "install" || !!error;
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
      ref={button}
    >
      <span className="update-in" ref={inner}>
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
