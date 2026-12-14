import { useEffect, useState, type FormEvent } from "react";

export interface PanelSignIn {
  address: string;
  username: string;
  /** Signing an account in again. */
  id?: string;
  /** Why it's asked again. */
  reason?: string;
}

interface Props {
  ask: PanelSignIn;
  busy: boolean;
  error: string | null;
  onCancel: () => void;
  onSubmit: (address: string, username: string, password: string) => void;
  /** Takes the place of another dialog, so the dim behind doesn't flicker. */
  swap?: boolean;
}

/** Read `leonida://login?panel=…&user=…`, the link a panel shares. */
export function readLink(link: string): PanelSignIn | null {
  try {
    const u = new URL(link);
    if (u.protocol !== "leonida:") return null;
    if (u.hostname !== "login" && !u.pathname.replace(/^\/+/, "").startsWith("login")) return null;
    const address = u.searchParams.get("panel") ?? "";
    if (!/^https?:\/\//i.test(address)) return null;
    return { address, username: u.searchParams.get("user") ?? "" };
  } catch {
    return null;
  }
}

/** Sign in to a Leonida Panel with the account its owner made. */
export default function PanelDialog({ ask, busy, error, onCancel, onSubmit, swap }: Props) {
  const [address, setAddress] = useState(ask.address);
  const [username, setUsername] = useState(ask.username);
  const [password, setPassword] = useState("");
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && !busy && onCancel();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onCancel, busy]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    onSubmit(address, username, password);
  };
  const plain = /^http:\/\//i.test(address.trim()) && !/^http:\/\/(localhost|127\.)/i.test(address.trim());
  const first = !ask.address ? "address" : !ask.username ? "username" : "password";

  return (
    <div className={`backdrop ${swap ? "swap" : ""}`} onMouseDown={(e) => e.target === e.currentTarget && !busy && onCancel()}>
      <form className="dialog" role="dialog" aria-modal="true" aria-labelledby="panel-title" onSubmit={submit}>
        <h2 id="panel-title">{ask.id ? "Sign in again" : "Sign in to a panel"}</h2>
        <p className="dialog-text">{ask.reason ?? "With the account the panel's owner gave you. Your servers appear here and stay up to date"}</p>
        <label>
          Panel address
          <input
            className="field"
            value={address}
            onChange={(e) => setAddress(e.target.value)}
            placeholder="https://vpn.example.com"
            spellCheck={false}
            autoComplete="url"
            inputMode="url"
            autoCapitalize="off"
            readOnly={!!ask.id}
            autoFocus={first === "address"}
          />
        </label>
        {plain && <p className="dialog-note">Without https://, your password crosses the network unencrypted</p>}
        <label>
          Username
          <input
            className="field"
            value={username}
            onChange={(e) => setUsername(e.target.value)}
            spellCheck={false}
            autoComplete="username"
            autoCapitalize="off"
            readOnly={!!ask.id}
            autoFocus={first === "username"}
          />
        </label>
        <label>
          Password
          <input
            className="field"
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            autoComplete="current-password"
            autoFocus={first === "password"}
          />
        </label>
        {error && <p className="error">{error}</p>}
        <div className="import-actions">
          <button type="button" className="ghost" onClick={onCancel} disabled={busy}>
            Cancel
          </button>
          <button className="primary" disabled={busy || !address.trim() || !username.trim() || !password}>
            {busy ? "Signing in" : "Sign in"}
          </button>
        </div>
      </form>
    </div>
  );
}
