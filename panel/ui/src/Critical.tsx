import { useEffect, useState } from "react";
import { ShieldAlert } from "lucide-react";
import { api, type Care, type CriticalAction, type PanelSettings, type UpdateInfo } from "./api";
import { allowNotifications, canNotify, notifyHere, notifying, subscribe } from "./notify";
import Select from "./Select";
import { Switch } from "./App";

const text = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** The panel's updates, read again every so often and sooner while something's going on. */
function useUpdate() {
  const [info, setInfo] = useState<UpdateInfo | null>(null);
  const read = () => api.update().then(setInfo, () => {});
  const going = !!info?.care.critical;
  useEffect(() => {
    void read();
    const t = setInterval(() => void read(), going ? 10_000 : 60_000);
    return () => clearInterval(t);
  }, [going]);
  return [info, read] as const;
}

/** Over every page while a critical update waits for an answer, or installs. */
export function CriticalBar() {
  const [info, read] = useUpdate();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const care = info?.care;
  const ask = care?.ask ?? null;
  // Admins couldn't be reached, so it's on this browser.
  useEffect(() => {
    if (ask?.browser) void notifyHere(ask.id);
  }, [ask?.id, ask?.browser]);
  // Kept up to date with the panel, as browsers change where they're reached.
  useEffect(() => {
    if (notifying()) void subscribe();
  }, []);
  // It restarts into the new one: load the page again once it's back.
  useEffect(() => {
    if (!care?.updating) return;
    const from = info?.version;
    const t = setInterval(() => api.update().then((i) => i.version !== from && location.reload(), () => {}), 2000);
    return () => clearInterval(t);
  }, [care?.updating]);

  if (!care || (!ask && !care.updating)) return null;
  const answer = async (update: boolean) => {
    setBusy(true);
    setError(null);
    try {
      await api.answerUpdate(ask!.id, update);
    } catch (e) {
      setError(text(e));
    }
    await read();
    setBusy(false);
  };
  return (
    <section className="critical-bar" role="status" aria-label="Critical update">
      <ShieldAlert size={18} strokeWidth={1.5} />
      <p>
        <b>{care.updating ? "Installing a critical update" : `Critical update ${ask!.version}`}</b>
        <span>
          {error ??
            (care.updating
              ? "The panel restarts by itself"
              : care.failed
                ? `It didn't work: ${care.failed}`
                : (ask!.why ?? (ask!.shown ? "An admin has it on their device" : "Asking the admins in Leonida")))}
        </span>
      </p>
      {!care.updating && (
        <>
          <button type="button" className="ghost" disabled={busy} onClick={() => void answer(false)}>Not now</button>
          <button type="button" className="primary" disabled={busy} onClick={() => void answer(true)}>Update</button>
        </>
      )}
    </section>
  );
}

const ACTIONS: { value: CriticalAction; name: string; about: string }[] = [
  { value: "install", name: "Install automatically", about: "It downloads and installs as soon as it's out. The panel restarts, and connections that go through it drop for a few seconds" },
  { value: "warn", name: "Warn", about: "Admins are asked in their Leonida whether to update. The question stays on their device until someone answers. If no admin is signed in, or none can be reached, this panel sends you a browser notification instead" },
  { value: "ignore", name: "Ignore", about: "Nobody is asked. The update button beside the panel's name still shows it" },
];

/** Settings, Updates: what a critical update does. Changes count at once. */
export function CriticalSettings({ settings, save }: { settings: PanelSettings; save: (s: PanelSettings) => Promise<void> }) {
  const [info, read] = useUpdate();
  const [error, setError] = useState<string | null>(null);
  const [state, setState] = useState<"closed" | "open" | "no" | null>(null);
  const [tried, setTried] = useState(false);
  const action = settings.critical ?? "warn";
  const care: Care | undefined = info?.care;
  const allow = async () => {
    setState(await allowNotifications());
    await read();
  };
  const change = async (s: Partial<PanelSettings>) => {
    setError(null);
    // Asked right here, while the browser still counts it as the owner's click.
    const allowed = s.critical === "warn" && canNotify() ? allow() : null;
    try {
      await save({ ...settings, ...s });
      await allowed;
      await read();
    } catch (e) {
      setError(text(e));
    }
  };
  const has = notifying();
  return (
    <section className="group" aria-labelledby="critical-head">
      <div className="group-head"><h2 id="critical-head">Critical updates</h2></div>
      <div className="setting">
        <span className="setting-text">
          When one comes out
          <small>{ACTIONS.find((a) => a.value === action)?.about}</small>
        </span>
        <Select label="When a critical update comes out" value={action} options={ACTIONS} onChange={(v) => void change({ critical: v as CriticalAction })} />
      </div>
      {action === "warn" && care && (
        <ul className="reach">
          <li className={care.admins && care.private ? "ok" : ""}>
            <b>In Leonida</b>
            <span>
              {!care.private
                ? "Off, as the panel's address doesn't start with https://. Without it, someone on the network could answer for an admin"
                : care.admins === 0
                  ? "No admin is signed in. Open a user and set their role to Admin"
                  : `${care.admins === 1 ? "1 admin is" : `${care.admins} admins are`} signed in and will be asked`}
            </span>
          </li>
          <li className={has ? "ok" : ""}>
            <b>In your browser</b>
            <span>
              {!canNotify()
                ? "This browser only allows it when the panel is opened over https://"
                : !has
                  ? Notification.permission === "denied"
                    ? "Blocked. Allow notifications for this page in the browser's settings"
                    : "Not allowed yet"
                  : state === "open" || care.browsers === 0
                    ? "Only while the panel is open in it, as this browser takes no notifications for closed pages"
                    : "Also while the panel is closed, as long as the browser runs"}
            </span>
            {canNotify() && !has && Notification.permission !== "denied" && <button type="button" className="ghost" onClick={() => void allow()}>Allow</button>}
            {has && care.browsers > 0 && <button type="button" className="ghost" onClick={() => void api.tryPush().then(() => setTried(true), (e) => setError(text(e)))}>{tried ? "Sent" : "Send a test"}</button>}
          </li>
        </ul>
      )}
      <Switch
        id="critical-download"
        label="Download them automatically"
        hint={action === "install" ? "Always on while they install automatically" : "Ready to install the moment someone says yes. Other updates still wait for your click"}
        on={action === "install" || (settings.critical_download ?? false)}
        disabled={action === "install"}
        onChange={(v) => void change({ critical_download: v })}
      />
      {care?.last && <p className="mode-note">{care.last.by} chose {care.last.update ? "to update to" : "not to install"} {care.last.version} on {new Date(care.last.at * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}</p>}
      {info && !info.supported && <p className="mode-note">This panel was built from source, so it doesn't update itself</p>}
      {error && <p className="mode-note error">{error}</p>}
    </section>
  );
}
