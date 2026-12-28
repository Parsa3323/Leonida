import { useEffect, useState } from "react";
import { GitBranch, Pencil, Plus, Trash2, Workflow } from "lucide-react";
import { Confirm, type Guard, ICON, inputOf, RowMenu } from "./App";
import { api, type Flow, type Server } from "./api";
import { ServerIcon } from "./ServerIcon";
import FlowEditor, { NewSmart, SmartDialog } from "./Smart";

/** The smart servers: one server for people, with a flow behind it. */
export default function AutomationPage({ open, servers, relaying, hosting, guard, reload, error }: { open: { id: number; n: number } | null; servers: Server[]; relaying: boolean; hosting: boolean; guard: Guard; reload: () => Promise<void>; error: string | null }) {
  const smart = servers.filter((s) => s.smart);
  const [making, setMaking] = useState(false);
  /** The one whose flow is open, and what a new one starts as. */
  const [drawing, setDrawing] = useState<{ id: number; start: Flow | null } | null>(null);
  const drawn = smart.find((s) => s.id === drawing?.id);
  const [editing, setEditing] = useState<Server | null>(null);
  const [removing, setRemoving] = useState<Server | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; server: Server } | null>(null);
  useEffect(() => {
    if (open) setDrawing({ id: open.id, start: null });
  }, [open?.n]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <>
      <header className="panel-head">
        <h1>Automation</h1>
        <button className="ghost" onClick={() => setMaking(true)}>
          <Plus {...ICON} /> Smart server
        </button>
      </header>
      <div className="scroll">
        {error && <p className="error about">{error}</p>}
        <p className="about">People see a smart server as one server, called LeoRay in Leonida. The flow you draw decides which of your servers they get, and what the panel does by itself</p>
        {smart.length === 0 ? (
          <p className="empty">No smart servers yet</p>
        ) : (
          <ul className="list">
            {smart.map((s) => (
              <li key={s.id} className="row-wrap">
                <button
                  className="item"
                  onClick={() => setDrawing({ id: s.id, start: null })}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setMenu({ x: e.clientX, y: e.clientY, server: s });
                  }}
                >
                  <span className="item-icon">{s.icon ? <ServerIcon icon={s.icon} /> : <Workflow {...ICON} />}</span>
                  <span className="item-name"><bdi>{s.name}</bdi></span>
                  <span className="item-end">{s.only && "Only in Leonida, "}{s.users === 1 ? "1 user" : `${s.users} users`}</span>
                </button>
                <button className="icon-btn" aria-label={`Edit ${s.name}`} title="Edit" onClick={() => setEditing(s)}>
                  <Pencil {...ICON} />
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
      {making && (
        <NewSmart
          hosting={hosting}
          onClose={() => setMaking(false)}
          onSave={async (name, icon, start, only) => {
            const { id } = await guard(() => api.addSmart(name, icon, only, !start));
            await reload();
            setMaking(false);
            // A LeoRay is ready as it is.
            if (start) setDrawing({ id, start });
          }}
        />
      )}
      {drawing && drawn && <FlowEditor key={drawing.id} server={drawn} start={drawing.start} servers={servers} hosting={hosting} relaying={relaying} guard={guard} reload={reload} onClose={() => setDrawing(null)} />}
      {editing && (
        <SmartDialog
          server={editing}
          onClose={() => setEditing(null)}
          onRemove={() => (setEditing(null), setRemoving(editing))}
          onSave={async (name, icon, only) => {
            await guard(() => api.updateServer(editing.id, { ...inputOf(editing), name, icon }));
            if (only !== editing.only) await guard(() => api.setSmartOnly(editing.id, only));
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
            { label: "Edit flow", icon: <GitBranch {...ICON} />, run: () => setDrawing({ id: menu.server.id, start: null }) },
            { label: "Edit", icon: <Pencil {...ICON} />, run: () => setEditing(menu.server) },
            { label: "Remove", icon: <Trash2 {...ICON} />, danger: true, run: () => setRemoving(menu.server) },
          ]}
        />
      )}
      {removing && (
        <Confirm
          title={`Remove ${removing.name}?`}
          text={`${removing.users > 0 ? `${removing.users === 1 ? "1 user loses" : `${removing.users} users lose`} it the next time Leonida refreshes` : "No one has it yet"}. Its flow can't be brought back`}
          action="Remove"
          onCancel={() => setRemoving(null)}
          onConfirm={async () => {
            setRemoving(null);
            await guard(() => api.removeServer(removing.id)).catch(() => {});
            await reload();
          }}
        />
      )}
    </>
  );
}
