import { useEffect, useState } from "react";
import { X } from "lucide-react";
import type { Profile } from "./api";
import Flag from "./Flag";
import { cleanName } from "./names";

interface Props {
  servers: Profile[];
  label: (p: Profile) => string;
  busy: boolean;
  error: string | null;
  onCancel: () => void;
  onSubmit: (ids: string[], name: string) => void;
}

const MOST = 5;

/** Picks the servers of a proxy chain, in the order they're gone through. */
export default function ChainDialog({ servers, label, busy, error, onCancel, onSubmit }: Props) {
  const [ids, setIds] = useState<string[]>([]);
  useEffect(() => {
    const down = (e: KeyboardEvent) => e.key === "Escape" && !busy && onCancel();
    document.addEventListener("keydown", down);
    return () => document.removeEventListener("keydown", down);
  }, [onCancel, busy]);

  const nameOf = (p?: Profile) => cleanName(p?.name ?? "").text;
  const chosen = ids.map((id) => servers.find((p) => p.id === id)!);
  const rest = servers.filter((p) => !ids.includes(p.id));
  // Leonida signs in to SSH itself, so only from here.
  const can = (p: Profile) => ids.length < MOST && (p.protocol !== "ssh" || ids.length === 0);
  const remove = (id: string) =>
    setIds((l) => {
      const left = l.filter((x) => x !== id);
      return left.filter((x, i) => i === 0 || servers.find((p) => p.id === x)?.protocol !== "ssh");
    });
  const row = (p: Profile) => (
    <>
      <Flag country={cleanName(p.name).country} icon={p.panel_icon} />
      <bdi className="item-name">{nameOf(p)}</bdi>
      <span className="item-protocol">{label(p)}</span>
    </>
  );

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && !busy && onCancel()}>
      <div className="dialog chain" role="dialog" aria-modal="true" aria-labelledby="chain-title">
        <h2 id="chain-title">Proxy Chain</h2>
        <p className="dialog-text">Pick servers in order. Only the first sees your device, and sites only see the last</p>
        {chosen.length > 0 && (
          <ol className="chain-hops">
            {chosen.map((p, i) => (
              <li key={p.id} className="item">
                <span className="hop">{i + 1}</span>
                {row(p)}
                <button type="button" className="icon-btn" aria-label={`Remove ${nameOf(p)}`} onClick={() => remove(p.id)}>
                  <X size={16} strokeWidth={1.5} />
                </button>
              </li>
            ))}
          </ol>
        )}
        <ul className="chain-rest">
          {rest.map((p) => (
            <li key={p.id}>
              <button type="button" className="item" disabled={!can(p)} onClick={() => setIds((l) => [...l, p.id])}>
                {row(p)}
              </button>
            </li>
          ))}
        </ul>
        {error && <p className="error">{error}</p>}
        <div className="import-actions">
          <button type="button" className="ghost" onClick={onCancel} disabled={busy}>
            Cancel
          </button>
          <button className="primary" disabled={busy || ids.length < 2} onClick={() => onSubmit(ids, chosen.map(nameOf).join(" → "))}>
            Add chain
          </button>
        </div>
      </div>
    </div>
  );
}
