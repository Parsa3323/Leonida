import { useEffect, useRef, useState } from "react";
import { ChevronRight, CircleHelp, Monitor, MonitorSmartphone, Nfc, Pencil, Plus, Smartphone, X } from "lucide-react";
import { api, type NearbyDevice, type PairingView, type Settings as Values } from "./api";
import { brief } from "./brief";
import DeviceGuide from "./DeviceGuide";
import { Switch } from "./fields";
import { TEST } from "./LeoShare";

/** This device's name, changed right where it stands. */
function Name({ value, onChange }: { value: string; onChange: (name: string) => void }) {
  const [draft, setDraft] = useState(value);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => setDraft(value), [value]);
  return (
    <label className="dev-name">
      <input
        ref={field}
        aria-label="This device's name"
        value={draft}
        // As wide as the name, so the pencil follows it.
        size={Math.max(4, draft.length)}
        maxLength={40}
        spellCheck={false}
        autoComplete="off"
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => {
          const name = draft.trim();
          if (!name) setDraft(value);
          else if (name !== value) onChange(name);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") field.current?.blur();
          if (e.key === "Escape") {
            e.stopPropagation();
            setDraft(value);
          }
        }}
      />
      <Pencil size={14} strokeWidth={1.5} aria-hidden />
    </label>
  );
}

/** What the page showed last, so it opens complete and only then looks again. */
let last: { view: PairingView | null; nfc: boolean } = { view: null, nfc: TEST };
/** Settings asks ahead, before the page is opened. */
export const askDevices = (phone: boolean) => {
  void api.getPairing().then((view) => (last.view = view), () => {});
  if (phone && !TEST) void api.leoShare("state").then((s) => (last.nfc = s !== "none"), () => {});
};

/** Paired devices share one connection: this device, a line to each one
 * paired with it, and pairing a new one at the line's end. */
export function DevicesPage({ values, setNow, phone, onPaired, onLeo }: {
  values: Values;
  setNow: (part: Partial<Values>) => void;
  phone: boolean;
  onPaired: () => void;
  /** Phones: waits for something from a phone held against this one. */
  onLeo: () => void;
}) {
  const [view, setView] = useState<PairingView | null>(last.view);
  const [pairing, setPairing] = useState(false);
  const [near, setNear] = useState<NearbyDevice[]>([]);
  const [nfc, setNfc] = useState(phone && last.nfc);
  const [guide, setGuide] = useState(false);
  /** The guide is made once this page stands still, before anyone asks for it. */
  const [made, setMade] = useState(false);
  useEffect(() => {
    let idle = 0;
    const t = window.setTimeout(() => (idle = requestIdleCallback(() => setMade(true), { timeout: 800 })), 500);
    return () => {
      clearTimeout(t);
      if (idle) cancelIdleCallback(idle);
    };
  }, []);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    void api.getPairing().then(setView, () => {});
    if (phone) void api.leoShare("state").then((s) => setNfc(s !== "none"), () => {});
  }, []);
  useEffect(() => {
    last = { view, nfc };
  }, [view, nfc]);
  const show = (p: Promise<PairingView>) => p.then((v) => (setError(null), setView(v)), (e) => setError(brief(e)));

  // Which of them are here now, and what they share. Pairing looks by itself.
  const some = !!view?.devices.length && !pairing;
  useEffect(() => {
    if (!some) return;
    let gone = false;
    // Paired before the phone wanted to be asked.
    if (phone) void api.nearDevices("ask").catch(() => {});
    const look = () => {
      if (document.visibilityState !== "visible") return;
      void api.findDevices(true).then((found) => !gone && setNear(found.filter((d) => d.paired)), () => {});
    };
    look();
    const t = window.setInterval(look, 5000);
    return () => {
      gone = true;
      clearInterval(t);
    };
  }, [some]);

  const Here = phone ? Smartphone : Monitor;
  return (
    <>
      <section className="group devices">
        <ul className="dev-list">
          <li className="dev here">
            <span className="dev-icon">
              <Here size={20} strokeWidth={1.5} aria-hidden />
            </span>
            <span className="dev-text">
              {view ? <Name value={view.name} onChange={(name) => void show(api.renameDevice(name))} /> : <span className="dev-name">This device</span>}
              <small>{phone ? "This phone" : "This computer"}</small>
            </span>
            <button className="dev-help" aria-label="How paired devices work" onClick={() => setGuide(true)}>
              <CircleHelp size={20} strokeWidth={1.5} aria-hidden />
            </button>
          </li>
          {view?.devices.map((d) => {
            const now = near.find((n) => n.id === d.id);
            return (
              <li className={`dev ${now ? "near" : ""}`} key={d.id}>
                <span className="dev-icon">
                  <MonitorSmartphone size={20} strokeWidth={1.5} aria-hidden />
                </span>
                <span className="dev-text">
                  <bdi>{d.name}</bdi>
                  <small>{now?.server ? <>Connected to <bdi>{now.server}</bdi></> : now ? "Nearby" : `Paired ${new Date(d.added * 1000).toLocaleDateString(undefined, { day: "numeric", month: "long" })}`}</small>
                </span>
                <button className="ghost" aria-label={`Forget ${d.name}`} onClick={() => void show(api.forgetDevice(d.id))}>
                  Forget
                </button>
              </li>
            );
          })}
          <li className={`dev add ${pairing ? "open" : ""}`}>
            {pairing ? (
              <PairPanel
                phone={phone}
                onDone={(v) => {
                  if (v) {
                    setView(v);
                    // While connected, the new device can use this one once
                    // the connection starts again with it.
                    onPaired();
                  }
                  setPairing(false);
                }}
              />
            ) : (
              <button className="dev-add" onClick={() => setPairing(true)}>
                <span className="dev-icon">
                  <Plus size={20} strokeWidth={1.5} aria-hidden />
                </span>
                <span className="dev-text">
                  <span>Pair a device</span>
                  <small>It can then use this one's connection on the same Wi-Fi</small>
                </span>
              </button>
            )}
          </li>
        </ul>
        {error && <p className="error">{error}</p>}
      </section>
      <section className="group">
        <Switch
          name="Share with paired devices"
          about="While this one is connected, they can connect through it with one tap"
          value={values.share_paired}
          onChange={(share_paired) => setNow({ share_paired })}
        />
      </section>
      {(made || guide) && <DeviceGuide open={guide} onClose={() => setGuide(false)} />}
      {nfc && (
        <section className="group">
          <button className="dev-leo" onClick={onLeo}>
            <Nfc size={22} strokeWidth={1.5} aria-hidden />
            <span className="dev-text">
              <span>LeoShare</span>
              <small>Get a server from a phone held against this one</small>
            </span>
            <ChevronRight size={18} strokeWidth={1.5} aria-hidden />
          </button>
        </section>
      )}
    </>
  );
}

