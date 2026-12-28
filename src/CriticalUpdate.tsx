import { useState } from "react";
import { ShieldAlert } from "lucide-react";
import { api } from "./api";
import { useUpdate } from "./UpdateButton";

interface Props {
  phone: boolean;
  connected: boolean;
  /** Turns the VPN off, which installs it on phones. */
  onDisconnect: () => void;
}

/**
 * A bar under the title while there's a critical update. It all happens by
 * itself, so the bar says what's next, with a button only where there's
 * something to do sooner.
 */
export default function CriticalUpdate({ phone, connected, onDisconnect }: Props) {
  const { critical, progress } = useUpdate();
  const [busy, setBusy] = useState(false);
  if (!critical) return null;

  const { version, stage } = critical;
  const run = (f: () => Promise<void>) => {
    setBusy(true);
    // What went wrong shows as the bar's next step.
    f()
      .catch(() => {})
      .finally(() => setBusy(false));
  };
  const install = () => run(api.installUpdate);
  const pct = Math.round((progress ?? 0) * 100);
  const after = connected ? "Installs when you turn off the VPN" : "Installs by itself when it's done";

  const [text, action]: [string, [string, () => void] | null] = {
    downloading: [`Downloading Leonida ${version}, ${pct}%. ${after}`, null],
    retrying: ["The download stopped. It goes on by itself in a moment", ["Try now", () => run(api.downloadUpdate)]],
    waiting: [
      `${phone ? "" : "Leonida "}${version} installs when you turn off the VPN`,
      ["Update now", phone ? onDisconnect : install],
    ],
    installing: [`Installing Leonida ${version}. Leonida ${phone ? "closes for a moment" : "restarts by itself"}`, null],
    allow: [`Let Leonida install apps, and ${version} installs by itself`, ["Allow", install]],
    tap: [`Leonida ${version} is ready. Android asks you first`, ["Install", install]],
    failed: [`Leonida ${version} didn't install`, ["Try again", install]],
  }[stage] as [string, [string, () => void] | null];

  return (
    <section className="critical" role="status" aria-label="Critical update">
      <ShieldAlert size={phone ? 22 : 18} strokeWidth={1.5} aria-hidden="true" />
      <p>
        <b>Critical update</b>
        <span>{text}</span>
      </p>
      {action && (
        <button className="primary" disabled={busy} onClick={action[1]}>
          {action[0]}
        </button>
      )}
      {(stage === "downloading" || stage === "installing") && (
        <i className={stage} aria-hidden="true">
          <i style={stage === "downloading" ? { transform: `scaleX(${progress ?? 0})` } : undefined} />
        </i>
      )}
    </section>
  );
}
