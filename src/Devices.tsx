import { useEffect, useState } from "react";
import { X } from "lucide-react";
import { api, type NearbyDevice, type PairingView, type Settings as Values } from "./api";
import { brief } from "./brief";
import { Switch, Text } from "./fields";

function Group({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="group">
      <div className="group-head">
        <h2>{title}</h2>
      </div>
      {children}
    </section>
  );
}

/** Paired devices share one connection: this device's name, the devices
 * paired with it, and pairing a new one. */
export function DevicesPage({ values, setNow, phone, onPaired }: { values: Values; setNow: (part: Partial<Values>) => void; phone: boolean; onPaired: () => void }) {
  const [view, setView] = useState<PairingView | null>(null);
  const [pairing, setPairing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    void api.getPairing().then(setView, () => {});
  }, []);
  const show = (p: Promise<PairingView>) => p.then(setView, (e) => setError(brief(e)));

  return (
    <>
      <Group title="This device">
        {view && <Text name="Name" about="What your other devices see" value={view.name} onChange={(name) => void show(api.renameDevice(name))} />}
        <Switch
          name="Share with paired devices"
          about="While connected, your paired devices on the same network can connect through this one, without a server of their own"
          value={values.share_paired}
          onChange={(share_paired) => setNow({ share_paired })}
        />
      </Group>
      <Group title="Paired devices">
        {view && view.devices.length === 0 && !pairing && (
          <p className="hint">Pair your phone and computers once. Then, on the same Wi-Fi, each one can connect through another's VPN with one tap, even while its own is on</p>
        )}
        {view?.devices.map((d) => (
          <div className="setting device-row" key={d.id}>
            <span className="setting-text">
              <bdi>{d.name}</bdi>
              <small>Paired {new Date(d.added * 1000).toLocaleDateString()}</small>
            </span>
            <button className="ghost" onClick={() => void show(api.forgetDevice(d.id))}>
              Forget
            </button>
          </div>
        ))}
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
          <div className="setting-actions">
            <button className="primary" onClick={() => setPairing(true)}>
              Pair a device
            </button>
          </div>
        )}
        {error && <p className="error">{error}</p>}
      </Group>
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
      const found = await api.findDevices().catch(() => []);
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
      <div className="pair-code">
        <small>On your other device, open Settings, Devices, Pair a device, pick this one and type</small>
        <span className="pair-digits mono" aria-live="polite">
          {code ? `${code.slice(0, 3)} ${code.slice(3)}` : "··· ···"}
        </span>
      </div>
      {nearby.length > 0 && !typing && (
        <div className="pair-nearby">
          <small>Showing a code now</small>
          {nearby.map((d) => (
            <button key={d.id} className="item" onClick={() => (setTyping(d), setTyped(""), setError(null))}>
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
      <div className="setting-actions">
        <button className="ghost" onClick={() => onDone(null)}>
          <X size={14} strokeWidth={1.5} /> Stop pairing
        </button>
      </div>
    </div>
  );
}
