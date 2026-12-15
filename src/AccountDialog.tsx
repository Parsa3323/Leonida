import { useEffect, useState, type FormEvent } from "react";
import { brief } from "./brief";
import { Check, KeyRound, LogIn, LogOut, RefreshCw, X } from "lucide-react";
import { daysLeft, dataLeft, formatBytes, type Subscription } from "./api";
import { hostOf, timeAgo } from "./names";

interface Props {
  accounts: Subscription[];
  servers: (id: string) => number;
  refreshing: Record<string, boolean>;
  now: number;
  onRefresh: (id: string) => void;
  onSignOut: (sub: Subscription) => void;
  onAnother: () => void;
  onPassword: (id: string, current: string, password: string) => Promise<void>;
  onClose: () => void;
  /** Back from another dialog, so the dim behind doesn't flicker. */
  swap?: boolean;
}

const ICON = { size: 16, strokeWidth: 1.5 } as const;

/** The panel accounts you're signed in to, what they give you, and what you can do. */
export default function AccountDialog({ accounts, servers, refreshing, now, onRefresh, onSignOut, onAnother, onPassword, onClose, swap }: Props) {
  const [changing, setChanging] = useState<string | null>(null);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (changing) setChanging(null);
      else onClose();
    };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onClose, changing]);

  return (
    <div className={`backdrop ${swap ? "swap" : ""}`} onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="dialog account" role="dialog" aria-modal="true" aria-labelledby="account-title">
        <div className="dialog-head">
          <h2 id="account-title">{accounts.length === 1 ? "Panel account" : "Panel accounts"}</h2>
          <button className="icon-btn" aria-label="Close" onClick={onClose}>
            <X {...ICON} />
          </button>
        </div>
        {accounts.map((a) => {
          const days = daysLeft(a, now);
          const left = dataLeft(a);
          const count = servers(a.id);
          return (
            <section className="account-card" key={a.id} aria-label={a.name}>
              <div className="account-who">
                <span className="avatar" aria-hidden="true">
                  {(a.panel ?? "?").slice(0, 1).toUpperCase()}
                </span>
                <span>
                  <bdi>{a.panel}</bdi>
                  <small>
                    <bdi>{a.name}</bdi> · {hostOf(a.url)}
                  </small>
                </span>
              </div>
              <dl className="facts">
                <div>
                  <dt>Servers</dt>
                  <dd>{count}</dd>
                </div>
                <div>
                  <dt>Access ends</dt>
                  <dd className={days !== null && days <= 3 ? "warn" : undefined}>
                    {days === null ? "Never" : days === 0 ? "Today" : days === 1 ? "Tomorrow" : `In ${days} days`}
                  </dd>
                </div>
                {left !== null ? (
                  <div>
                    <dt>Data left</dt>
                    <dd className={a.total && left < a.total * 0.1 ? "warn" : undefined}>
                      {formatBytes(left)} of {formatBytes(a.total!)}
                    </dd>
                  </div>
                ) : (
                  <div>
                    <dt>Data used</dt>
                    <dd>{formatBytes((a.upload ?? 0) + (a.download ?? 0))}</dd>
                  </div>
                )}
                <div>
                  <dt>Updated</dt>
                  <dd>{timeAgo(a.updated_at, now)}</dd>
                </div>
              </dl>
              {a.blocked && <p className="account-note">{a.blocked}</p>}
              {changing === a.id ? (
                <PasswordForm onCancel={() => setChanging(null)} onSave={(c, p) => onPassword(a.id, c, p)} />
              ) : (
                <div className="account-actions">
                  <button className="ghost" onClick={() => setChanging(a.id)}>
                    <KeyRound {...ICON} /> Change password
                  </button>
                  <button className="ghost" onClick={() => onSignOut(a)}>
                    <LogOut {...ICON} /> Sign out
                  </button>
                  <button className="icon-btn push" aria-label="Refresh" data-tip="Refresh" onClick={() => onRefresh(a.id)} disabled={refreshing[a.id]}>
                    <RefreshCw {...ICON} className={refreshing[a.id] ? "spin" : ""} />
                  </button>
                </div>
              )}
            </section>
          );
        })}
        <div className="import-actions" hidden={changing !== null}>
          <button className="ghost" onClick={onAnother}>
            <LogIn {...ICON} /> Sign in to another panel
          </button>
        </div>
      </div>
    </div>
  );
}

function PasswordForm({ onCancel, onSave }: { onCancel: () => void; onSave: (current: string, password: string) => Promise<void> }) {
  const [current, setCurrent] = useState("");
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState(false);
  const mismatch = again.length > 0 && password !== again;
  const ready = current && password.length >= 8 && password === again;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!ready || busy) return;
    setBusy(true);
    setError(null);
    try {
      await onSave(current, password);
      setDone(true);
      setTimeout(onCancel, 1200);
    } catch (err) {
      setError(brief(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form className="account-password" onSubmit={submit}>
      <label>
        Current password
        <input className="field" type="password" value={current} onChange={(e) => setCurrent(e.target.value)} autoComplete="current-password" autoFocus />
      </label>
      <label>
        New password
        <input className="field" type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="new-password" placeholder="At least 8 characters" />
      </label>
      <label>
        New password again
        <input className="field" type="password" value={again} onChange={(e) => setAgain(e.target.value)} autoComplete="new-password" />
      </label>
      {mismatch && <p className="error">The two passwords are different</p>}
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        <button type="button" className="ghost" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
        <button className="primary" disabled={!ready || busy || done}>
          {done ? (
            <>
              <Check {...ICON} /> Changed
            </>
          ) : busy ? (
            "Changing"
          ) : (
            "Change password"
          )}
        </button>
      </div>
    </form>
  );
}
