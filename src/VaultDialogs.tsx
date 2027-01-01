import { useEffect, useRef, useState, type FormEvent } from "react";
import type { Profile } from "./api";
import { brief } from "./brief";
import Flag from "./Flag";
import { cleanName } from "./names";

/** As in vault.rs. */
const SHORTEST = 8;

function useEscape(close: () => void, busy: boolean) {
  useEffect(() => {
    const down = (e: KeyboardEvent) => e.key === "Escape" && !busy && close();
    document.addEventListener("keydown", down);
    return () => document.removeEventListener("keydown", down);
  }, [close, busy]);
}

interface ExportProps {
  servers: Profile[];
  /** Chosen from the start. */
  first: string[];
  label: (p: Profile) => string;
  phone: boolean;
  onExport: (ids: string[], password: string, logins: boolean) => Promise<string>;
  onClose: () => void;
}

/** Saves servers to a file that opens with a password. */
export function ExportDialog({ servers, first, label, phone, onExport, onClose }: ExportProps) {
  const [ids, setIds] = useState(() => new Set(first));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [logins, setLogins] = useState(false);
  /** Phones: the servers first and then the password, as both don't fit above a keyboard. */
  const [typing, setTyping] = useState(false);
  const picks = !phone || !typing;
  const types = !phone || typing;
  const back = () => (setTyping(false), setError(null));
  useEscape(phone && typing && saved === null ? back : onClose, busy);
  // The ones it was opened for are at the top.
  const [order] = useState(() => [...servers].sort((a, b) => Number(first.includes(b.id)) - Number(first.includes(a.id))));

  const all = ids.size === order.length;
  const openvpn = order.some((p) => p.kind === "openvpn" && ids.has(p.id));
  const flip = (id: string) =>
    setIds((s) => {
      const next = new Set(s);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  const submit = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!types) return setTyping(true);
    const f = new FormData(e.currentTarget);
    const password = String(f.get("password") ?? "");
    if ([...password].length < SHORTEST) return setError(`Use at least ${SHORTEST} characters for the password`);
    if (password !== f.get("again")) return setError("The passwords aren't the same");
    setError(null);
    setBusy(true);
    try {
      setSaved(await onExport([...ids], password, logins && openvpn));
    } catch (err) {
      setError(brief(err));
    } finally {
      setBusy(false);
    }
  };

  /** The keyboard's own button goes to the second field first. */
  const next = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    e.currentTarget.form?.querySelector<HTMLInputElement>('[name="again"]')?.focus();
  };

  if (saved !== null) {
    return (
      <div className="backdrop swap" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
        <div className="dialog" role="dialog" aria-modal="true" aria-labelledby="export-title">
          <h2 id="export-title">Saved to Downloads</h2>
          <p className="dialog-text saved-as">
            <bdi>{saved.split(/[\\/]/).pop()}</bdi>
          </p>
          <p className="dialog-text">To open it, add it as a file in Leonida and enter its password. Without the password, nobody can open it, you included</p>
          <div className="import-actions">
            <button type="button" className="primary" onClick={onClose} autoFocus>
              Done
            </button>
          </div>
        </div>
      </div>
    );
  }
  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && !busy && onClose()}>
      <form className="dialog chain" role="dialog" aria-modal="true" aria-labelledby="export-title" onSubmit={(e) => void submit(e)} autoComplete="off">
        <h2 id="export-title">{picks ? "Export servers" : "Choose a password"}</h2>
        <p className="dialog-text">
          {picks ? "Saves them to a file that only opens with your password" : `The file with your ${ids.size === 1 ? "server" : `${ids.size} servers`} only opens with it`}
        </p>
        {picks && <><div className="export-count">
          <span>{ids.size === 1 ? "1 server" : `${ids.size} servers`}</span>
          <button type="button" className="ghost" onClick={() => setIds(new Set(all ? [] : order.map((p) => p.id)))}>
            {all ? "Clear" : "Select all"}
          </button>
        </div>
        <ul className="chain-rest">
          {order.map((p) => {
            const { text, country } = cleanName(p.name);
            return (
              <li key={p.id}>
                <label className="check item">
                  <input type="checkbox" checked={ids.has(p.id)} onChange={() => flip(p.id)} />
                  <Flag country={country} icon={p.panel_icon} />
                  <bdi className="item-name">{text}</bdi>
                  <span className="item-protocol">{label(p)}</span>
                </label>
              </li>
            );
          })}
        </ul>
        {openvpn && (
          <label className="check">
            <input type="checkbox" checked={logins} onChange={(e) => setLogins(e.target.checked)} />
            Include saved OpenVPN logins
          </label>
        )}</>}
        {types && <div className={phone ? "export-password" : "field-row"}>
          <label>
            Password
            <input className="field" name="password" type="password" autoComplete="new-password" autoFocus required enterKeyHint={phone ? "next" : undefined} onKeyDown={phone ? next : undefined} />
          </label>
          <label>
            Repeat it
            <input className="field" name="again" type="password" autoComplete="new-password" required enterKeyHint={phone ? "done" : undefined} />
          </label>
        </div>}
        {error && <p className="error">{error}</p>}
        <div className="import-actions">
          <button type="button" className="ghost" onClick={picks ? onClose : back} disabled={busy}>
            {picks ? "Cancel" : "Back"}
          </button>
          <button type="submit" className="primary" disabled={busy || ids.size === 0}>
            {!types ? "Next" : busy ? "Saving" : "Export"}
          </button>
        </div>
      </form>
    </div>
  );
}

interface OpenProps {
  name: string;
  onOpen: (password: string) => Promise<void>;
  onClose: () => void;
}

/** Asks for the password of a `.leonida` file. */
export function OpenDialog({ name, onOpen, onClose }: OpenProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);
  useEscape(onClose, busy);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setBusy(true);
    try {
      await onOpen(field.current?.value ?? "");
    } catch (err) {
      setError(brief(err));
      setBusy(false);
      field.current?.select();
    }
  };
  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && !busy && onClose()}>
      <form className="dialog" role="dialog" aria-modal="true" aria-labelledby="open-title" onSubmit={(e) => void submit(e)} autoComplete="off">
        <h2 id="open-title">
          <bdi>{name}</bdi>
        </h2>
        <label>
          Password
          <input ref={field} className="field" type="password" autoFocus required />
        </label>
        {error && <p className="error">{error}</p>}
        <div className="import-actions">
          <button type="button" className="ghost" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button type="submit" className="primary" disabled={busy}>
            {busy ? "Opening" : "Add servers"}
          </button>
        </div>
      </form>
    </div>
  );
}
