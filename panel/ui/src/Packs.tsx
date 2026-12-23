import { useState } from "react";
import { Check, Package, Pencil, Plus, Trash2 } from "lucide-react";
import { Confirm, Dialog, type Guard, ICON, RowMenu, useSubmit } from "./App";
import { api, forV2Ray, type Pack, type PackInput, type Server, serverKind, type User } from "./api";
import { IconPicker, ServerIcon } from "./ServerIcon";

const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

export function PackIcon({ icon }: { icon: string }) {
  return icon ? <ServerIcon icon={icon} /> : <Package {...ICON} />;
}

/** Packs: servers and smart servers given to people together. */
export default function PacksPage({ open, packs, servers, users, guard, reload, error }: { open: number | null; packs: Pack[]; servers: Server[]; users: User[]; guard: Guard; reload: () => Promise<void>; error: string | null }) {
  const [editing, setEditing] = useState<Pack | "new" | null>(() => packs.find((p) => p.id === open) ?? null);
  const [removing, setRemoving] = useState<Pack | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; pack: Pack } | null>(null);
  return (
    <>
      <header className="panel-head">
        <h1>Packs</h1>
        <button className="ghost" onClick={() => setEditing("new")} disabled={servers.length === 0}>
          <Plus {...ICON} /> Add
        </button>
      </header>
      <div className="scroll">
        {error && <p className="error about">{error}</p>}
        <p className="about">Put servers and smart servers together, and give people the pack. When you change a pack, everyone who has it gets the change</p>
        {packs.length === 0 ? (
          <p className="empty">{servers.length === 0 ? "Add a server first, then put it in a pack" : "No packs yet"}</p>
        ) : (
          <ul className="list">
            {packs.map((p) => (
              <li key={p.id}>
                <button
                  className="item"
                  onClick={() => setEditing(p)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setMenu({ x: e.clientX, y: e.clientY, pack: p });
                  }}
                >
                  <span className="item-icon"><PackIcon icon={p.icon} /></span>
                  <span className="item-name"><bdi>{p.name}</bdi></span>
                  <span className="item-meta">{count(p.servers.length, "server", "servers")}</span>
                  <span className="item-end">{count(p.users.length, "user", "users")}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
      {editing && (
        <PackDialog
          pack={editing === "new" ? null : editing}
          servers={servers}
          users={users}
          onClose={() => setEditing(null)}
          onRemove={(p) => (setEditing(null), setRemoving(p))}
          onSave={async (input, id) => {
            await guard(() => (id === undefined ? api.addPack(input) : api.updatePack(id, input)));
            await reload();
            setEditing(null);
          }}
        />
      )}
      {menu && (
        <RowMenu
          at={menu}
          onClose={() => setMenu(null)}
          items={[
            { label: "Edit", icon: <Pencil {...ICON} />, run: () => setEditing(menu.pack) },
            { label: "Remove", icon: <Trash2 {...ICON} />, danger: true, run: () => setRemoving(menu.pack) },
          ]}
        />
      )}
      {removing && (
        <Confirm
          title={`Remove ${removing.name}?`}
          text={removing.users.length ? `${removing.users.length === 1 ? "1 user loses" : `${removing.users.length} users lose`} the servers they have from it. The servers themselves stay` : "No one has it. The servers in it stay"}
          action="Remove"
          onCancel={() => setRemoving(null)}
          onConfirm={async () => {
            setRemoving(null);
            await guard(() => api.removePack(removing.id)).catch(() => {});
            await reload();
          }}
        />
      )}
    </>
  );
}

interface Row {
  id: number;
  icon?: React.ReactNode;
  name: string;
  meta?: string;
}

/** A list to tick, with a button for all of it. */
function Ticks({ label, rows, value, onChange }: { label: string; rows: Row[]; value: Set<number>; onChange: (v: Set<number>) => void }) {
  const all = rows.every((r) => value.has(r.id));
  return (
    <div className="label">
      <span className="pick-head">
        <span>{label} <small>{value.size} of {rows.length}</small></span>
        <button type="button" className="pick-all" onClick={() => onChange(new Set(all ? [] : rows.map((r) => r.id)))}>{all ? "None" : "All"}</button>
      </span>
      <ul className="list pick-list" aria-label={label}>
        {rows.map((r) => (
          <li key={r.id}>
            <button
              type="button"
              className="item"
              role="checkbox"
              aria-checked={value.has(r.id)}
              onClick={() => {
                const next = new Set(value);
                if (!next.delete(r.id)) next.add(r.id);
                onChange(next);
              }}
            >
              <span className="tick"><Check size={12} strokeWidth={3} /></span>
              <span className="item-name"><bdi>{r.name}</bdi></span>
              {r.meta && <span className="item-meta">{r.meta}</span>}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

function PackDialog({ pack, servers, users, onClose, onSave, onRemove }: { pack: Pack | null; servers: Server[]; users: User[]; onClose: () => void; onSave: (p: PackInput, id?: number) => Promise<void>; onRemove: (p: Pack) => void }) {
  const [name, setName] = useState(pack?.name ?? "");
  const [icon, setIcon] = useState(pack?.icon ?? "");
  const [inside, setInside] = useState(new Set(pack?.servers));
  const [who, setWho] = useState(new Set(pack?.users));
  // A server made for one person can't be shared.
  const rows = (smart: boolean) => servers.filter((s) => s.smart === smart && (!s.single || inside.has(s.id))).map((s) => ({ id: s.id, name: s.name, meta: smart ? undefined : serverKind(s) }));
  const [plain, smart] = [rows(false), rows(true)];
  const part = (list: Row[]) => new Set(list.filter((r) => inside.has(r.id)).map((r) => r.id));
  const setPart = (list: Row[], v: Set<number>) => setInside(new Set([...[...inside].filter((id) => !list.some((r) => r.id === id)), ...v]));
  const files = servers.filter((s) => inside.has(s.id) && !forV2Ray(s));
  const { busy, error, submit } = useSubmit(() => onSave({ name: name.trim(), icon, servers: [...inside], users: [...who] }, pack?.id));
  return (
    <Dialog title={pack ? `Edit ${pack.name}` : "New pack"} onClose={onClose} onSubmit={submit}>
      <label>
        Name
        <input className="field" value={name} onChange={(e) => setName(e.target.value)} placeholder="Basic" maxLength={60} autoFocus={!pack} />
      </label>
      <IconPicker value={icon} onChange={setIcon} />
      {plain.length > 0 && <Ticks label="Servers" rows={plain} value={part(plain)} onChange={(v) => setPart(plain, v)} />}
      {files.length > 0 && (
        <small className="limit-note">
          {files.length === 1 ? `V2Ray apps can't use ${files[0].name}. People get it` : `V2Ray apps can't use ${files.length} of these. People get them`} in Leonida, or by opening their subscription link in a browser
        </small>
      )}
      {smart.length > 0 && <Ticks label="Smart servers" rows={smart} value={part(smart)} onChange={(v) => setPart(smart, v)} />}
      {users.length > 0 && <Ticks label="Who has it" rows={users.map((u) => ({ id: u.id, name: u.username, meta: u.note }))} value={who} onChange={setWho} />}
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        {pack && <button type="button" className="ghost text-danger push" onClick={() => onRemove(pack)}>Remove</button>}
        <button type="button" className="ghost" onClick={onClose}>Cancel</button>
        <button className="primary" disabled={busy || !name.trim() || inside.size === 0}>{pack ? "Save" : "Add pack"}</button>
      </div>
    </Dialog>
  );
}