/** Shows this device's code, and the devices nearby showing theirs. Either
 * side types the other's code; one is enough. */
function PairPanel({ phone, onDone }: { phone: boolean; onDone: (v: PairingView | null) => void }) {
  const [code, setCode] = useState<string | null>(null);
  const [nearby, setNearby] = useState<NearbyDevice[]>([]);
  const [typing, setTyping] = useState<NearbyDevice | null>(null);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** The phone keeps Leonida off the Wi-Fi until the person allows it. */
  const [kept, setKept] = useState(false);

  useEffect(() => {
    if (!phone) return;
    void api.nearDevices("ask").then((s) => setKept(s === "off"), () => {});
    // It may have been allowed in the phone's settings.
    const back = () => document.visibilityState === "visible" && void api.nearDevices("state").then((s) => setKept(s === "off"), () => {});
    document.addEventListener("visibilitychange", back);
    return () => document.removeEventListener("visibilitychange", back);
  }, []);
  useEffect(() => {
    let gone = false;
    void api.openPairing().then((c) => !gone && setCode(c), (e) => setError(brief(e)));
    const t = window.setInterval(async () => {
      const s = await api.pairingStatus().catch(() => null);
      if (gone || !s) return;
      if (s.paired) {
        onDone(await api.getPairing());
        return;
      }
      setCode(s.code);
      const found = await api.findDevices(false).catch(() => []);
      if (!gone) setNearby(found.filter((d) => d.pairing !== null));
    }, 1500);
    return () => {
      gone = true;
      clearInterval(t);
      void api.closePairing();
    };
  }, []);

  const pair = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!typing?.pairing) return;
    setBusy(true);
    setError(null);
    try {
      onDone(await api.pairDevice(typing.address, typing.pairing, typed));
    } catch (err) {
      setError(brief(err));
      setBusy(false);
    }
  };

  return (
    <div className="pair-panel">
      {!typing && (
        <div className="pair-code">
          <span>Type this on the other device</span>
          <span className="pair-digits mono" role="img" aria-label={code ? `Code ${code.split("").join(" ")}` : "Getting a code"}>
            {(code ?? "      ").split("").map((n, i) => (
              <i key={i}>{n}</i>
            ))}
          </span>
          <small>There, open Settings, Devices, Pair a device, and pick this one</small>
        </div>
      )}
      {nearby.length > 0 && !typing && (
        <div className="pair-nearby">
          <small>Or type the code of one of these here</small>
          {nearby.map((d) => (
            <button key={d.id} className="item" onClick={() => (setTyping(d), setTyped(""), setError(null))}>
              <MonitorSmartphone size={18} strokeWidth={1.5} aria-hidden />
              <bdi className="item-name">{d.name}</bdi>
            </button>
          ))}
        </div>
      )}
      {typing && (
        <form className="pair-type" onSubmit={(e) => void pair(e)}>
          <label>
            <small>
              The code <bdi>{typing.name}</bdi> shows
            </small>
            <input
              className="field mono"
              inputMode="numeric"
              autoComplete="one-time-code"
              maxLength={7}
              value={typed}
              onChange={(e) => setTyped(e.target.value.replace(/[^\d ]/g, ""))}
              autoFocus={!phone}
            />
          </label>
          <div className="setting-actions">
            <button type="button" className="ghost" onClick={() => setTyping(null)}>
              Back
            </button>
            <button className="primary" disabled={busy || typed.replace(/\D/g, "").length !== 6}>
              {busy ? "Pairing" : "Pair"}
            </button>
          </div>
        </form>
      )}
      {error && <p className="error">{error}</p>}
      {kept && <p className="error">Allow Nearby devices, or they can't find each other</p>}
      <div className="setting-actions">
        {kept && (
          <button className="primary" onClick={() => void api.nearDevices("settings")}>
            Allow
          </button>
        )}
        <button className="ghost" onClick={() => onDone(null)}>
          <X size={14} strokeWidth={1.5} /> Stop pairing
        </button>
      </div>
    </div>
  );
}
