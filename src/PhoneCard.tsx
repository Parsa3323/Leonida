import { useState } from "react";
import { MonitorSmartphone, Smartphone } from "lucide-react";
import type { NearbyDevice, NearbyPhone } from "./api";

/** A phone on this network shares Leonida's connection: offer to use it. */
export function PhoneCard({ phone, busy, onUse }: { phone: NearbyPhone; busy: boolean; onUse: (user: string, pass: string) => void }) {
  const [asking, setAsking] = useState(false);
  const [user, setUser] = useState("");
  const [pass, setPass] = useState("");
  const use = () => (phone.auth && !asking ? setAsking(true) : onUse(user.trim(), pass));
  return (
    <section className="phone-card" aria-label="Leonida on your phone">
      <span className="phone-icon">
        <Smartphone size={18} strokeWidth={1.5} />
      </span>
      <div className="phone-text">
        <bdi>{phone.device} is sharing Leonida</bdi>
        <small>
          Connected to <bdi>{phone.server}</bdi>
        </small>
      </div>
      {asking && (
        <form
          className="phone-login"
          onSubmit={(e) => {
            e.preventDefault();
            use();
          }}
        >
          <input className="field" placeholder="Username" aria-label="Username" value={user} onChange={(e) => setUser(e.target.value)} autoFocus spellCheck={false} />
          <input className="field" placeholder="Password" aria-label="Password" type="password" value={pass} onChange={(e) => setPass(e.target.value)} />
        </form>
      )}
      <button className="primary" disabled={busy || (asking && !user.trim())} onClick={use}>
        Connect through it
      </button>
    </section>
  );
}

/** A paired device on this network shares its connection: offer to go
 * through it. */
export function DeviceCard({ device, busy, onUse }: { device: NearbyDevice; busy: boolean; onUse: () => void }) {
  return (
    <section className="phone-card" aria-label={`Leonida on ${device.name}`}>
      <span className="phone-icon">
        <MonitorSmartphone size={18} strokeWidth={1.5} />
      </span>
      <div className="phone-text">
        <bdi>{device.name}</bdi>
        <small>
          Connected to <bdi>{device.server}</bdi>
        </small>
      </div>
      <button className="primary" disabled={busy} onClick={onUse}>
        Connect through it
      </button>
    </section>
  );
}
