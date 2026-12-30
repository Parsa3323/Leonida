import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { ShieldAlert } from "lucide-react";
import { api, type PanelQuestion } from "./api";

/**
 * A panel asks whether to install its critical update. It stays under the
 * title until it's answered, here, in the notification or by someone else.
 */
export default function PanelAsks({ phone }: { phone: boolean }) {
  const [asks, setAsks] = useState<PanelQuestion[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    // Computers look by themselves; a phone while Leonida is open.
    const look = () => document.visibilityState === "visible" && void api.panelAsks().then(setAsks, () => {});
    const first = setTimeout(look, 3000);
    const every = phone ? setInterval(look, 60_000) : undefined;
    document.addEventListener("visibilitychange", look);
    const changed = listen<PanelQuestion[]>("panel-asks", (e) => (setAsks(e.payload), setError(null)));
    return () => {
      clearTimeout(first);
      clearInterval(every);
      document.removeEventListener("visibilitychange", look);
      void changed.then((f) => f());
    };
  }, [phone]);

  const ask = asks[0];
  if (!ask) return null;
  const answer = async (update: boolean) => {
    setBusy(true);
    setError(null);
    try {
      await api.panelAnswer(ask.sub, ask.id, update);
      setAsks((all) => all.filter((a) => a.id !== ask.id));
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };
  return (
    <section className="critical asks" role="status" aria-label={`Critical update for ${ask.panel}`}>
      <ShieldAlert size={phone ? 22 : 18} strokeWidth={1.5} aria-hidden="true" />
      <p>
        <b>Update <bdi>{ask.panel}</bdi>?</b>
        <span>{error ?? `Version ${ask.version} is critical. The panel restarts for a moment`}</span>
      </p>
      <button className="later" disabled={busy} onClick={() => void answer(false)}>Not now</button>
      <button className="primary" disabled={busy} onClick={() => void answer(true)}>Update</button>
    </section>
  );
}
