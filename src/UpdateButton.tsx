import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { ArrowDownToLine } from "lucide-react";
import { api, type UpdateState } from "./api";

const R = 6;
const LENGTH = 2 * Math.PI * R;

/**
 * Nothing at all, until there's an update: a small ring while anything
 * downloads, then a button once a new Leonida is ready to install.
 */
export default function UpdateButton({ phone = false }: { phone?: boolean }) {
  const [state, setState] = useState<UpdateState>({ progress: null, ready: false });
  const [error, setError] = useState(false);

  useEffect(() => {
    const stop = listen<UpdateState>("update", (e) => setState(e.payload));
    api.updateState().then(setState, () => {});
    return () => void stop.then((f) => f());
  }, []);

  if (phone) return <Pill state={state} error={error} setError={setError} />;

  if (state.progress !== null) {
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
        onClick={() => api.installUpdate().catch(() => {})}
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
function Pill({ state, error, setError }: { state: UpdateState; error: boolean; setError: (e: boolean) => void }) {
  const run = (f: () => Promise<void>) => {
    setError(false);
    f().catch(() => setError(true));
  };
  if (state.progress !== null) {
    const pct = Math.round(state.progress * 100);
    return (
      <span className="update-pill" role="progressbar" aria-label="Downloading the update" aria-valuenow={pct}>
        <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="8" cy="8" r={R} className="update-track" />
          <circle cx="8" cy="8" r={R} className="update-ring" strokeDasharray={LENGTH} strokeDashoffset={LENGTH * (1 - state.progress)} />
        </svg>
        {pct}%
      </span>
    );
  }
  if (state.ready) {
    return (
      <button className="update-pill" onClick={() => run(api.installUpdate)}>
        <ArrowDownToLine size={16} strokeWidth={2} />
        {error ? "Try again" : "Install"}
      </button>
    );
  }
  if (state.version) {
    return (
      <button className="update-pill" onClick={() => run(api.downloadUpdate)}>
        <ArrowDownToLine size={16} strokeWidth={2} />
        {error ? "Try again" : `Update to ${state.version}`}
      </button>
    );
  }
  return null;
}
