import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { ArrowDownToLine, Pause, Play } from "lucide-react";
import { api, type UpdateState } from "./api";

const R = 6;
const LENGTH = 2 * Math.PI * R;

/** Where Leonida's own update is, kept up to date. */
export function useUpdate() {
  const [state, setState] = useState<UpdateState>({ progress: null, ready: false });
  useEffect(() => {
    const stop = listen<UpdateState>("update", (e) => setState(e.payload));
    api.updateState().then(setState, () => {});
    return () => void stop.then((f) => f());
  }, []);
  return state;
}

/**
 * Nothing at all, until there's an update: a small ring while anything
 * downloads, then a button once a new Leonida is ready to install, and a
 * spinning ring from the click until Leonida restarts into it.
 */
export default function UpdateButton({ phone = false }: { phone?: boolean }) {
  const state = useUpdate();
  const [error, setError] = useState(false);
  /** Installing, until Leonida restarts into the new one or it fails. */
  const [installing, setInstalling] = useState(false);

  // A critical one has a bar of its own, under the title.
  if (state.critical) return null;

  if (phone)
    return (
      <Fit className="update-pill">
        <Pill state={state} error={error} setError={setError} installing={installing} setInstalling={setInstalling} />
      </Fit>
    );

  if (installing) {
    return (
      <span className="update" role="progressbar" aria-label="Installing the update. Leonida restarts by itself" data-tip="Installing" data-tip-below="">
        <span className="update-dot">
          <Spinner />
        </span>
      </span>
    );
  }
  // One that's ready can be installed, whatever else still downloads.
  if (state.progress !== null && !state.ready) {
    return (
      <span
        className="update"
        role="progressbar"
        aria-label="Downloading updates"
        aria-valuenow={Math.round(state.progress * 100)}
      >
        <span className="update-dot">
          <svg width="16" height="16" viewBox="0 0 16 16">
            <circle cx="8" cy="8" r={R} className="update-track" />
            <circle
              cx="8"
              cy="8"
              r={R}
              className="update-ring"
              strokeDasharray={LENGTH}
              strokeDashoffset={LENGTH * (1 - state.progress)}
            />
          </svg>
        </span>
      </span>
    );
  }
  if (state.ready) {
    return (
      <button
        className="update"
        data-tip="Ready to update"
        data-tip-below=""
        aria-label="Ready to update. Restarts Leonida"
        onClick={() => {
          setInstalling(true);
          // Leonida restarts into the new one. If it doesn't, the button comes back.
          api.installUpdate().then(
            () => setTimeout(() => setInstalling(false), 15000),
            () => setInstalling(false),
          );
        }}
      >
        <span className="update-dot">
          <ArrowDownToLine size={14} strokeWidth={2} />
        </span>
      </button>
    );
  }
  return null;
}

/**
 * Phones: a pill at the top right, which does one thing per tap. It finds a
 * new Leonida by itself, but downloads it only when tapped, and installs it
 * only when tapped again.
 */
function Pill({ state, error, setError, installing, setInstalling }: { state: UpdateState; error: boolean; setError: (e: boolean) => void; installing: boolean; setInstalling: (i: boolean) => void }) {
  const run = (f: () => Promise<void>) => {
    setError(false);
    f().catch(() => setError(true));
  };
  if (installing) {
    return (
      <span className="update-pill-in" role="progressbar" aria-label="Installing the update">
        <Spinner />
        Installing
      </span>
    );
  }
  if (state.progress !== null) {
    const pct = Math.round(state.progress * 100);
    const ring = (
      <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="8" cy="8" r={R} className="update-track" />
        <circle cx="8" cy="8" r={R} className="update-ring" strokeDasharray={LENGTH} strokeDashoffset={LENGTH * (1 - state.progress)} />
      </svg>
    );
    // Stopped: it waits, also after Leonida closes, until tapped.
    if (state.paused) {
      return (
        <button className="update-pill-in" aria-label={`${state.failed ? "Try the download again" : "Resume the download"}, ${pct}% done`} onClick={() => run(api.downloadUpdate)}>
          <Play size={14} strokeWidth={2} />
          {state.failed || error ? "Try again" : "Resume"} {pct}%
        </button>
      );
    }
    // Downloading in its own notification: a tap pauses it.
    return (
      <button className="update-pill-in" aria-label={`Downloading the update, ${pct}%. Tap to pause`} onClick={() => run(api.pauseUpdate)}>
        <span className="update-pause">
          {ring}
          <Pause size={8} strokeWidth={0} fill="currentColor" aria-hidden="true" />
        </span>
        {pct}%
      </button>
    );
  }
  if (state.ready) {
    return (
      <button
        className="update-pill-in"
        onClick={() => {
          setError(false);
          setInstalling(true);
          // Android's installer takes over. Installing replaces Leonida, so
          // coming back to it means the popup was cancelled: Install returns
          // straight away. If the popup never showed, it returns after a while.
          api.installUpdate().then(
            () => {
              let away = false;
              const leave = () => (away = true);
              const back = () => {
                if (!away || document.visibilityState === "hidden") return;
                done();
              };
              const done = () => {
                clearTimeout(timer);
                window.removeEventListener("blur", leave);
                window.removeEventListener("focus", back);
                document.removeEventListener("visibilitychange", seen);
                setInstalling(false);
              };
              const seen = () => (document.visibilityState === "hidden" ? leave() : back());
              const timer = setTimeout(() => !away && done(), 15000);
              window.addEventListener("blur", leave);
              window.addEventListener("focus", back);
              document.addEventListener("visibilitychange", seen);
            },
            () => (setInstalling(false), setError(true)),
          );
        }}
      >
        <ArrowDownToLine size={16} strokeWidth={2} />
        {error ? "Try again" : "Install"}
      </button>
    );
  }
  if (state.version) {
    return (
      <button className="update-pill-in" onClick={() => run(api.downloadUpdate)}>
        <ArrowDownToLine size={16} strokeWidth={2} />
        {error ? "Try again" : `Update to ${state.version}`}
      </button>
    );
  }
  return null;
}

/**
 * A box that grows or shrinks to what's inside it, smoothly, whenever that
 * changes: each tap that changes the pill's words resizes it.
 */
function Fit({ className, children }: { className: string; children: React.ReactNode }) {
  const box = useRef<HTMLSpanElement>(null);
  const last = useRef(0);
  useLayoutEffect(() => {
    const el = box.current;
    const inner = el?.firstElementChild as HTMLElement | null;
    if (!el || !inner) {
      last.current = 0;
      return;
    }
    const w = inner.offsetWidth;
    if (w === last.current) return;
    // The first time it shows, at its size straight away.
    if (last.current === 0) {
      el.style.transition = "none";
      el.style.width = `${w}px`;
      void el.offsetWidth;
      el.style.transition = "";
    } else {
      el.style.width = `${w}px`;
    }
    last.current = w;
  });
  return (
    <span className={className} ref={box}>
      {children}
    </span>
  );
}

/** A ring that turns while something has no progress to show. */
function Spinner() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" className="spin">
      <circle cx="8" cy="8" r={R} className="update-track" />
      <circle cx="8" cy="8" r={R} className="update-ring" strokeDasharray={LENGTH} strokeDashoffset={LENGTH * 0.7} />
    </svg>
  );
}
