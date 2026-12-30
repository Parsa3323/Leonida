import { createPortal } from "react-dom";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import SearchBox, { isMac, type Go } from "./Search";
import { Check, ChevronDown, Search as SearchIcon, Minus, ClipboardPaste, Copy, FileUp, Link2, LogOut, Pencil, Plus, Power, RefreshCw, SquareCheck, Trash2, Server as ServerIcon, Settings2, Share2, Users, X, Network, KeyRound, Shield, Layers, Package, Workflow } from "lucide-react";
import QRCode from "qrcode";
import {
  api,
  canCount,
  type Counting,
  type Mode,
  daysLeft,
  formatBytes,
  limitFromGb,
  limitToGb,
  nameFromConfig,
  onBusy,
  PANELS,
  type PanelKind,
  protocolOf,
  randomPassword,
  readServers,
  serverKind,
  signInLink,
  SignedOut,
  type PanelSettings,
  type ApiKey,
  type InboundInput,
  type InboundSpec,
  type OwnInbound,
  type OwnInfo,
  type RemoteInput,
  type Tunnel,
  type TunnelInfo,
  type TunnelInput,
  type TunnelSpec,
  type Server,
  type ServerInput,
  type Status,
  type Pack,
  serversOf,
  type User,
  type UserInput,
  type Role,
} from "./api";
import DatePicker from "./DatePicker";
import { CriticalBar, CriticalSettings } from "./Critical";
import Select from "./Select";
import Setup from "./Setup";
import AutomationPage from "./Automation";
import PacksPage, { PackIcon } from "./Packs";
import UpdateButton, { BuildNumber } from "./Update";
import { IconPicker, ServerIcon as IconOf } from "./ServerIcon";

export function Mark({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="24 20 208 208" fill="currentColor" aria-hidden="true">
      <path d="M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 150 211.3V164h22a12 12 0 0 0 12-12v-6a18 18 0 0 0-18-18H90a18 18 0 0 0-18 18v6a12 12 0 0 0 12 12h22v47.3a8 8 0 0 1-13.66 5.66L52.7 177.3A16 16 0 0 1 48 166z" />
    </svg>
  );
}

export const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));
export const ICON = { size: 16, strokeWidth: 1.5 } as const;

/** The bar along the top: fills while a request is out, finishes when it's back. */
function LoadingBar() {
  const [state, setState] = useState<"idle" | "on" | "done">("idle");
  const timer = useRef<number>(0);
  useEffect(
    () =>
      onBusy((busy) => {
        clearTimeout(timer.current);
        if (busy) {
          // Quick answers don't flash a bar, and a request right after
          // another carries on the same one.
          timer.current = window.setTimeout(() => setState("on"), 120);
        } else {
          timer.current = window.setTimeout(() => {
            setState((s) => (s === "on" ? "done" : "idle"));
            timer.current = window.setTimeout(() => setState("idle"), 600);
          }, 150);
        }
      }),
    [],
  );
  return <div className={`loading ${state === "idle" ? "" : state}`} aria-hidden="true" />;
}

export default function Root() {
  return (
    <>
      <LoadingBar />
      <Gate />
    </>
  );
}

// Signing in

function Gate() {
  const [status, setStatus] = useState<Status | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    api.status().then(setStatus, (e) => setError(errorText(e)));
  }, []);
  useEffect(load, [load]);

  if (error) return <main className="center"><p className="error">{error}</p></main>;
  if (!status) return null;
  if (status.setup) return <Setup mark={<Mark />} onDone={load} />;
  if (!status.signed_in) return <Login name={status.name} onDone={load} />;
  return <Panel onSignedOut={load} />;
}

export function useSubmit(run: () => Promise<void>) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e?: React.FormEvent) => {
    e?.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await run();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  };
  return { busy, error, submit };
}

function Login({ name, onDone }: { name: string; onDone: () => void }) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const { busy, error, submit } = useSubmit(async () => {
    await api.login(username, password);
    onDone();
  });
  return (
    <main className="center">
      <form className="dialog" onSubmit={submit}>
        <span className="card-mark"><Mark /> Leonida Panel</span>
        <h1>Sign in to <bdi>{name}</bdi></h1>
        <label>
          Username
          <input className="field" value={username} onChange={(e) => setUsername(e.target.value)} autoFocus autoComplete="username" spellCheck={false} />
        </label>
        <label>
          Password
          <input className="field" type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" />
        </label>
        {error && <p className="error">{error}</p>}
        <div className="import-actions">
          <button className="primary" disabled={busy || !username || !password}>
            {busy ? "Signing in" : "Sign in"}
          </button>
        </div>
      </form>
    </main>
  );
}

// The panel

type Page = "users" | "servers" | "packs" | "automation" | "xray" | "vpn" | "settings";
export type Guard = <T>(f: () => Promise<T>) => Promise<T>;

function Panel({ onSignedOut }: { onSignedOut: () => void }) {
  const [page, setPage] = useState<Page>("users");
  const [users, setUsers] = useState<User[] | null>(null);
  const [servers, setServers] = useState<Server[] | null>(null);
  const [packs, setPacks] = useState<Pack[]>([]);
  const [settings, setSettings] = useState<PanelSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [signingOut, setSigningOut] = useState(false);
  const [searching, setSearching] = useState(false);
  /** What the search asked a page to open, numbered so the same twice still opens. */
  const [want, setWant] = useState<(Go & { n: number }) | null>(null);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setSearching((v) => !v);
      }
    };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, []);
  const go = (g: Go) => {
    if (g.to === "sign-out") return setSigningOut(true);
    if (g.to === "page") return setPage(g.page), setWant(null);
    setPage(g.to === "user" || g.to === "new-user" ? "users" : g.to === "pack" ? "packs" : g.to === "server" && servers?.find((s) => s.id === g.id)?.smart ? "automation" : "servers");
    setWant((w) => ({ ...g, n: (w?.n ?? 0) + 1 }));
  };

  const guard: Guard = useCallback(
    async <T,>(f: () => Promise<T>) => {
      setError(null);
      try {
        return await f();
      } catch (e) {
        if (e instanceof SignedOut) onSignedOut();
        throw e;
      }
    },
    [onSignedOut],
  );
  const reload = useCallback(async () => {
    try {
      const [u, s, p, st] = await guard(() => Promise.all([api.users(), api.servers(), api.packs(), api.settings()]));
      setPacks(p);
      setUsers(u);
      setServers(s);
      setSettings(st);
    } catch (e) {
      if (!(e instanceof SignedOut)) setError(errorText(e));
    }
  }, [guard]);
  useEffect(() => void reload(), [reload]);

  const address = settings?.address || window.location.origin;
  const mode = settings?.mode ?? "both";
  const hosting = mode !== "middle";
  const plain = useMemo(() => servers?.filter((s) => !s.smart), [servers]);
  const nav: { id: Page; label: string; icon: React.ReactNode; count?: number }[] = [
    { id: "users", label: "Users", icon: <Users {...ICON} />, count: users?.length },
    { id: "packs", label: "Packs", icon: <Package {...ICON} />, count: packs.length },
    { id: "servers", label: "Servers", icon: <ServerIcon {...ICON} />, count: plain?.length },
    { id: "automation", label: "Automation", icon: <Workflow {...ICON} />, count: servers?.filter((s) => s.smart).length },
    ...(hosting
      ? [
          { id: "xray" as const, label: "Xray", icon: <Network {...ICON} /> },
          { id: "vpn" as const, label: "WireGuard & OpenVPN", icon: <Shield {...ICON} /> },
        ]
      : []),
    { id: "settings", label: "Settings", icon: <Settings2 {...ICON} /> },
  ];

  return (
    <div className="shell">
      <aside className="side">
        <div className="brand">
          <Mark />
          <bdi>{settings?.name ?? "Leonida Panel"}</bdi>
          <UpdateButton />
        </div>
        <button className="search-open" onClick={() => setSearching(true)} aria-keyshortcuts={isMac ? "Meta+K" : "Control+K"}>
          <SearchIcon {...ICON} />
          <span>Search</span>
          <kbd className="key">{isMac ? "⌘K" : "Ctrl K"}</kbd>
        </button>
        <nav className="nav" aria-label="Panel">
          {nav.map((n) => (
            <button key={n.id} className={`item ${page === n.id ? "selected" : ""}`} aria-current={page === n.id ? "page" : undefined} onClick={() => (setPage(n.id), setWant(null))}>
              {n.icon}
              <span className="item-name">{n.label}</span>
              {n.count !== undefined && <span className="count">{n.count}</span>}
            </button>
          ))}
        </nav>
        <button className="item signout" onClick={() => setSigningOut(true)}>
          <LogOut {...ICON} />
          <span className="item-name">Sign out</span>
        </button>
        <BuildNumber />
      </aside>
      <main className="panel">
        <CriticalBar />
        {page === "users" && users && servers && <UsersPage key="users" want={want} users={users} servers={servers} packs={packs} address={address} counting={settings?.counting ?? "client"} outside={mode !== "host"} guard={guard} reload={reload} error={error} />}
        {page === "packs" && servers && users && <PacksPage key={`packs ${want?.to === "pack" ? want.n : ""}`} open={want?.to === "pack" ? want.id : null} packs={packs} servers={servers} users={users} guard={guard} reload={reload} error={error} />}
        {page === "servers" && servers && <ServersPage key="servers" want={want} servers={plain!} counting={settings?.counting ?? "client"} relaying={mode !== "host"} hosting={hosting} guard={guard} reload={reload} error={error} />}
        {page === "automation" && servers && <AutomationPage key="automation" open={want?.to === "server" ? want : null} servers={servers} relaying={mode !== "host"} hosting={hosting} guard={guard} reload={reload} error={error} />}
        {page === "xray" && hosting && <XrayPage key="xray" guard={guard} reload={reload} />}
        {page === "vpn" && hosting && <VpnPage key="vpn" guard={guard} reload={reload} />}
        {page === "settings" && settings && <SettingsPage key="settings" settings={settings} guard={guard} onSaved={(v) => (setSettings(v), void reload())} />}
      </main>
      {searching && <SearchBox users={users ?? []} servers={servers ?? []} packs={packs} hosting={hosting} onGo={go} onClose={() => setSearching(false)} />}
      {signingOut && (
        <Confirm
          title="Sign out?"
          text="You'll need your username and password to come back. People using Leonida stay signed in"
          action="Sign out"
          danger={false}
          onCancel={() => setSigningOut(false)}
          onConfirm={() => void api.logout().finally(onSignedOut)}
        />
      )}
    </div>
  );
}

/** Rows picked to do something to all of them at once. Picking starts from
 * a row's menu (right-click → Select) and ends when nothing is picked. */
function useSelection(ids: number[]) {
  const [picked, setPicked] = useState<Set<number>>(new Set());
  // Forget rows that are gone.
  const key = ids.join(",");
  useEffect(() => setPicked((p) => new Set([...p].filter((id) => ids.includes(id)))), [key]); // eslint-disable-line react-hooks/exhaustive-deps
  const toggle = (id: number) =>
    setPicked((p) => {
      const n = new Set(p);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  const all = ids.length > 0 && ids.every((id) => picked.has(id));
  const toggleAll = () => setPicked(all ? new Set() : new Set(ids));
  const clear = () => setPicked(new Set());
  const on = picked.size > 0;
  useEffect(() => {
    if (!on) return;
    const esc = (e: KeyboardEvent) => e.key === "Escape" && !document.querySelector(".backdrop") && clear();
    document.addEventListener("keydown", esc);
    return () => document.removeEventListener("keydown", esc);
  }, [on]);
  return { on, picked, toggle, all, toggleAll, clear, start: (id: number) => setPicked(new Set([id])) };
}

/** The box at the start of a row while picking; the row itself is the control. */
function RowTick() {
  return (
    <span className="row-tick" aria-hidden="true">
      <span className="tick">
        <Check size={12} strokeWidth={3} />
      </span>
    </span>
  );
}

function Tick({ checked, label, onChange, mixed }: { checked: boolean; label: string; onChange: () => void; mixed?: boolean }) {
  return (
    <button type="button" className="tick-btn" role="checkbox" aria-checked={mixed ? "mixed" : checked} aria-label={label} onClick={onChange}>
      <span className="tick">{mixed ? <Minus size={12} strokeWidth={3} /> : <Check size={12} strokeWidth={3} />}</span>
    </button>
  );
}

interface MenuAction {
  label: string;
  icon: React.ReactNode;
  run: () => void;
  danger?: boolean;
}

/** A row's right-click menu, where it was opened. */
export function RowMenu({ at, items, onClose }: { at: { x: number; y: number }; items: MenuAction[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState(at);
  useLayoutEffect(() => {
    const m = ref.current;
    if (!m) return;
    setPos({ x: Math.min(at.x, window.innerWidth - m.offsetWidth - 8), y: Math.min(at.y, window.innerHeight - m.offsetHeight - 8) });
    m.querySelector("button")?.focus();
  }, [at]);
  useEffect(() => {
    const away = (e: Event) => !ref.current?.contains(e.target as Node) && onClose();
    const esc = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", esc);
    window.addEventListener("blur", onClose);
    window.addEventListener("resize", onClose);
    return () => {
      document.removeEventListener("mousedown", away);
      document.removeEventListener("keydown", esc);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("resize", onClose);
    };
  }, [onClose]);
  return (
    <div ref={ref} className="menu context-menu" role="menu" style={{ left: pos.x, top: pos.y }} onContextMenu={(e) => e.preventDefault()}>
      {items.map((i) => (
        <button
          key={i.label}
          role="menuitem"
          className={i.danger ? "text-danger" : undefined}
          onClick={() => {
            onClose();
            i.run();
          }}
        >
          {i.icon}
          <span>{i.label}</span>
        </button>
      ))}
    </div>
  );
}

/** Something to confirm before doing it. */
interface Ask {
  title: string;
  text: string;
  action: string;
  danger?: boolean;
  run: () => Promise<unknown> | void;
}

/** Shown in place of the page's title while rows are ticked. */
function BulkBar({ count, noun, all, onAll, onClear, children }: { count: number; noun: [string, string]; all: boolean; onAll: () => void; onClear: () => void; children: React.ReactNode }) {
  return (
    <div className="bulk">
      <Tick checked={all} mixed={!all} label={all ? "Untick all" : "Tick all"} onChange={onAll} />
      <span className="bulk-count">
        {count} {count === 1 ? noun[0] : noun[1]} selected
      </span>
      {children}
      <button type="button" className="icon-btn" aria-label="Clear the selection" title="Clear" onClick={onClear}>
        <X {...ICON} />
      </button>
    </div>
  );
}

function expiryText(u: User): { text: string; tone: "" | "warn" | "off" } {
  if (!u.enabled) return { text: "Turned off", tone: "off" };
  const d = daysLeft(u.expire);
  if (d === null) return { text: "No end", tone: "" };
  if (d <= 0) return { text: "Ended", tone: "off" };
  return { text: d === 1 ? "1 day left" : `${d} days left`, tone: d <= 3 ? "warn" : "" };
}

function UsersPage({ want, users, servers, packs, address, counting, outside, guard, reload, error }: { outside: boolean; want: (Go & { n: number }) | null; users: User[]; servers: Server[]; packs: Pack[]; address: string; counting: Counting; guard: Guard; reload: () => Promise<void>; error: string | null }) {
  const [editing, setEditing] = useState<User | "new" | null>(null);
  useEffect(() => {
    if (want?.to === "new-user") setEditing("new");
    else if (want?.to === "user") setEditing(users.find((u) => u.id === want.id) ?? null);
  }, [want?.n]); // eslint-disable-line react-hooks/exhaustive-deps
  const [sharing, setSharing] = useState<{ username: string; password?: string; userId?: number } | null>(null);
  const [removing, setRemoving] = useState<User | null>(null);
  const [query, setQuery] = useState("");
  const [ask, setAsk] = useState<Ask | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; user: User } | null>(null);
  const shown = users.filter((u) => `${u.username} ${u.note}`.toLowerCase().includes(query.trim().toLowerCase()));
  const sel = useSelection(shown.map((u) => u.id));
  const picked = users.filter((u) => sel.picked.has(u.id));
  /** The same change to every ticked user, one after another. */
  const each = async (f: (u: User) => Promise<unknown>) => {
    for (const u of picked) await guard(() => f(u)).catch(() => {});
    sel.clear();
    await reload();
  };
  const turn = (u: User, enabled: boolean) => api.updateUser(u.id, { username: u.username, note: u.note, enabled, expire: u.expire, servers: u.servers, packs: u.packs, data_limit: u.data_limit });
  const names = (list: User[]) => (list.length === 1 ? list[0].username : `${list.length} users`);
  const askTurn = (list: User[], enabled: boolean, after: () => Promise<void>) =>
    setAsk({
      title: `Turn ${enabled ? "on" : "off"} ${names(list)}?`,
      text: enabled ? "They can sign in and get their servers again" : "They're signed out of Leonida and can't sign in until you turn them on",
      action: enabled ? "Turn on" : "Turn off",
      danger: !enabled,
      run: after,
    });
  const askRemove = (list: User[], after: () => Promise<void>) =>
    setAsk({ title: `Remove ${names(list)}?`, text: "They're signed out of Leonida and lose their servers. This can't be undone", action: "Remove", run: after });

  return (
    <>
      <header className="panel-head">
        {sel.on ? (
          <BulkBar count={sel.picked.size} noun={["user", "users"]} all={sel.all} onAll={sel.toggleAll} onClear={sel.clear}>
            <button className="ghost" onClick={() => askTurn(picked, true, () => each((u) => turn(u, true)))} disabled={picked.every((u) => u.enabled)}>Turn on</button>
            <button className="ghost" onClick={() => askTurn(picked, false, () => each((u) => turn(u, false)))} disabled={picked.every((u) => !u.enabled)}>Turn off</button>
            <button className="ghost text-danger" onClick={() => askRemove(picked, () => each((u) => api.removeUser(u.id)))}>Remove</button>
          </BulkBar>
        ) : (
          <>
            <h1>Users</h1>
            <button className="ghost" onClick={() => setEditing("new")} disabled={servers.length === 0}>
              <Plus {...ICON} /> Add
            </button>
          </>
        )}
      </header>
      <div className="scroll">
        {error && <p className="error about">{error}</p>}
        {users.length === 0 ? (
          <p className="empty">{servers.length === 0 ? "Add a server first, then make accounts that get it" : "No users yet. Add one, choose its servers, then share its sign-in link"}</p>
        ) : (
          <>
            {users.length > 6 && <input className="field search" placeholder="Search" aria-label="Search users" value={query} onChange={(e) => setQuery(e.target.value)} />}
            <ul className="list">
              {shown.map((u) => {
                const ex = expiryText(u);
                return (
                  <li key={u.id} className="row-wrap">
                    <button
                      className={`item ${u.note ? "two" : ""} ${sel.picked.has(u.id) ? "picked" : ""}`}
                      role={sel.on ? "checkbox" : undefined}
                      aria-checked={sel.on ? sel.picked.has(u.id) : undefined}
                      onClick={() => (sel.on ? sel.toggle(u.id) : setEditing(u))}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        setMenu({ x: e.clientX, y: e.clientY, user: u });
                      }}
                    >
                      {sel.on && <RowTick />}
                      <span className={`dot ${ex.tone}`} aria-hidden="true" />
                      <span className="item-name">
                        <bdi>{u.username}</bdi>
                        {u.role === "admin" && <span className="role">Admin</span>}
                        {u.note && <small>{u.note}</small>}
                      </span>
                      <span className={`item-usage with-ring ${u.data_limit && u.used >= u.data_limit ? "off" : ""}`}>{usageText(u.used, u.data_limit)}<UsageRing used={u.used} limit={u.data_limit} /></span>
                      <span className="item-meta">{((n) => (n === 1 ? "1 server" : `${n} servers`))(serversOf(u, packs).size)}</span>
                      <span className={`item-end ${ex.tone}`}>{ex.text}</span>
                    </button>
                    <button className="icon-btn" aria-label={`Share sign-in for ${u.username}`} title="Share sign-in" disabled={sel.on} onClick={() => setSharing({ username: u.username, userId: u.id })}>
                      <Share2 {...ICON} />
                    </button>
                  </li>
                );
              })}
            </ul>
            {shown.length === 0 && <p className="empty">No one matches</p>}
          </>
        )}
      </div>
      {editing && (
        <UserDialog
          user={editing === "new" ? null : editing}
          servers={servers}
          packs={packs}
          users={users}
          counting={counting}
          outside={outside}
          onSaveServer={async (input, id) => {
            await guard(() => api.updateServer(id, input));
            await reload();
          }}
          onAddServers={async (found) => {
            const ids: number[] = [];
            for (const s of found) ids.push((await guard(() => api.addServer(s.name, s.config, true))).id);
            await reload();
            return ids;
          }}
          onClose={() => setEditing(null)}
          onRemove={(u) => {
            setEditing(null);
            setRemoving(u);
          }}
          onReset={(u) => {
            setEditing(null);
            setAsk({
              title: `Reset ${u.username}'s data?`,
              text: `It counts from nothing again, and their servers come back if the limit stopped them. ${formatBytes(u.used)} used so far`,
              action: "Reset",
              danger: false,
              run: async () => (await guard(() => api.resetUsage("users", u.id)).catch(() => {}), await reload()),
            });
          }}
          onSave={async (input, id) => {
            const made = await guard(() => (id === undefined ? api.addUser(input) : api.updateUser(id, input).then(() => ({ id }))));
            await reload();
            setEditing(null);
            if (input.password) setSharing({ username: input.username, password: input.password, userId: made.id });
          }}
        />
      )}
      {sharing && <ShareDialog address={address} {...sharing} guard={guard} onClose={() => setSharing(null)} />}
      {menu && (
        <RowMenu
          at={menu}
          onClose={() => setMenu(null)}
          items={[
            { label: "Select", icon: <SquareCheck {...ICON} />, run: () => sel.start(menu.user.id) },
            { label: "Edit", icon: <Pencil {...ICON} />, run: () => setEditing(menu.user) },
            { label: "Share sign-in", icon: <Share2 {...ICON} />, run: () => setSharing({ username: menu.user.username, userId: menu.user.id }) },
            menu.user.enabled
              ? { label: "Turn off", icon: <Power {...ICON} />, run: () => askTurn([menu.user], false, async () => (await guard(() => turn(menu.user, false)).catch(() => {}), await reload())) }
              : { label: "Turn on", icon: <Power {...ICON} />, run: () => askTurn([menu.user], true, async () => (await guard(() => turn(menu.user, true)).catch(() => {}), await reload())) },
            { label: "Remove", icon: <Trash2 {...ICON} />, danger: true, run: () => setRemoving(menu.user) },
          ]}
        />
      )}
      {ask && (
        <Confirm
          title={ask.title}
          text={ask.text}
          action={ask.action}
          danger={ask.danger ?? true}
          onCancel={() => setAsk(null)}
          onConfirm={() => {
            setAsk(null);
            void ask.run();
          }}
        />
      )}
      {removing && (
        <Confirm
          title={`Remove ${removing.username}?`}
          text="They're signed out of Leonida and lose their servers"
          action="Remove"
          onCancel={() => setRemoving(null)}
          onConfirm={async () => {
            setRemoving(null);
            await guard(() => api.removeUser(removing.id)).catch(() => {});
            await reload();
          }}
        />
      )}
    </>
  );
}

/** The ways to add a server, in the Servers page's menu and the flow editor's. */
function AddItems({ hosting, relaying, onHost, onChoose, onLink }: { hosting: boolean; relaying: boolean; onHost: (what: "xray" | "wireguard" | "openvpn") => void; onChoose: (what: "text" | "file") => void; onLink: () => void }) {
  return (
    <>
              {hosting && (
                <>
                  <button role="menuitem" onClick={() => onHost("xray")}>
                    <Network {...ICON} />
                    <span>
                      Xray inbound
                      <small>VLESS, VMess, Trojan and more, run here</small>
                    </span>
                  </button>
                  <button role="menuitem" onClick={() => onHost("wireguard")}>
                    <Shield {...ICON} />
                    <span>
                      WireGuard
                      <small>Run here, a key for each person</small>
                    </span>
                  </button>
                  <button role="menuitem" onClick={() => onHost("openvpn")}>
                    <KeyRound {...ICON} />
                    <span>
                      OpenVPN
                      <small>Run here, a login for each person</small>
                    </span>
                  </button>
                </>
              )}
              {relaying && (
                <>
              <button role="menuitem" onClick={() => onChoose("file")}>
                <FileUp {...ICON} />
                <span>
                  File
                  <small>.ovpn, WireGuard .conf or .txt</small>
                </span>
              </button>
              <button role="menuitem" onClick={() => onChoose("text")}>
                <ClipboardPaste {...ICON} />
                <span>
                  Paste
                  <small>Share or subscription links, or config text</small>
                </span>
              </button>
              <button role="menuitem" onClick={() => onLink()}>
                <Link2 {...ICON} />
                <span>
                  Another panel
                  <small>An account there for each person you give it</small>
                </span>
              </button>
                </>
              )}
    </>
  );
}

/** Adds a server from inside a flow, the same ways as on the Servers page. */
export function AddServer({ hosting, relaying, guard, reload, onAdded }: { hosting: boolean; relaying: boolean; guard: Guard; reload: () => Promise<void>; onAdded: (ids: number[]) => void }) {
  const [menu, setMenu] = useState(false);
  const [what, setWhat] = useState<{ is: "text" | "panel" } | { is: "xray"; info: OwnInfo } | { is: "wireguard" | "openvpn"; info: TunnelInfo } | null>(null);
  const [input, setInput] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const file = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!menu) return;
    const away = (e: Event) => !wrap.current?.contains(e.target as Node) && setMenu(false);
    const key = (e: KeyboardEvent) => e.key === "Escape" && (e.stopPropagation(), setMenu(false));
    document.addEventListener("pointerdown", away, true);
    document.addEventListener("keydown", key, true);
    return () => {
      document.removeEventListener("pointerdown", away, true);
      document.removeEventListener("keydown", key, true);
    };
  }, [menu]);
  const done = async (ids: number[]) => {
    setWhat(null);
    await reload();
    onAdded(ids);
  };
  const addAll = async (found: { name: string; config: string }[]) => {
    if (!found.length) return setNote("No share links or OpenVPN profile in that");
    setNote(null);
    const ids: number[] = [];
    const failed: string[] = [];
    for (const s of found) {
      try {
        ids.push((await guard(() => api.addServer(s.name, s.config))).id);
      } catch (e) {
        failed.push(`${s.name}: ${errorText(e)}`);
      }
    }
    if (failed.length) setNote(failed.join(". "));
    await done(ids);
  };
  const host = async (is: "xray" | "wireguard" | "openvpn") => {
    setMenu(false);
    setNote(null);
    try {
      if (is === "xray") setWhat({ is, info: await guard(() => api.own()) });
      else setWhat({ is, info: await guard(() => api.tunnels()) });
    } catch (e) {
      setNote(errorText(e));
    }
  };
  const found = readServers(input);
  return (
    <div className="menu-wrap flow-add" ref={wrap}>
      <button type="button" className={`ghost ${menu ? "active" : ""}`} aria-expanded={menu} onClick={() => setMenu((v) => !v)}>
        <Plus {...ICON} /> Add a new server
      </button>
      {menu && (
        <div className="menu" role="menu">
          <AddItems
            hosting={hosting}
            relaying={relaying}
            onHost={(w) => void host(w)}
            onChoose={(w) => {
              setMenu(false);
              setNote(null);
              if (w === "file") file.current?.click();
              else (setInput(""), setWhat({ is: "text" }));
            }}
            onLink={() => (setMenu(false), setNote(null), setWhat({ is: "panel" }))}
          />
        </div>
      )}
      {note && <p className="error">{note}</p>}
      <input
        ref={file}
        type="file"
        accept=".ovpn,.conf,.txt,.json"
        multiple
        hidden
        onChange={async (e) => {
          const files = Array.from(e.target.files ?? []);
          e.target.value = "";
          await addAll((await Promise.all(files.map(async (f) => readServers(await f.text(), f.name)))).flat());
        }}
      />
      {what && createPortal(
        <>
          {what.is === "text" && (
            <Dialog title="Paste servers" onClose={() => setWhat(null)} onSubmit={(e) => (e.preventDefault(), void addAll(found))}>
              <textarea className="field" rows={6} value={input} onChange={(e) => setInput(e.target.value)} placeholder="Share or subscription links, one per line, or an .ovpn or WireGuard file's text" autoFocus spellCheck={false} />
              <div className="import-actions">
                <button type="button" className="ghost" onClick={() => setWhat(null)}>Cancel</button>
                <button className="primary" disabled={!found.length}>{found.length > 1 ? `Add ${found.length} servers` : "Add server"}</button>
              </div>
            </Dialog>
          )}
          {what.is === "panel" && <RemoteDialog onClose={() => setWhat(null)} onSave={async (name, remote) => done([(await guard(() => api.addRemote(name, remote))).id])} />}
          {what.is === "xray" && <InboundDialog info={what.info} inbound={null} onClose={() => setWhat(null)} onSave={async (i) => done([(await guard(() => api.addInbound(i))).id])} />}
          {(what.is === "wireguard" || what.is === "openvpn") && <TunnelDialog info={what.info} tunnel={null} kind={what.is} onClose={() => setWhat(null)} onSave={async (t) => done([(await guard(() => api.addTunnel(t))).id])} />}
        </>,
        document.body,
      )}
    </div>
  );
}

function ServersPage({ want, servers, counting, relaying, hosting, guard, reload, error }: { want: (Go & { n: number }) | null; servers: Server[]; counting: Counting; relaying: boolean; hosting: boolean; guard: Guard; reload: () => Promise<void>; error: string | null }) {
  const [editing, setEditing] = useState<Server | null>(null);
  const [removing, setRemoving] = useState<Server | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [sheet, setSheet] = useState(false);
  const [linking, setLinking] = useState(false);
  const [input, setInput] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const sel = useSelection(servers.map((s) => s.id));
  const [ask, setAsk] = useState<Ask | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; server: Server } | null>(null);
  const picked = servers.filter((s) => sel.picked.has(s.id));
  const losing = picked.reduce((n, s) => n + s.users, 0);

  useEffect(() => {
    if (!menuOpen) return;
    const away = (e: MouseEvent) => !menuRef.current?.contains(e.target as Node) && setMenuOpen(false);
    const key = (e: KeyboardEvent) => e.key === "Escape" && setMenuOpen(false);
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("mousedown", away);
      document.removeEventListener("keydown", key);
    };
  }, [menuOpen]);

  /** Adds every server found, one at a time, and says what didn't work. */
  const add = async (found: { name: string; config: string }[]) => {
    setNote(null);
    if (found.length === 0) {
      setNote("No share links or OpenVPN profile in that");
      return false;
    }
    setBusy(true);
    const failed: string[] = [];
    for (const s of found) {
      try {
        await guard(() => api.addServer(s.name, s.config));
      } catch (e) {
        if (e instanceof SignedOut) return false;
        failed.push(`${s.name}: ${errorText(e)}`);
      }
    }
    await reload();
    setBusy(false);
    const added = found.length - failed.length;
    if (failed.length) setNote(`${added === 1 ? "1 server added" : `${added} servers added`}. ${failed.join(". ")}`);
    return failed.length === 0;
  };
  const addText = async () => {
    if (await add(readServers(input))) {
      setInput("");
      setSheet(false);
    }
  };
  const onFiles = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(e.target.files ?? []);
    e.target.value = "";
    const found = (await Promise.all(files.map(async (f) => readServers(await f.text(), f.name)))).flat();
    await add(found);
  };
  /** Servers this machine runs, added from here like any other. */
  const [hostingNew, setHostingNew] = useState<{ what: "xray"; info: OwnInfo } | { what: "wireguard" | "openvpn"; info: TunnelInfo } | null>(null);
  const host = async (what: "xray" | "wireguard" | "openvpn") => {
    setMenuOpen(false);
    setNote(null);
    try {
      if (what === "xray") setHostingNew({ what, info: await guard(() => api.own()) });
      else setHostingNew({ what, info: await guard(() => api.tunnels()) });
    } catch (e) {
      setNote(errorText(e));
    }
  };
  const choose = (what: "text" | "file") => {
    setMenuOpen(false);
    setNote(null);
    if (what === "file") fileInput.current?.click();
    else {
      setInput("");
      setSheet(true);
    }
  };
  const pending = readServers(input).length;
  useEffect(() => {
    if (want?.to === "server") setEditing(servers.find((s) => s.id === want.id) ?? null);
    else if (want?.to === "paste-servers") choose("text");
    else if (want?.to === "file-servers") choose("file");
  }, [want?.n]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <>
      <header className="panel-head">
        {sel.on ? (
          <BulkBar count={sel.picked.size} noun={["server", "servers"]} all={sel.all} onAll={sel.toggleAll} onClear={sel.clear}>
            <button
              className="ghost text-danger"
              onClick={() =>
                setAsk({
                  title: picked.length === 1 ? `Remove ${picked[0].name}?` : `Remove ${picked.length} servers?`,
                  text: `${losing > 0 ? "People who have them lose them the next time Leonida refreshes" : "No one has them yet"}. This can't be undone`,
                  action: "Remove",
                  run: async () => {
                    for (const s of picked) await guard(() => api.removeServer(s.id)).catch(() => {});
                    sel.clear();
                    await reload();
                  },
                })
              }
            >
              Remove
            </button>
          </BulkBar>
        ) : (
        <>
        <h1>Servers</h1>
        <div className="menu-wrap" ref={menuRef}>
          <button className={`ghost ${menuOpen ? "active" : ""}`} aria-expanded={menuOpen} onClick={() => setMenuOpen((v) => !v)}>
            Add <ChevronDown {...ICON} className={`chev ${menuOpen ? "up" : ""}`} />
          </button>
          {menuOpen && (
            <div className="menu" role="menu">
              <AddItems hosting={hosting} relaying={relaying} onHost={(what) => void host(what)} onChoose={choose} onLink={() => (setMenuOpen(false), setNote(null), setLinking(true))} />
            </div>
          )}
        </div>
        </>
        )}
        <input ref={fileInput} type="file" accept=".ovpn,.conf,.txt,.json" multiple hidden onChange={onFiles} />
        {hostingNew?.what === "xray" && (
          <InboundDialog
            info={hostingNew.info}
            inbound={null}
            onClose={() => setHostingNew(null)}
            onSave={async (input) => {
              await guard(() => api.addInbound(input));
              setHostingNew(null);
              await reload();
            }}
          />
        )}
        {(hostingNew?.what === "wireguard" || hostingNew?.what === "openvpn") && (
          <TunnelDialog
            info={hostingNew.info}
            tunnel={null}
            kind={hostingNew.what}
            onClose={() => setHostingNew(null)}
            onSave={async (input) => {
              await guard(() => api.addTunnel(input));
              setHostingNew(null);
              await reload();
            }}
          />
        )}
      </header>
      <div className="scroll">
        {sheet && (
          <div className="import">
            <textarea
              className="field"
              value={input}
              onChange={(e) => setInput(e.target.value)}
              placeholder="vmess://, vless://, trojan://, ss://, wireguard:// or subscription links, one per line, or an .ovpn or WireGuard file's text"
              rows={4}
              autoFocus
              spellCheck={false}
            />
            <div className="import-actions">
              {input.trim() && <small className="push">{pending === 0 ? "Nothing to add in that yet" : pending === 1 ? "1 server" : `${pending} servers`}</small>}
              <button className="ghost" onClick={() => setSheet(false)}>Cancel</button>
              <button className="primary" onClick={() => void addText()} disabled={busy || pending === 0}>
                {busy ? "Adding" : pending > 1 ? "Add servers" : "Add server"}
              </button>
            </div>
          </div>
        )}
        {(note || error) && <p className="error about">{note ?? error}</p>}
        {servers.length === 0 && !sheet ? (
          <p className="empty">{relaying ? "No servers yet. Add a file, or paste share links or an OpenVPN profile" : "No servers yet. Add an Xray inbound, a WireGuard or an OpenVPN server from Add"}</p>
        ) : (
          <ul className="list">
            {servers.map((s) => (
              <li key={s.id}>
                <button
                  className={`item ${sel.picked.has(s.id) ? "picked" : ""}`}
                  role={sel.on ? "checkbox" : undefined}
                  aria-checked={sel.on ? sel.picked.has(s.id) : undefined}
                  onClick={() => (sel.on ? sel.toggle(s.id) : setEditing(s))}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setMenu({ x: e.clientX, y: e.clientY, server: s });
                  }}
                >
                  {sel.on && <RowTick />}
                  {servers.some((x) => x.icon) && <span className="item-icon">{s.icon && <IconOf icon={s.icon} />}</span>}
                  <span className="item-name"><bdi>{s.name}</bdi></span>
                  <span className={`item-usage ${s.data_limit && s.used >= s.data_limit ? "off" : ""}`}>{usageText(s.used, s.data_limit)}</span>
                  <span className="item-meta">{serverKind(s)}</span>
                  <span className="item-end">{s.users === 1 ? "1 user" : `${s.users} users`}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
      {editing && (
        <ServerDialog
          server={editing}
          counting={counting}
          relaying={relaying}
          onClose={() => setEditing(null)}
          onRemove={(s) => {
            setEditing(null);
            setRemoving(s);
          }}
          onReset={(s) => {
            setEditing(null);
            setAsk({
              title: `Reset ${s.name}'s data?`,
              text: `It counts from nothing again. ${formatBytes(s.used)} used so far`,
              action: "Reset",
              danger: false,
              run: async () => (await guard(() => api.resetUsage("servers", s.id)).catch(() => {}), await reload()),
            });
          }}
          onSave={async (input, id) => {
            await guard(() => api.updateServer(id, input));
            await reload();
            setEditing(null);
            // The server's answer to counting comes a moment later.
            if (input.api || input.remote) setTimeout(() => void reload(), 2000);
          }}
        />
      )}
      {linking && (
        <RemoteDialog
          onClose={() => setLinking(false)}
          onSave={async (name, remote) => {
            await guard(() => api.addRemote(name, remote));
            await reload();
            setLinking(false);
            // Its accounts are made a moment later.
            setTimeout(() => void reload(), 3000);
          }}
        />
      )}
      {menu && (
        <RowMenu
          at={menu}
          onClose={() => setMenu(null)}
          items={[
            { label: "Select", icon: <SquareCheck {...ICON} />, run: () => sel.start(menu.server.id) },
            { label: "Edit", icon: <Pencil {...ICON} />, run: () => setEditing(menu.server) },
            { label: "Remove", icon: <Trash2 {...ICON} />, danger: true, run: () => setRemoving(menu.server) },
          ]}
        />
      )}
      {ask && (
        <Confirm
          title={ask.title}
          text={ask.text}
          action={ask.action}
          danger={ask.danger ?? true}
          onCancel={() => setAsk(null)}
          onConfirm={() => {
            setAsk(null);
            void ask.run();
          }}
        />
      )}
      {removing && (
        <Confirm
          title={`Remove ${removing.name}?`}
          text={removing.users > 0 ? `${removing.users === 1 ? "1 user loses" : `${removing.users} users lose`} it the next time Leonida refreshes` : "No one has it yet"}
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

/** What each kind of inbound is for, in a line. */
/** How protocols, transports and the rest are written for people. */
const NAMES: Record<string, string> = {
  vless: "VLESS", vmess: "VMess", trojan: "Trojan", shadowsocks: "Shadowsocks", hysteria2: "Hysteria 2",
  raw: "Raw TCP", ws: "WebSocket", grpc: "gRPC", httpupgrade: "HTTPUpgrade", xhttp: "XHTTP", kcp: "mKCP",
  none: "None", tls: "TLS", reality: "Reality",
};
const nameOf = (id: string) => NAMES[id] ?? id;

/** One line saying what an inbound is, like "VLESS · XHTTP · Reality". */
function summary(s: InboundSpec) {
  if (s.protocol === "shadowsocks") return `Shadowsocks · ${s.method}`;
  if (s.protocol === "hysteria2") return s.obfs_password ? "Hysteria 2 · Salamander" : "Hysteria 2";
  return [nameOf(s.protocol), nameOf(s.transport), s.security === "none" ? "" : nameOf(s.security), s.flow ? "Vision" : ""].filter(Boolean).join(" · ");
}

export const BLANK: InboundSpec = {
  protocol: "vless", transport: "raw", security: "reality", flow: "", method: "", server_key: "", header: "none",
  path: "", host: "", service_name: "", multi_mode: false, xhttp_mode: "auto", seed: "", sni: "", alpn: "",
  fingerprint: "chrome", cert: "", key: "", cert_file: "", key_file: "", pin: false, target: "", server_names: "",
  private_key: "", public_key: "", short_ids: "", spider_x: "", obfs_password: "", masquerade: "", sniffing: true,
  proxy_protocol: false, link_address: "", link_port: null, link_sni: "", link_host: "", extra: "",
};

/** Common setups, to start from: each fills in the form, and anything in it can still change. */
export const PRESETS: { name: string; about: string; spec: Partial<InboundSpec> }[] = [
  { name: "VLESS Reality Vision", about: "The best choice for most people. Looks like a visit to a big website, and needs no domain or certificate", spec: { protocol: "vless", transport: "raw", security: "reality", flow: "xtls-rprx-vision" } },
  { name: "VLESS XHTTP Reality", about: "Like Reality Vision, split over HTTP requests, which some networks block less", spec: { protocol: "vless", transport: "xhttp", security: "reality" } },
  { name: "VLESS gRPC Reality", about: "Reality over gRPC, for networks that throttle long connections", spec: { protocol: "vless", transport: "grpc", security: "reality" } },
  { name: "Trojan Reality", about: "Reality for apps that prefer Trojan", spec: { protocol: "trojan", transport: "raw", security: "reality" } },
  { name: "VLESS WebSocket TLS", about: "Behind a CDN like Cloudflare, or with your own domain's certificate", spec: { protocol: "vless", transport: "ws", security: "tls" } },
  { name: "VLESS XHTTP TLS", about: "The newest way through a CDN", spec: { protocol: "vless", transport: "xhttp", security: "tls" } },
  { name: "Trojan WebSocket TLS", about: "Trojan through a CDN or with a certificate", spec: { protocol: "trojan", transport: "ws", security: "tls" } },
  { name: "VMess WebSocket", about: "For older apps, and behind a CDN that adds HTTPS", spec: { protocol: "vmess", transport: "ws", security: "none" } },
  { name: "VLESS HTTPUpgrade", about: "Lighter than WebSocket, behind a CDN that adds HTTPS", spec: { protocol: "vless", transport: "httpupgrade", security: "none" } },
  { name: "VMess TCP HTTP", about: "Looks like plain web requests to a firewall that only glances", spec: { protocol: "vmess", transport: "raw", security: "none", header: "http" } },
  { name: "VLESS mKCP", about: "Over UDP, for lossy networks, disguised as a video call", spec: { protocol: "vless", transport: "kcp", security: "none", header: "wechat-video" } },
  { name: "Shadowsocks 2022", about: "Simple and fast, in nearly every app", spec: { protocol: "shadowsocks", method: "2022-blake3-aes-128-gcm" } },
  { name: "Hysteria 2", about: "Over QUIC, fast on bad networks. Needs UDP open", spec: { protocol: "hysteria2" } },
];

/** A row of choices, one of them picked. */
export function Chips({ label, value, options, onChange, names = nameOf }: { label: string; value: string; options: string[]; onChange: (v: string) => void; names?: (v: string) => string }) {
  return (
    <div className="label">
      {label}
      <div className="kinds" role="radiogroup" aria-label={label}>
        {options.map((o) => (
          <button type="button" key={o} role="radio" aria-checked={value === o} className={value === o ? "on" : ""} onClick={() => onChange(o)}>
            {names(o)}
          </button>
        ))}
      </div>
    </div>
  );
}

export function Switch({ id, label, hint, on, disabled, onChange }: { id: string; label: string; hint: string; on: boolean; disabled?: boolean; onChange: (v: boolean) => void }) {
  return (
    <div className="switch-row">
      <span id={id}>
        {label}
        <small>{hint}</small>
      </span>
      <button type="button" className="switch" role="switch" aria-checked={on} aria-labelledby={id} disabled={disabled} onClick={() => onChange(!on)} />
    </div>
  );
}

/** The panel's own xray: where people reach it, and its inbounds. */
function XrayPage({ guard, reload }: { guard: Guard; reload: () => Promise<void> }) {
  const [info, setInfo] = useState<OwnInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [host, setHost] = useState("");
  const [editing, setEditing] = useState<OwnInbound | "new" | null>(null);
  const [core, setCore] = useState(false);
  const [logs, setLogs] = useState(false);
  const [removing, setRemoving] = useState<{ id: number; name: string } | null>(null);
  const [savedHost, setSavedHost] = useState(false);
  const load = useCallback(async () => {
    try {
      const i = await guard(() => api.own());
      setInfo(i);
      return i;
    } catch (e) {
      setError(errorText(e));
      return null;
    }
  }, [guard]);
  useEffect(() => {
    void load().then((i) => i && setHost(i.host));
    // xray starts a moment after a change, so its state is read again.
    const t = setInterval(() => void load(), 5000);
    return () => clearInterval(t);
  }, [load]);
  const saveHost = useSubmit(async () => {
    const r = await guard(() => api.setOwnHost(host));
    setHost(r.host);
    setSavedHost(true);
    await load();
    await reload();
  });
  const x = info?.xray;

  return (
    <>
      <header className="panel-head">
        <h1>Xray</h1>
        <button className="ghost" onClick={() => setLogs(true)}>Logs</button>
        <button className="ghost" onClick={() => setCore(true)}>Core settings</button>
        <button className="primary" disabled={!info?.host} onClick={() => setEditing("new")}>
          <Plus {...ICON} /> Add inbound
        </button>
      </header>
      <div className="scroll">
        <p className="dialog-text about">
          Run servers on this machine, like Marzban or Hiddify. Each inbound you add is a server on the Servers page: give it to users there, and each of them gets a key of their own, counted here
        </p>
        {error && <p className="error about">{error}</p>}
        <div className="group">
          <div className="group-head"><h2>This machine</h2></div>
          <div className="setting">
            <span className="setting-text">
              xray
              <small>{!x ? "Loading" : x.error ? x.error : x.running ? `Running, version ${x.version}` : x.version ? `Version ${x.version}, waiting for an inbound` : "Starts with the first inbound"}</small>
            </span>
            <span className={`status-dot ${x?.running ? "on" : x?.error ? "off" : ""}`} aria-hidden="true" />
          </div>
          <form onSubmit={saveHost.submit}>
            <label className="setting">
              <span className="setting-text">
                Server address
                <small>This machine's domain or public IP, which people's V2Ray apps connect to. It goes into every inbound's link</small>
              </span>
              <input className="field" value={host} placeholder="vpn.example.com" onChange={(e) => (setHost(e.target.value), setSavedHost(false))} spellCheck={false} />
            </label>
            <div className="setting-actions">
              <button className="primary" disabled={!host.trim() || host === info?.host || saveHost.busy}>Save</button>
              {savedHost && host === info?.host && <span className="saved"><Check size={14} strokeWidth={2} /> Saved</span>}
              {saveHost.error && <span className="error">{saveHost.error}</span>}
            </div>
          </form>
        </div>
        <div className="group">
          <div className="group-head"><h2>Inbounds</h2></div>
          {info && info.inbounds.length === 0 ? (
            <p className="empty">{info.host ? "No inbounds yet. Add one, then give its server to users" : "Save the server address first, then add an inbound"}</p>
          ) : (
            <ul className="list">
              {info?.inbounds.map((i) => (
                <li key={i.id} className="inbound-row">
                  <button className="item" onClick={() => setEditing(i)}>
                    <span className="item-name"><bdi>{i.name ?? summary(i.spec)}</bdi></span>
                    <span className="item-meta wide">{summary(i.spec)}</span>
                    <span className="item-end mono">{i.port}</span>
                  </button>
                  <button className="icon-btn" aria-label={`Remove ${i.name ?? summary(i.spec)}`} title="Remove" onClick={() => setRemoving({ id: i.id, name: i.name ?? summary(i.spec) })}>
                    <Trash2 {...ICON} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
      {editing && info && (
        <InboundDialog
          info={info}
          inbound={editing === "new" ? null : editing}
          onClose={() => setEditing(null)}
          onSave={async (input) => {
            await guard(() => (editing === "new" ? api.addInbound(input) : api.updateInbound(editing.id, input)));
            setEditing(null);
            await load();
            await reload();
          }}
        />
      )}
      {core && <CoreDialog guard={guard} onClose={() => setCore(false)} onSaved={() => void load()} />}
      {logs && <LogsDialog guard={guard} onClose={() => setLogs(false)} />}
      {removing && (
        <Confirm
          title={`Remove ${removing.name}?`}
          text="Its server goes too, and everyone who has it loses it the next time their app refreshes"
          action="Remove"
          onCancel={() => setRemoving(null)}
          onConfirm={async () => {
            const r = removing;
            setRemoving(null);
            await guard(() => api.removeInbound(r.id)).catch((e) => setError(errorText(e)));
            await load();
            await reload();
          }}
        />
      )}
    </>
  );
}

/** Makes or changes an inbound: a preset to start from, then every setting. */
function InboundDialog({ info, inbound, onClose, onSave }: { info: OwnInfo; inbound: OwnInbound | null; onClose: () => void; onSave: (i: InboundInput) => Promise<void> }) {
  const o = info.options;
  const used = new Set(info.inbounds.map((i) => i.port));
  const [port, setPort] = useState(() => {
    if (inbound) return String(inbound.port);
    let p = 20000;
    while (used.has(p)) p++;
    return String(p);
  });
  const [name, setName] = useState(inbound?.name ?? "");
  const [s, setS] = useState<InboundSpec>(() => (inbound ? { ...BLANK, ...inbound.spec } : { ...BLANK, ...PRESETS[0].spec }));
  const [preset, setPreset] = useState<string | null>(inbound ? null : PRESETS[0].name);
  const set = (patch: Partial<InboundSpec>) => (setS((v) => ({ ...v, ...patch })), setPreset(null));
  const n = Number(port);
  const portOk = Number.isInteger(n) && n > 0 && n < 65536;
  const { busy, error, submit } = useSubmit(() => onSave({ name, port: n, spec: s }));
  const ss = s.protocol === "shadowsocks";
  const hy = s.protocol === "hysteria2";
  const security = ss ? "none" : hy ? "tls" : s.security;
  const securities = o.securities.filter((x) => x !== "reality" || (["vless", "trojan"].includes(s.protocol) && ["raw", "xhttp", "grpc"].includes(s.transport)));
  const vision = s.protocol === "vless" && s.transport === "raw" && security !== "none";
  const httpPath = !ss && !hy && ["ws", "httpupgrade", "xhttp"].includes(s.transport);
  const placeholderName = preset ?? summary(s);

  return (
    <Dialog title={inbound ? `Edit ${inbound.name ?? summary(inbound.spec)}` : "Add inbound"} onClose={onClose} onSubmit={submit} size="xl">
      {!inbound && (
        <div className="label">
          Start from
          <div className="kinds" role="radiogroup" aria-label="Start from">
            {PRESETS.map((p) => (
              <button type="button" key={p.name} role="radio" aria-checked={preset === p.name} className={preset === p.name ? "on" : ""} title={p.about}
                onClick={() => (setS({ ...BLANK, ...p.spec }), setPreset(p.name))}>
                {p.name}
              </button>
            ))}
          </div>
          <small>{PRESETS.find((p) => p.name === preset)?.about ?? "Your own mix. Everything below can change"}</small>
        </div>
      )}
      <div className="pair">
        <label>
          Name
          <input className="field" value={name} onChange={(e) => setName(e.target.value)} placeholder={`${placeholderName} ${port}`} />
        </label>
        <label>
          Port
          <input className="field mono" value={port} inputMode="numeric" onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))} />
        </label>
      </div>
      <Chips label="Protocol" value={s.protocol} options={o.protocols} onChange={(v) => set({ protocol: v, flow: "", security: v === "vmess" && s.security === "reality" ? "none" : s.security })} />
      {!ss && !hy && (
        <Chips label="Transport" value={s.transport} options={o.transports} onChange={(v) => set({ transport: v, flow: "", header: v === "kcp" ? "none" : s.header === "http" ? "http" : "none", security: s.security === "reality" && !["raw", "xhttp", "grpc"].includes(v) ? "none" : s.security })} />
      )}
      {!ss && !hy && <Chips label="Security" value={s.security} options={securities} onChange={(v) => set({ security: v, flow: v === "none" ? "" : s.flow })} />}

      {ss && (
        <>
          <Chips label="Method" value={s.method || o.ss_methods[0]} options={o.ss_methods} onChange={(v) => set({ method: v })} names={(v) => v} />
          <small className="limit-note">2022 methods are the strongest. Each person gets a key of their own either way</small>
        </>
      )}
      {vision && (
        <Switch id="ib-vision" label="Vision" hint="xtls-rprx-vision: faster, and harder to tell from real HTTPS. Apps must support it" on={s.flow === "xtls-rprx-vision"} onChange={(v) => set({ flow: v ? "xtls-rprx-vision" : "" })} />
      )}
      {!ss && !hy && s.transport === "raw" && (
        <Chips label="Header" value={s.header || "none"} options={["none", "http"]} onChange={(v) => set({ header: v })} names={(v) => (v === "http" ? "HTTP" : "None")} />
      )}
      {(httpPath || (s.transport === "raw" && s.header === "http" && !ss && !hy)) && (
        <div className="pair">
          <label>
            Path
            <input className="field mono" value={s.path} onChange={(e) => set({ path: e.target.value })} placeholder="Made for you" spellCheck={false} />
          </label>
          <label>
            Host
            <input className="field" value={s.host} onChange={(e) => set({ host: e.target.value })} placeholder="Any" spellCheck={false} />
          </label>
        </div>
      )}
      {!ss && !hy && s.transport === "xhttp" && <Chips label="XHTTP mode" value={s.xhttp_mode || "auto"} options={o.xhttp_modes} onChange={(v) => set({ xhttp_mode: v })} names={(v) => v} />}
      {!ss && !hy && s.transport === "grpc" && (
        <>
          <label>
            Service name
            <input className="field mono" value={s.service_name} onChange={(e) => set({ service_name: e.target.value })} placeholder="Made for you" spellCheck={false} />
          </label>
          <Switch id="ib-multi" label="Multi mode" hint="Several streams in one connection. Faster, but some apps don't support it" on={s.multi_mode} onChange={(v) => set({ multi_mode: v })} />
        </>
      )}
      {!ss && !hy && s.transport === "kcp" && (
        <>
          <Chips label="Looks like" value={s.header || "none"} options={o.kcp_headers} onChange={(v) => set({ header: v })} names={(v) => ({ none: "Nothing", srtp: "Video call (SRTP)", utp: "BitTorrent (uTP)", "wechat-video": "WeChat video", dtls: "DTLS", wireguard: "WireGuard", dns: "DNS" })[v] ?? v} />
          <label>
            Seed
            <input className="field mono" value={s.seed} onChange={(e) => set({ seed: e.target.value })} placeholder="None" spellCheck={false} />
            <small>A password that hides mKCP's packets. Optional</small>
          </label>
        </>
      )}

      {security === "reality" && (
        <>
          <span className="sub-head">Reality<small>Visitors who aren't your users see the site it looks like. Keys and short IDs are made for you</small></span>
          <div className="pair">
            <label>
              Looks like
              <input className="field" value={s.sni} onChange={(e) => set({ sni: e.target.value })} placeholder="www.microsoft.com" spellCheck={false} />
            </label>
            <label>
              Target
              <input className="field" value={s.target} onChange={(e) => set({ target: e.target.value })} placeholder={`${s.sni || "www.microsoft.com"}:443`} spellCheck={false} />
            </label>
          </div>
          <div className="pair">
            <label>
              Server names
              <input className="field" value={s.server_names} onChange={(e) => set({ server_names: e.target.value })} placeholder={s.sni || "www.microsoft.com"} spellCheck={false} />
            </label>
            <label>
              Short IDs
              <input className="field mono" value={s.short_ids} onChange={(e) => set({ short_ids: e.target.value })} placeholder="Made for you" spellCheck={false} />
            </label>
          </div>
          <label>
            Private key
            <input className="field mono" value={s.private_key} onChange={(e) => set({ private_key: e.target.value })} placeholder={inbound?.has_private_key ? "Kept. Paste another to change it" : "Made for you"} spellCheck={false} autoComplete="off" />
            {s.public_key && !s.private_key && <small>Public key: <span className="mono">{s.public_key}</span></small>}
          </label>
          <label>
            Spider path
            <input className="field mono" value={s.spider_x} onChange={(e) => set({ spider_x: e.target.value })} placeholder="None" spellCheck={false} />
          </label>
        </>
      )}
      {security === "tls" && (
        <>
          <span className="sub-head">TLS<small>Paste your domain's certificate, or give its files on this machine. Leave both empty for one the panel makes, which apps trust by its fingerprint</small></span>
          <div className="pair">
            <label>
              Server name
              <input className="field" value={s.sni} onChange={(e) => set({ sni: e.target.value })} placeholder="vpn.example.com" spellCheck={false} />
            </label>
            <label>
              ALPN
              <input className="field mono" value={s.alpn} onChange={(e) => set({ alpn: e.target.value })} placeholder={hy ? "h3" : "Any"} spellCheck={false} />
            </label>
          </div>
          <div className="pair">
            <label>
              Certificate
              <textarea className="field mono" rows={3} value={s.cert} onChange={(e) => set({ cert: e.target.value, pin: false })} placeholder="-----BEGIN CERTIFICATE-----" spellCheck={false} />
            </label>
            <label>
              Key
              <textarea className="field mono" rows={3} value={s.key} onChange={(e) => set({ key: e.target.value })} placeholder={inbound?.has_key ? "Kept. Paste another to change it" : "-----BEGIN PRIVATE KEY-----"} spellCheck={false} />
            </label>
          </div>
          <div className="pair">
            <label>
              Certificate file
              <input className="field mono" value={s.cert_file} onChange={(e) => set({ cert_file: e.target.value })} placeholder="/data/certs/fullchain.pem" spellCheck={false} />
            </label>
            <label>
              Key file
              <input className="field mono" value={s.key_file} onChange={(e) => set({ key_file: e.target.value })} placeholder="/data/certs/privkey.pem" spellCheck={false} />
            </label>
          </div>
          <Switch id="ib-pin" label="Trust by fingerprint" hint="For a self-signed certificate: links carry its SHA-256, so apps accept it without a certificate authority" on={s.pin} onChange={(v) => set({ pin: v })} />
        </>
      )}
      {(security === "tls" || security === "reality") && (
        <Chips label="Sounds like" value={s.fingerprint || "chrome"} options={o.fingerprints} onChange={(v) => set({ fingerprint: v })} names={(v) => ({ ios: "iOS", qq: "QQ", "360": "360" })[v] ?? v[0].toUpperCase() + v.slice(1)} />
      )}
      {hy && (
        <>
          <span className="sub-head">Hysteria 2<small>Runs over UDP, so the port must be open for UDP</small></span>
          <div className="pair">
            <label>
              Obfuscation password
              <input className="field mono" value={s.obfs_password} onChange={(e) => set({ obfs_password: e.target.value })} placeholder="None" spellCheck={false} />
              <small>Salamander: hides that it's QUIC. Every app must know it</small>
            </label>
            <label>
              Masquerade
              <input className="field" value={s.masquerade} onChange={(e) => set({ masquerade: e.target.value })} placeholder="https://www.bing.com" spellCheck={false} />
              <small>A site shown to anyone who isn't your user</small>
            </label>
          </div>
        </>
      )}

      <details className="more">
        <summary>Host settings</summary>
        <p className="dialog-text">What goes in people's links instead of this machine's, like Marzban's hosts: a CDN's address, another port, or another SNI or Host</p>
        <div className="pair">
          <label>
            Address
            <input className="field" value={s.link_address} onChange={(e) => set({ link_address: e.target.value })} placeholder="The server address" spellCheck={false} />
          </label>
          <label>
            Port
            <input className="field mono" value={s.link_port ?? ""} inputMode="numeric" onChange={(e) => set({ link_port: e.target.value ? Number(e.target.value.replace(/\D/g, "")) || null : null })} placeholder={port} />
          </label>
        </div>
        <div className="pair">
          <label>
            SNI
            <input className="field" value={s.link_sni} onChange={(e) => set({ link_sni: e.target.value })} placeholder="The inbound's own" spellCheck={false} />
          </label>
          <label>
            Host
            <input className="field" value={s.link_host} onChange={(e) => set({ link_host: e.target.value })} placeholder="The inbound's own" spellCheck={false} />
          </label>
        </div>
      </details>
      <details className="more">
        <summary>Advanced</summary>
        <Switch id="ib-sniff" label="Sniffing" hint="Reads the site each connection is for, so routing rules by domain work" on={s.sniffing} onChange={(v) => set({ sniffing: v })} />
        {!ss && !hy && ["raw", "ws", "httpupgrade"].includes(s.transport) && (
          <Switch id="ib-proxy" label="Proxy protocol" hint="Behind HAProxy or nginx that sends it, to see people's real addresses" on={s.proxy_protocol} onChange={(v) => set({ proxy_protocol: v })} />
        )}
        <label>
          Extra JSON
          <textarea className="field mono" rows={5} value={s.extra} onChange={(e) => set({ extra: e.target.value })} placeholder={'{ "streamSettings": { "sockopt": { "tcpFastOpen": true } } }'} spellCheck={false} />
          <small>Merged over the inbound the panel writes, for any xray setting not above. Its tag and port stay the panel's</small>
        </label>
      </details>
      {inbound && (
        <label>
          Link
          <code className="link">{inbound.link}</code>
          <small>Each person's link has their own key in place of the zeros</small>
        </label>
      )}
      <small className="limit-note">The port must be open on this machine's firewall{s.transport === "kcp" || hy ? ", for UDP" : ""}. With Docker, use one the panel's container publishes: 20000 to 20099 in the docs' setup</small>
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        <button type="button" className="ghost" onClick={onClose}>Cancel</button>
        <button className="primary" disabled={busy || !portOk}>{busy ? "Checking" : inbound ? "Save" : "Add"}</button>
      </div>
    </Dialog>
  );
}

/** The panel's own WireGuard and OpenVPN servers, next to its xray. */
function VpnPage({ guard, reload }: { guard: Guard; reload: () => Promise<void> }) {
  const [info, setInfo] = useState<TunnelInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [host, setHost] = useState("");
  const [savedHost, setSavedHost] = useState(false);
  const [editing, setEditing] = useState<Tunnel | "new" | null>(null);
  const [logs, setLogs] = useState<Tunnel | null>(null);
  const [removing, setRemoving] = useState<Tunnel | null>(null);
  const load = useCallback(async () => {
    try {
      const i = await guard(() => api.tunnels());
      setInfo(i);
      return i;
    } catch (e) {
      setError(errorText(e));
      return null;
    }
  }, [guard]);
  useEffect(() => {
    void load().then((i) => i && setHost(i.host));
    const t = setInterval(() => void load(), 5000);
    return () => clearInterval(t);
  }, [load]);
  const saveHost = useSubmit(async () => {
    const r = await guard(() => api.setOwnHost(host));
    setHost(r.host);
    setSavedHost(true);
    await load();
    await reload();
  });
  const r = info?.rights;
  const ready = !!r && r.net_admin && r.tun;
  const nameOfTunnel = (t: Tunnel) => t.name ?? `${t.kind === "wireguard" ? "WireGuard" : "OpenVPN"} ${t.port}`;

  return (
    <>
      <header className="panel-head">
        <h1>WireGuard &amp; OpenVPN</h1>
        <button className="primary" disabled={!info?.host} onClick={() => setEditing("new")}>
          <Plus {...ICON} /> Add server
        </button>
      </header>
      <div className="scroll">
        <p className="dialog-text about">
          Run WireGuard and OpenVPN servers on this machine. Each one is a server on the Servers page: give it to users there, and each of them gets a key or login of their own, counted and cut off with their account
        </p>
        {error && <p className="error about">{error}</p>}
        <div className="group">
          <div className="group-head"><h2>This machine</h2></div>
          <Right label="Manage the network" ok={r?.net_admin} hint="Lets the panel make the servers' interfaces and route their traffic" />
          <Right label="Tunnel device" ok={r?.tun} hint="/dev/net/tun, which OpenVPN and wireguard-go need" />
          <Right label="Passing traffic on" ok={r?.forward} hint="IP forwarding, so people reach the internet through this machine" />
          {r && (!r.net_admin || !r.tun || !r.forward) && (
            <div className="setting">
              <span className="setting-text">
                {r.linux ? "Add these lines under the panel in docker-compose.yml, then run docker compose up -d" : "These servers run only on Linux"}
                <small>They let the panel's container change this machine's network. Only add them if you want these servers. Xray and everything else work without them</small>
              </span>
              {r.linux && <pre className="code mono">{"    cap_add:\n      - NET_ADMIN\n    devices:\n      - /dev/net/tun\n    sysctls:\n      - net.ipv4.ip_forward=1"}</pre>}
            </div>
          )}
          <form onSubmit={saveHost.submit}>
            <label className="setting">
              <span className="setting-text">
                Server address
                <small>This machine's domain or public IP, which people connect to. It's the same one the Xray page uses</small>
              </span>
              <input className="field" value={host} placeholder="vpn.example.com" onChange={(e) => (setHost(e.target.value), setSavedHost(false))} spellCheck={false} />
            </label>
            <div className="setting-actions">
              <button className="primary" disabled={!host.trim() || host === info?.host || saveHost.busy}>Save</button>
              {savedHost && host === info?.host && <span className="saved"><Check size={14} strokeWidth={2} /> Saved</span>}
              {saveHost.error && <span className="error">{saveHost.error}</span>}
            </div>
          </form>
        </div>
        <div className="group">
          <div className="group-head"><h2>Servers</h2></div>
          {info && info.tunnels.length === 0 ? (
            <p className="empty">{info.host ? "No servers yet. Add one, then give it to users on the Servers page" : "Save the server address first, then add a server"}</p>
          ) : (
            <ul className="list">
              {info?.tunnels.map((t) => (
                <li key={t.id} className="inbound-row">
                  <button className="item" onClick={() => setEditing(t)}>
                    <span className={`status-dot ${t.running ? "on" : t.error ? "off" : ""}`} aria-hidden="true" />
                    <span className="item-name"><bdi>{nameOfTunnel(t)}</bdi></span>
                    <span className="item-meta wide">{t.error ?? tunnelSummary(t)}</span>
                    <span className="item-end mono">{t.port}</span>
                  </button>
                  {t.kind === "openvpn" ? (
                    <button className="icon-btn" aria-label={`Logs of ${nameOfTunnel(t)}`} title="Logs" onClick={() => setLogs(t)}>
                      <FileUp {...ICON} />
                    </button>
                  ) : (
                    <span className="icon-btn" aria-hidden="true" style={{ visibility: "hidden" }} />
                  )}
                  <button className="icon-btn" aria-label={`Remove ${nameOfTunnel(t)}`} title="Remove" onClick={() => setRemoving(t)}>
                    <Trash2 {...ICON} />
                  </button>
                </li>
              ))}
            </ul>
          )}
          {info && info.tunnels.length > 0 && !ready && <small className="limit-note">They start once the lines above are added</small>}
        </div>
      </div>
      {editing && info && (
        <TunnelDialog
          info={info}
          tunnel={editing === "new" ? null : editing}
          onClose={() => setEditing(null)}
          onSave={async (input) => {
            await guard(() => (editing === "new" ? api.addTunnel(input) : api.updateTunnel(editing.id, input)));
            setEditing(null);
            await load();
            await reload();
          }}
        />
      )}
      {logs && <TunnelLogsDialog guard={guard} tunnel={logs} name={nameOfTunnel(logs)} onClose={() => setLogs(null)} />}
      {removing && (
        <Confirm
          title={`Remove ${nameOfTunnel(removing)}?`}
          text="Its server goes too, and everyone who has it loses it the next time their app refreshes"
          action="Remove"
          onCancel={() => setRemoving(null)}
          onConfirm={async () => {
            const t = removing;
            setRemoving(null);
            await guard(() => api.removeTunnel(t.id)).catch((e) => setError(errorText(e)));
            await load();
            await reload();
          }}
        />
      )}
    </>
  );
}

function Right({ label, ok, hint }: { label: string; ok: boolean | undefined; hint: string }) {
  return (
    <div className="setting">
      <span className="setting-text">
        {label}
        <small>{ok === undefined ? "Checking" : ok ? "Allowed" : hint}</small>
      </span>
      <span className={`status-dot ${ok ? "on" : ok === false ? "off" : ""}`} aria-hidden="true" />
    </div>
  );
}

function tunnelSummary(t: Tunnel) {
  const s = t.spec;
  const people = `${t.people === 1 ? "1 person" : `${t.people} people`}`;
  if (t.kind === "wireguard") return `WireGuard · ${s.address} · ${people}`;
  return `OpenVPN ${s.proto.toUpperCase()} · ${s.address} · ${people}`;
}

/** A number field's text as a number, or null when empty. */
const numberOf = (v: string) => (v.trim() ? Number(v.replace(/\D/g, "")) || null : null);

/** Makes or changes a WireGuard or OpenVPN server, with every setting. */
function TunnelDialog({ info, tunnel, kind: startKind, onClose, onSave }: { info: TunnelInfo; tunnel: Tunnel | null; kind?: string; onClose: () => void; onSave: (t: TunnelInput) => Promise<void> }) {
  const o = info.options;
  const [kind, setKind] = useState<string>(tunnel?.kind ?? startKind ?? "wireguard");
  const used = new Set(info.tunnels.map((t) => t.port));
  const [port, setPort] = useState(() => {
    if (tunnel) return String(tunnel.port);
    let p = 20050;
    while (used.has(p)) p++;
    return String(p);
  });
  const [name, setName] = useState(tunnel?.name ?? "");
  const [s, setS] = useState<TunnelSpec>(() => ({ ...o.defaults, ...(tunnel?.spec ?? {}) }));
  const set = (patch: Partial<TunnelSpec>) => setS((v) => ({ ...v, ...patch }));
  const n = Number(port);
  const portOk = Number.isInteger(n) && n > 0 && n < 65536;
  const { busy, error, submit } = useSubmit(() => onSave({ kind, name, port: n, spec: s }));
  const wg = kind === "wireguard";
  const ciphers = s.ciphers.split(":").filter(Boolean);
  const toggleCipher = (c: string) => set({ ciphers: (ciphers.includes(c) ? ciphers.filter((x) => x !== c) : [...ciphers, c]).join(":") });
  const fallbackName = `${wg ? "WireGuard" : "OpenVPN"} ${port}`;

  return (
    <Dialog title={tunnel ? `Edit ${tunnel.name ?? fallbackName}` : "Add server"} onClose={onClose} onSubmit={submit} size="xl">
      {!tunnel && (
        <Chips label="Kind" value={kind} options={o.kinds} onChange={setKind} names={(v) => (v === "wireguard" ? "WireGuard" : "OpenVPN")} />
      )}
      <small className="limit-note">
        {wg
          ? "Fast and simple, in the kernel. Each person gets a key of their own. Easy for firewalls to spot, so best where WireGuard isn't blocked"
          : "Works nearly everywhere, over UDP or TCP. People sign in with their panel username and a password the panel makes, which Leonida fills in"}
      </small>
      <div className="pair">
        <label>
          Name
          <input className="field" value={name} onChange={(e) => setName(e.target.value)} placeholder={fallbackName} />
        </label>
        <label>
          Port
          <input className="field mono" value={port} inputMode="numeric" onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))} />
        </label>
      </div>
      {!wg && <Chips label="Protocol" value={s.proto || "udp"} options={["udp", "tcp"]} onChange={(v) => set({ proto: v })} names={(v) => v.toUpperCase()} />}

      <span className="sub-head">Network<small>The addresses people get, and where their traffic goes</small></span>
      <div className="pair">
        <label>
          Addresses
          <input className="field mono" value={s.address} onChange={(e) => set({ address: e.target.value })} placeholder="Picked for you, like 10.66.1.0/24" spellCheck={false} />
          <small>The server takes the first address. A /24 fits 253 people</small>
        </label>
        <label>
          Name servers
          <input className="field mono" value={s.dns} onChange={(e) => set({ dns: e.target.value })} placeholder="None" spellCheck={false} />
        </label>
      </div>
      <Switch id="tn-full" label="All traffic" hint="Everything people do goes through this server. Turn off to send only the networks below. Leonida follows its own routing setting instead" on={s.full_tunnel} onChange={(v) => set({ full_tunnel: v })} />
      {!s.full_tunnel && (
        <label>
          Routes
          <input className="field mono" value={s.routes} onChange={(e) => set({ routes: e.target.value })} placeholder="192.168.1.0/24, 10.0.0.0/8" spellCheck={false} />
          <small>Networks that go through it, besides its own</small>
        </label>
      )}
      <Switch id="tn-c2c" label="People reach each other" hint="Devices on this server can connect to one another, like a LAN" on={s.client_to_client} onChange={(v) => set({ client_to_client: v })} />

      {wg ? (
        <>
          <span className="sub-head">WireGuard</span>
          <Switch id="tn-psk" label="Preshared keys" hint="A second secret for each person, on top of their key pair, for protection against future quantum computers" on={s.preshared} onChange={(v) => set({ preshared: v })} />
          {tunnel?.public_key && (
            <label>
              Public key
              <code className="link">{tunnel.public_key}</code>
            </label>
          )}
        </>
      ) : (
        <>
          <span className="sub-head">Encryption<small>Leonida and OpenVPN 2.5 or newer pick the first one both sides know</small></span>
          <div className="label">
            Data ciphers
            <div className="kinds" role="group" aria-label="Data ciphers">
              {o.ciphers.map((c) => (
                <button type="button" key={c} aria-pressed={ciphers.includes(c)} className={ciphers.includes(c) ? "on" : ""} onClick={() => toggleCipher(c)}>
                  {ciphers.includes(c) ? `${ciphers.indexOf(c) + 1}. ${c}` : c}
                </button>
              ))}
            </div>
            <small>In the order you turn them on. AES-GCM is fastest on most machines, ChaCha20 on phones without AES</small>
          </div>
          <Chips label="Message check" value={s.auth} options={o.auths} onChange={(v) => set({ auth: v })} names={(v) => v} />
          <Chips label="Handshake protection" value={s.tls} options={o.tls} onChange={(v) => set({ tls: v })} names={(v) => ({ "tls-crypt": "tls-crypt", "tls-auth": "tls-auth", none: "None" })[v] ?? v} />
          <small className="limit-note">tls-crypt hides and signs the handshake, so scanners can't tell it's OpenVPN. tls-auth only signs it</small>
          <Chips label="Lowest TLS" value={s.tls_min} options={["1.2", "1.3"]} onChange={(v) => set({ tls_min: v })} names={(v) => `TLS ${v}`} />
          <span className="sub-head">People</span>
          <Switch id="tn-many" label="Several devices each" hint="One person may connect from more than one device at once" on={s.many_devices} onChange={(v) => set({ many_devices: v })} />
          <label>
            Most people at once
            <input className="field mono" value={s.max_clients ?? ""} inputMode="numeric" onChange={(e) => set({ max_clients: numberOf(e.target.value) })} placeholder="No limit" />
          </label>
        </>
      )}

      <details className="more">
        <summary>Connection</summary>
        <div className="pair">
          <label>
            MTU
            <input className="field mono" value={s.mtu ?? ""} inputMode="numeric" onChange={(e) => set({ mtu: numberOf(e.target.value) })} placeholder={wg ? "1420" : "1500"} />
            <small>Lower it if some sites hang, like 1280</small>
          </label>
          <label>
            Keepalive
            <input className="field mono" value={s.keepalive ?? ""} inputMode="numeric" onChange={(e) => set({ keepalive: numberOf(e.target.value) })} placeholder="Off" />
            <small>Seconds between pings, so connections through NAT stay open</small>
          </label>
        </div>
        {!wg && (
          <label>
            mssfix
            <input className="field mono" value={s.mssfix ?? ""} inputMode="numeric" onChange={(e) => set({ mssfix: numberOf(e.target.value) })} placeholder="OpenVPN's own" />
            <small>Keeps TCP packets small enough to fit through the tunnel</small>
          </label>
        )}
      </details>
      <details className="more">
        <summary>Host settings</summary>
        <p className="dialog-text">What goes in people's configs instead of this machine's address and port, like a port forward's</p>
        <div className="pair">
          <label>
            Address
            <input className="field" value={s.link_address} onChange={(e) => set({ link_address: e.target.value })} placeholder="The server address" spellCheck={false} />
          </label>
          <label>
            Port
            <input className="field mono" value={s.link_port ?? ""} inputMode="numeric" onChange={(e) => set({ link_port: numberOf(e.target.value) })} placeholder={port} />
          </label>
        </div>
      </details>
      {!wg && (
        <details className="more">
          <summary>Advanced</summary>
          <label>
            More server lines
            <textarea className="field mono" rows={5} value={s.server_extra} onChange={(e) => set({ server_extra: e.target.value })} placeholder={'push "block-outside-dns"\nsndbuf 393216'} spellCheck={false} />
            <small>Any OpenVPN option, one a line, added to the server's config. Options that run programs or that the panel sets aren't allowed</small>
          </label>
          <label>
            More profile lines
            <textarea className="field mono" rows={4} value={s.client_extra} onChange={(e) => set({ client_extra: e.target.value })} placeholder={"fast-io"} spellCheck={false} />
            <small>Added to the profile everyone gets</small>
          </label>
        </details>
      )}
      <small className="limit-note">The port must be open on this machine's firewall for {wg || s.proto !== "tcp" ? "UDP" : "TCP"}. With Docker, use one the panel's container publishes: 20000 to 20099 in the docs' setup</small>
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        <button type="button" className="ghost" onClick={onClose}>Cancel</button>
        <button className="primary" disabled={busy || !portOk || (!wg && ciphers.length === 0)}>{busy ? "Making keys" : tunnel ? "Save" : "Add"}</button>
      </div>
    </Dialog>
  );
}

/** What one OpenVPN server wrote, newest at the bottom. */
function TunnelLogsDialog({ guard, tunnel, name, onClose }: { guard: Guard; tunnel: Tunnel; name: string; onClose: () => void }) {
  const [lines, setLines] = useState<string[] | null>(null);
  const box = useRef<HTMLPreElement>(null);
  useEffect(() => {
    const read = () => guard(() => api.tunnelLogs(tunnel.id)).then((r) => setLines(r.lines), () => {});
    void read();
    const t = setInterval(read, 3000);
    return () => clearInterval(t);
  }, [guard, tunnel.id]);
  useEffect(() => {
    if (box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [lines]);
  return (
    <Dialog title={`${name} logs`} onClose={onClose} size="xl">
      <pre className="logs mono" ref={box} tabIndex={0}>
        {lines === null ? "Loading" : lines.length ? lines.join("\n") : "Nothing yet"}
      </pre>
      <div className="import-actions">
        <button type="button" className="ghost" onClick={onClose}>Close</button>
      </div>
    </Dialog>
  );
}

/** What xray wrote, newest at the bottom, read again every few seconds. */
function LogsDialog({ guard, onClose }: { guard: Guard; onClose: () => void }) {
  const [lines, setLines] = useState<string[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const box = useRef<HTMLPreElement>(null);
  const atEnd = useRef(true);
  useEffect(() => {
    const read = () => guard(() => api.xrayLogs()).then((r) => (setLines(r.lines), setError(null)), (e) => setError(errorText(e)));
    void read();
    const t = setInterval(read, 3000);
    return () => clearInterval(t);
  }, [guard]);
  useEffect(() => {
    if (atEnd.current && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [lines, filter]);
  const shown = (lines ?? []).filter((l) => !filter.trim() || l.toLowerCase().includes(filter.trim().toLowerCase()));
  return (
    <Dialog title="xray logs" onClose={onClose} size="xl">
      <p className="dialog-text">The last 500 lines xray wrote, newest at the bottom. For more, like every connection, set the log level to info or debug and add an access log in Core settings</p>
      <input className="field" value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="Filter" spellCheck={false} aria-label="Filter" />
      <pre
        className="logs mono"
        ref={box}
        tabIndex={0}
        onScroll={(e) => {
          const el = e.currentTarget;
          atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
        }}
      >
        {lines === null ? "Loading" : shown.length ? shown.join("\n") : filter ? "No lines match" : "Nothing yet"}
      </pre>
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        <button type="button" className="ghost" onClick={onClose}>Close</button>
      </div>
    </Dialog>
  );
}

/** xray's config around the inbounds: outbounds, routing, DNS and the rest, like Marzban's core settings. */
function CoreDialog({ guard, onClose, onSaved }: { guard: Guard; onClose: () => void; onSaved: () => void }) {
  const [text, setText] = useState<string | null>(null);
  const [fallback, setFallback] = useState("");
  const [saved, setSaved] = useState(false);
  useEffect(() => {
    guard(() => api.core()).then((c) => (setText(c.core), setFallback(c.default)), () => {});
  }, [guard]);
  const { busy, error, submit } = useSubmit(async () => {
    const r = await guard(() => api.setCore(text ?? ""));
    setText(r.core);
    setSaved(true);
    onSaved();
  });
  return (
    <Dialog title="Core settings" onClose={onClose} onSubmit={submit} size="xl">
      <p className="dialog-text">
        xray's config around your inbounds: outbounds like WARP, routing rules, DNS and logs. The panel adds the inbounds, its API and counting. Inbounds written here run too, but no one gets keys on them. xray checks it before it's saved
      </p>
      <textarea className="field mono code" rows={20} value={text ?? "Loading"} onChange={(e) => (setText(e.target.value), setSaved(false))} spellCheck={false} disabled={text === null} />
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        <button type="button" className="ghost push" onClick={() => (setText(fallback), setSaved(false))}>Start over</button>
        {saved && <span className="saved"><Check size={14} strokeWidth={2} /> Saved, xray restarts</span>}
        <button type="button" className="ghost" onClick={onClose}>Close</button>
        <button className="primary" disabled={busy || text === null}>{busy ? "Checking" : "Save"}</button>
      </div>
    </Dialog>
  );
}

/** Keys for the panel's API. Each is shown once, when it's made. */
function ApiKeys({ guard }: { guard: Guard }) {
  const [keys, setKeys] = useState<ApiKey[] | null>(null);
  const [name, setName] = useState("");
  const [write, setWrite] = useState(false);
  const [made, setMade] = useState<string | null>(null);
  const [removing, setRemoving] = useState<ApiKey | null>(null);
  const load = useCallback(() => guard(() => api.keys()).then(setKeys, () => {}), [guard]);
  useEffect(() => void load(), [load]);
  const add = useSubmit(async () => {
    const k = await guard(() => api.addKey(name, write));
    setMade(k.key);
    setName("");
    setWrite(false);
    await load();
  });
  const when = (t: number) => new Date(t * 1000).toLocaleDateString();
  return (
    <form className="group" onSubmit={add.submit}>
      <div className="group-head"><h2>API keys</h2></div>
      <p className="dialog-text">
        Scripts and bots manage this panel with a key, sent as <code>Authorization: Bearer</code> and the key. The docs list every request. A key can't change your password, settings or other keys
      </p>
      {keys && keys.length > 0 && (
        <ul className="list">
          {keys.map((k) => (
            <li key={k.id}>
              <div className="item static">
                <KeyRound {...ICON} />
                <span className="item-name"><bdi>{k.name}</bdi></span>
                <span className="item-meta">{k.can_write ? "Reads and changes" : "Reads only"}</span>
                <span className="item-end">{k.last_used ? `Used ${when(k.last_used)}` : "Never used"} · ends in {k.hint}</span>
                <button type="button" className="icon-btn" aria-label={`Remove ${k.name}`} title="Remove" onClick={() => setRemoving(k)}>
                  <Trash2 {...ICON} />
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
      {made && (
        <div className="made-key">
          <code className="link">{made}</code>
          <p className="note-warn">Copy it now. The panel keeps only a hash of it, so it can't show it again</p>
          <div className="made-actions">
            <CopyButton text={made} label="Copy key" />
            <button type="button" className="ghost" onClick={() => setMade(null)}>Done</button>
          </div>
        </div>
      )}
      <label className="setting">
        <span className="setting-text">
          New key
          <small>A name to know it by, like the bot that uses it</small>
        </span>
        <input className="field" value={name} onChange={(e) => setName(e.target.value)} placeholder="Telegram bot" />
      </label>
      <div className="switch-row">
        <span id="key-write">
          Can change things
          <small>Add, change and remove users and servers. Off, it can only read them</small>
        </span>
        <button type="button" className="switch" role="switch" aria-checked={write} aria-labelledby="key-write" onClick={() => setWrite((v) => !v)} />
      </div>
      <div className="setting-actions">
        <button className="primary" disabled={!name.trim() || add.busy}>Make key</button>
        {add.error && <span className="error">{add.error}</span>}
      </div>
      {removing && (
        <Confirm
          title={`Remove ${removing.name}?`}
          text="Anything using it stops working at once"
          action="Remove"
          onCancel={() => setRemoving(null)}
          onConfirm={async () => {
            const k = removing;
            setRemoving(null);
            await guard(() => api.removeKey(k.id)).catch(() => {});
            await load();
          }}
        />
      )}
    </form>
  );
}

const COUNTING: { id: Counting; name: string; about: string }[] = [
  { id: "client", name: "Leonida reports it", about: "Works with every server, with no setup on them" },
  { id: "server", name: "Servers count it", about: "Exact, and can't be faked. Each server you set it up on, in its window, gives each person their own key" },
];

export const MODES: { id: Mode; name: string; about: string }[] = [
  { id: "host", name: "Host", about: "The panel runs the servers itself, on its Xray and WireGuard & OpenVPN pages" },
  { id: "middle", name: "Middleman", about: "You add servers from elsewhere, and people reach them through the panel" },
  { id: "both", name: "Both", about: "The panel runs servers and passes people on to others" },
];

type SettingsTab = "panel" | "updates" | "password" | "keys";
const SETTINGS_TABS: { id: SettingsTab; name: string }[] = [
  { id: "panel", name: "Panel" },
  { id: "updates", name: "Updates" },
  { id: "password", name: "Password" },
  { id: "keys", name: "API keys" },
];

function SettingsPage({ settings, guard, onSaved }: { settings: PanelSettings; guard: Guard; onSaved: (s: PanelSettings) => void }) {
  const [name, setName] = useState(settings.name);
  const [address, setAddress] = useState(settings.address);
  const [limit, setLimit] = useState(limitToGb(settings.data_limit));
  const [counting, setCounting] = useState<Counting>(settings.counting);
  const [sharing, setSharing] = useState(settings.sharing ?? true);
  const [relayAll, setRelayAll] = useState(settings.relay_all ?? false);
  const mode = settings.mode ?? "both";
  const [tab, setTab] = useState<SettingsTab>(() => (sessionStorage.getItem("settings-tab") as SettingsTab) || "panel");
  useEffect(() => sessionStorage.setItem("settings-tab", tab), [tab]);
  const [switching, setSwitching] = useState<Mode | null>(null);
  // A switch can turn passing everything on or off; the page stays as it is otherwise.
  useEffect(() => setRelayAll(settings.relay_all ?? false), [settings.relay_all]);
  const [modeError, setModeError] = useState<string | null>(null);
  /** Takes effect at once: the menu changes and this page shows what the mode uses. */
  const pickMode = async (m: Mode) => {
    if (m === mode || switching) return;
    setSwitching(m);
    setModeError(null);
    try {
      // A middleman passes everything on from the start; a host passes nothing on.
      const relay_all = m === "middle" ? settings.address.trim() !== "" : m === "host" ? false : (settings.relay_all ?? false);
      // Long enough to see the bar, even when saving is instant.
      const [v] = await Promise.all([guard(() => api.saveSettings({ ...settings, mode: m, relay_all })), new Promise((r) => setTimeout(r, 450))]);
      onSaved(v);
    } catch (e) {
      setModeError(errorText(e));
    } finally {
      setSwitching(null);
    }
  };
  const [saved, setSaved] = useState(false);
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [changed, setChanged] = useState(false);
  const dirty = name !== settings.name || address !== settings.address || limit !== limitToGb(settings.data_limit) || counting !== settings.counting || sharing !== (settings.sharing ?? true) || relayAll !== (settings.relay_all ?? false);
  const save = useSubmit(async () => {
    onSaved(await guard(() => api.saveSettings({ name, address, data_limit: limitFromGb(limit) ?? null, counting, sharing, relay_all: mode !== "host" && relayAll, mode })));
    setSaved(true);
  });
  const change = useSubmit(async () => {
    await guard(() => api.changePassword(current, next));
    setCurrent("");
    setNext("");
    setChanged(true);
  });
  const plain = address ? address.startsWith("http://") : window.location.protocol === "http:";

  return (
    <>
      <header className="panel-head">
        <h1>Settings</h1>
      </header>
      <div
        className="tabs"
        role="tablist"
        aria-label="Settings pages"
        onKeyDown={(e) => {
          const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
          if (!step) return;
          const ids = SETTINGS_TABS.map((t) => t.id);
          const next = ids[(ids.indexOf(tab) + step + ids.length) % ids.length];
          setTab(next);
          document.getElementById(`tab-${next}`)?.focus();
        }}
      >
          {SETTINGS_TABS.map((t) => (
            <button key={t.id} type="button" role="tab" id={`tab-${t.id}`} tabIndex={tab === t.id ? 0 : -1} aria-selected={tab === t.id} aria-controls="settings-page" onClick={() => setTab(t.id)}>
              {t.name}
            </button>
          ))}
      </div>
      <div className="scroll" id="settings-page" role="tabpanel" aria-labelledby={`tab-${tab}`} key={tab}>
        {tab === "panel" && <>
        <section className="group mode-group" aria-labelledby="mode-head" aria-busy={switching !== null}>
          {switching && <div className="mode-progress" role="progressbar" aria-label={`Switching to ${MODES.find((m) => m.id === switching)?.name}`} />}
          <div className="group-head">
            <h2 id="mode-head">What this panel does</h2>
          </div>
          <div className="mode-switch" role="radiogroup" aria-labelledby="mode-head">
            {MODES.map((m) => (
              <button
                type="button"
                role="radio"
                aria-checked={(switching ?? mode) === m.id}
                key={m.id}
                className={`mode-card ${(switching ?? mode) === m.id ? "selected" : ""}`}
                disabled={switching !== null}
                onClick={() => void pickMode(m.id)}
              >
                <span className="mode-icon">{m.id === "host" ? <Network {...ICON} /> : m.id === "middle" ? <Link2 {...ICON} /> : <Layers {...ICON} />}</span>
                <span className="mode-name">{switching === m.id ? "Switching" : m.name}</span>
                <small>{m.about}</small>
              </button>
            ))}
          </div>
          {modeError && <p className="mode-note error">{modeError}</p>}
        </section>
        <form className="group" onSubmit={save.submit}>
          <div className="group-head"><h2>Panel</h2></div>
          <label className="setting">
            <span className="setting-text">
              Name
              <small>Shown in Leonida above this panel's servers</small>
            </span>
            <input className="field" value={name} onChange={(e) => (setName(e.target.value), setSaved(false))} />
          </label>
          <label className="setting">
            <span className="setting-text">
              Address
              <small>Where people reach this panel, used in sign-in links</small>
            </span>
            <input className="field" value={address} placeholder={window.location.origin} onChange={(e) => (setAddress(e.target.value), setSaved(false))} spellCheck={false} />
            {plain && <small className="note-warn">Without https://, passwords cross the network unencrypted. The docs show how to add it</small>}
          </label>
          <div className="setting">
            <span className="setting-text">
              Data limit
              <small>For all users together. When it's used up, everyone's servers stop until you raise it</small>
            </span>
            <LimitField label="" hint="" value={limit} onChange={(v) => (setLimit(v), setSaved(false))} used={settings.used ?? 0} />
          </div>
          {mode !== "host" && <div className="counting">
            <span className="setting-text" id="counting-head">
              Who counts data
              <small>For every limit on this panel</small>
            </span>
            <div className="list" role="radiogroup" aria-labelledby="counting-head">
              {COUNTING.map((c) => (
                <label className={`item choice ${counting === c.id ? "selected" : ""}`} key={c.id}>
                  <input type="radio" name="counting" checked={counting === c.id} onChange={() => (setCounting(c.id), setSaved(false))} />
                  <span className="choice-text">
                    {c.name}
                    <small>{c.about}</small>
                  </span>
                </label>
              ))}
            </div>
            {counting === "client" ? (
              <small className="note-warn">Someone who changes their copy of Leonida can report less than they use, so treat limits as a guide, not a guarantee</small>
            ) : (
              <small className="limit-note">Servers that aren't set up for it are still counted by Leonida</small>
            )}
          </div>}
          <div className="setting toggle">
            <span className="setting-text" id="sharing-head">
              Sharing
              <small>People may share their connection with their own paired devices and their Wi-Fi network. Off, a connection to these servers stays on the device that made it</small>
            </span>
            <button type="button" className="switch" role="switch" aria-checked={sharing} aria-labelledby="sharing-head" onClick={() => (setSharing((v) => !v), setSaved(false))} />
          </div>
          {mode !== "host" && <div className="setting toggle">
            <span className="setting-text" id="relay-all-head">
              Everything through the panel
              <small>{address.trim()
                ? "People connect to this panel for every server, and the panel connects to the servers, so their apps never reach a server's own address. Servers the panel runs are left as they are"
                : "Write the panel's address above first. People's apps connect to the panel there"}</small>
            </span>
            <button type="button" className="switch" role="switch" aria-checked={relayAll} aria-labelledby="relay-all-head" disabled={!address.trim() && !relayAll} onClick={() => (setRelayAll((v) => !v), setSaved(false))} />
          </div>}
          <div className="setting-actions">
            <button className="primary" disabled={!dirty || save.busy || limitFromGb(limit) === undefined}>Save</button>
            {saved && !dirty && <span className="saved"><Check size={14} strokeWidth={2} /> Saved</span>}
            {save.error && <span className="error">{save.error}</span>}
          </div>
        </form>
        </>}
        {tab === "updates" && <CriticalSettings settings={settings} save={async (s) => onSaved(await guard(() => api.saveSettings(s)))} />}
        {tab === "password" && <form className="group" onSubmit={change.submit}>
          <div className="group-head"><h2>Your password</h2></div>
          <label className="setting">
            <span className="setting-text">Current password</span>
            <input className="field" type="password" value={current} onChange={(e) => (setCurrent(e.target.value), setChanged(false))} autoComplete="current-password" />
          </label>
          <label className="setting">
            <span className="setting-text">
              New password
              <small>At least 8 characters. Signs you out everywhere else</small>
            </span>
            <input className="field" type="password" value={next} onChange={(e) => (setNext(e.target.value), setChanged(false))} autoComplete="new-password" />
          </label>
          <div className="setting-actions">
            <button className="primary" disabled={!current || next.length < 8 || change.busy}>Change password</button>
            {changed && <span className="saved"><Check size={14} strokeWidth={2} /> Changed</span>}
            {change.error && <span className="error">{change.error}</span>}
          </div>
        </form>}
        {tab === "keys" && <ApiKeys guard={guard} />}
      </div>
    </>
  );
}

// Dialogs

/** Escape calls f. Over another window, it closes only this one. */
function useEscape(f: () => void, over = false) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (over) e.stopPropagation();
      f();
    };
    document.addEventListener("keydown", key, over);
    return () => document.removeEventListener("keydown", key, over);
  }, [f, over]);
}

export function Dialog({ title, onClose, children, onSubmit, over = false, size }: { title: string; onClose: () => void; children: React.ReactNode; onSubmit?: (e: React.FormEvent) => void; over?: boolean; size?: "xl" }) {
  useEscape(onClose, over);
  const Box = onSubmit ? "form" : "div";
  const box = (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <Box
        className={`dialog wide ${size ?? ""}`}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        // Events from a window over this one reach it through React too, so they stop here.
        onSubmit={(e: React.FormEvent) => {
          e.stopPropagation();
          onSubmit?.(e);
        }}
        onMouseDown={over ? (e: React.MouseEvent) => e.stopPropagation() : undefined}
      >
        <header className="dialog-head">
          <h2><bdi>{title}</bdi></h2>
          <button type="button" className="icon-btn" aria-label="Close" onClick={onClose}>
            <X {...ICON} />
          </button>
        </header>
        {children}
      </Box>
    </div>
  );
  // Over another window it goes outside it, so its form isn't inside the other's.
  return over ? createPortal(box, document.body) : box;
}

export function Confirm({ title, text, action, danger = true, onCancel, onConfirm }: { title: string; text: string; action: string; danger?: boolean; onCancel: () => void; onConfirm: () => void }) {
  useEscape(onCancel);
  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onCancel()}>
      <div className="dialog" role="alertdialog" aria-modal="true" aria-label={title}>
        <h2><bdi>{title}</bdi></h2>
        <p className="dialog-text">{text}</p>
        <div className="import-actions">
          {/* Focused, so Enter doesn't remove. */}
          <button className="ghost" onClick={onCancel} autoFocus>Cancel</button>
          <button className={`primary ${danger ? "danger" : ""}`} onClick={onConfirm}>{action}</button>
        </div>
      </div>
    </div>
  );
}

const toDate = (expire: number | null) => (expire ? new Date(expire * 1000).toISOString().slice(0, 10) : "");
const fromDate = (v: string) => (v ? Math.floor(new Date(`${v}T23:59:59`).getTime() / 1000) : null);

/** A data limit in GB, what's used of it, and a way to count from nothing again. */
function LimitField({ label, hint, value, onChange, used, onReset }: { label: string; hint: string; value: string; onChange: (v: string) => void; used?: number; onReset?: () => void }) {
  const limit = limitFromGb(value);
  const share = used !== undefined && limit ? Math.min(1, used / limit) : null;
  return (
    <label>
      {label}
      <span className="row-field unit-field">
        <input className="field" inputMode="decimal" value={value} onChange={(e) => onChange(e.target.value)} placeholder="No limit" />
        <span className="unit" aria-hidden="true">GB</span>
      </span>
      {limit === undefined ? (
        <small className="error">Type a number of GB, or leave it empty for no limit</small>
      ) : (
        <small className="usage-line">
          {used !== undefined ? (
            <>
              <span>
                {formatBytes(used)} used{limit ? ` of ${formatBytes(limit)}` : ""}
              </span>
              {used > 0 && onReset && (
                <button type="button" className="link-btn" onClick={onReset}>
                  Reset
                </button>
              )}
            </>
          ) : (
            hint
          )}
        </small>
      )}
      {share !== null && (
        <span className={`meter ${share >= 1 ? "full" : share >= 0.9 ? "warn" : ""}`} aria-hidden="true">
          <span style={{ width: `${share * 100}%` }} />
        </span>
      )}
    </label>
  );
}

/** "1.2 of 10 GB", "1.2 GB", or nothing when nothing was used and there's no limit. */
/** A small ring that fills as a limit is used. Empty space when there's no limit, so rows line up. */
function UsageRing({ used, limit }: { used: number; limit: number | null }) {
  if (!limit) return <span className="usage-ring" aria-hidden="true" />;
  const share = Math.min(1, used / limit);
  const r = 6;
  const around = 2 * Math.PI * r;
  return (
    <svg className="usage-ring" viewBox="0 0 16 16" role="img" aria-label={`${Math.round(share * 100)}% used`}>
      <circle cx="8" cy="8" r={r} className="usage-ring-track" />
      {share > 0 && <circle cx="8" cy="8" r={r} className="usage-ring-fill" strokeDasharray={`${share * around} ${around}`} transform="rotate(-90 8 8)" />}
    </svg>
  );
}

function usageText(used: number, limit: number | null) {
  if (limit) return `${formatBytes(used)} of ${formatBytes(limit)}`;
  return used > 0 ? formatBytes(used) : "";
}

const ROLES = [
  { value: "user", name: "User" },
  { value: "admin", name: "Admin" },
];

function UserDialog({
  user,
  servers,
  packs,
  users,
  counting,
  outside,
  onAddServers,
  onSaveServer,
  onClose,
  onSave,
  onRemove,
  onReset,
}: {
  user: User | null;
  outside: boolean;
  servers: Server[];
  packs: Pack[];
  users: User[];
  counting: Counting;
  /** Adds servers only this person gets, and gives their ids. */
  onAddServers: (found: { name: string; config: string }[]) => Promise<number[]>;
  /** Saves a server, like its login, without leaving this window. */
  onSaveServer: (s: ServerInput, id: number) => Promise<void>;
  onClose: () => void;
  onSave: (u: UserInput, id?: number) => Promise<void>;
  onRemove: (u: User) => void;
  onReset: (u: User) => void;
}) {
  const [username, setUsername] = useState(user?.username ?? "");
  const [password, setPassword] = useState(user ? "" : randomPassword());
  const [note, setNote] = useState(user?.note ?? "");
  const [enabled, setEnabled] = useState(user?.enabled ?? true);
  const [role, setRole] = useState<Role>(user?.role ?? "user");
  const [ends, setEnds] = useState(toDate(user?.expire ?? null));
  const [limit, setLimit] = useState(limitToGb(user?.data_limit ?? null));
  const [chosen, setChosen] = useState<Set<number>>(new Set(user ? user.servers : packs.length ? [] : servers.filter((s) => !s.single).map((s) => s.id)));
  // With packs, someone new starts with the only one there is, or none.
  const [theirs, setTheirs] = useState<number[]>(user ? user.packs : packs.length === 1 ? [packs[0].id] : []);
  const all = serversOf({ servers: [...chosen], packs: theirs }, packs);
  const packOf = (s: Server) => packs.find((p) => theirs.includes(p.id) && p.servers.includes(s.id));
  /** Who else has a one-person server. */
  const holder = (s: Server) => (s.single ? users.find((u) => u.id !== user?.id && serversOf(u, packs).has(s.id))?.username : undefined);
  const [own, setOwn] = useState<string | null>(null);
  const [loginFor, setLoginFor] = useState<Server | null>(null);
  const [ownError, setOwnError] = useState<string | null>(null);
  const ownFile = useRef<HTMLInputElement>(null);
  const addOwn = async (found: { name: string; config: string }[]) => {
    setOwnError(null);
    if (found.length === 0) return setOwnError("No share link, OpenVPN profile or WireGuard file in that");
    try {
      const ids = await onAddServers(found);
      setChosen((c) => new Set([...c, ...ids]));
      setOwn(null);
    } catch (e) {
      setOwnError(errorText(e));
    }
  };
  const toggle = (id: number) =>
    setChosen((c) => {
      const n = new Set(c);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  const { busy, error, submit } = useSubmit(() =>
    onSave({ username: username.trim(), password: password || undefined, note: note.trim(), enabled, expire: fromDate(ends), servers: [...chosen], packs: theirs, data_limit: limitFromGb(limit) ?? null, role }, user?.id),
  );

  return (
    <Dialog title={user ? `Edit ${user.username}` : "New user"} onClose={onClose} onSubmit={submit}>
      <label>
        Username
        <input className="field" value={username} onChange={(e) => setUsername(e.target.value)} autoFocus={!user} spellCheck={false} autoComplete="off" />
      </label>
      <label>
        {user ? "New password" : "Password"}
        <span className="row-field">
          <input className="field" value={password} onChange={(e) => setPassword(e.target.value)} spellCheck={false} autoComplete="off" placeholder={user ? "Leave empty to keep it" : ""} />
          <button type="button" className="icon-btn" aria-label="Make a new password" title="Make a new password" onClick={() => setPassword(randomPassword())}>
            <RefreshCw {...ICON} />
          </button>
        </span>
      </label>
      <label>
        Note
        <input className="field" value={note} onChange={(e) => setNote(e.target.value)} placeholder="Only you see it" />
      </label>
      <div className="label">
        Role
        <Select label="Role" value={role} options={ROLES} onChange={(v) => setRole(v as Role)} />
        <small>{role === "admin" ? "Their Leonida asks them about this panel's critical updates. They can't open or change anything else here" : "Uses the servers you give them"}</small>
      </div>
      <label>
        Ends on
        <DatePicker value={ends} onChange={setEnds} empty="No end" />
      </label>
      <LimitField label="Data limit" hint="On all their servers together" value={limit} onChange={setLimit} used={user?.used} onReset={user ? () => onReset(user) : undefined} />
      {limitFromGb(limit) && servers.some((s) => all.has(s.id) && !s.remote && !(counting === "server" && s.api && canCount(s.config))) ? (
        <small className="limit-note">{counting === "server" ? "Some of their servers have no xray API set, so their Leonida counts the data there" : "Counted by their Leonida, so a changed copy can report less than it uses"}</small>
      ) : null}
      <div className="switch-row">
        <span id="user-on">
          Account on
          <small>Turned off, they can't sign in or refresh</small>
        </span>
        <button type="button" className="switch" role="switch" aria-checked={enabled} aria-labelledby="user-on" onClick={() => setEnabled((v) => !v)} />
      </div>
      {packs.length > 0 && (
        <div className="label">
          <span className="pick-head">
            Packs <small>{theirs.length} of {packs.length}</small>
          </span>
          <ul className="list pick-list" aria-label="Packs">
            {packs.map((p) => (
              <li key={p.id}>
                <button type="button" className="item" role="checkbox" aria-checked={theirs.includes(p.id)} onClick={() => setTheirs((t) => (t.includes(p.id) ? t.filter((x) => x !== p.id) : [...t, p.id]))}>
                  <span className="tick"><Check size={12} strokeWidth={3} /></span>
                  <span className="item-icon"><PackIcon icon={p.icon} /></span>
                  <span className="item-name"><bdi>{p.name}</bdi></span>
                  <span className="item-meta">{p.servers.length === 1 ? "1 server" : `${p.servers.length} servers`}</span>
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}
      <div className="label">
        <span className="pick-head">
          Servers <small>{all.size} of {servers.length}</small>
        </span>
        <ul className={`list pick-list ${servers.some((s) => s.single && hasOpenVpnLogin(s)) ? "with-login" : ""}`} aria-label="Servers">
          {servers.map((s) => {
            const taken = holder(s);
            const pack = packOf(s);
            return (
              <li key={s.id} className={s.single && hasOpenVpnLogin(s) ? "has-login" : undefined}>
                <button
                  type="button"
                  className="item"
                  role="checkbox"
                  aria-checked={all.has(s.id)}
                  disabled={!!taken || !!pack}
                  onClick={() => toggle(s.id)}
                  onContextMenu={(e) => {
                    if (!s.single || !hasOpenVpnLogin(s)) return;
                    e.preventDefault();
                    setLoginFor(s);
                  }}
                >
                  <span className="tick"><Check size={12} strokeWidth={3} /></span>
                  <span className="item-name">
                    <bdi>{s.name}</bdi>
                    {s.single && <small>{taken ? `Only for ${taken}` : "For one person"}</small>}
                  </span>
                  <span className="item-meta">{pack ? `In ${pack.name}` : serverKind(s)}</span>
                </button>
                {s.single && hasOpenVpnLogin(s) && (
                  <button type="button" className="icon-btn row-login" aria-label={`${s.name} login`} data-tip="OpenVPN login" onClick={() => setLoginFor(s)}>
                    <Settings2 {...ICON} />
                  </button>
                )}
              </li>
            );
          })}
        </ul>
        {!outside ? null : own === null ? (
          <span className="own-actions">
            <button type="button" className="ghost" onClick={() => (setOwn(""), setOwnError(null))}>
              <Plus {...ICON} /> Server only for them
            </button>
          </span>
        ) : (
          <span className="own-box">
            <textarea className="field mono" rows={4} value={own} autoFocus spellCheck={false} onChange={(e) => setOwn(e.target.value)} placeholder="Paste a link, a subscription link like Marzban's, an OpenVPN profile or a WireGuard file made for this person. Nobody else can be given it" />
            <span className="own-actions">
              <button type="button" className="ghost push" onClick={() => ownFile.current?.click()}>
                <FileUp {...ICON} /> Choose a file
              </button>
              <button type="button" className="ghost" onClick={() => setOwn(null)}>Don't add</button>
              <button type="button" className="primary" disabled={readServers(own).length === 0} onClick={() => void addOwn(readServers(own))}>Add for them</button>
            </span>
          </span>
        )}
        <input
          ref={ownFile}
          type="file"
          accept=".ovpn,.conf,.txt,.json"
          multiple
          hidden
          onChange={async (e) => {
            const files = Array.from(e.target.files ?? []);
            e.target.value = "";
            await addOwn((await Promise.all(files.map(async (f) => readServers(await f.text(), f.name)))).flat());
          }}
        />
        {ownError && <small className="error">{ownError}</small>}
      </div>
      {error && <p className="error">{error}</p>}
      {loginFor && (
        <ServerLoginDialog
          server={loginFor}
          onClose={() => setLoginFor(null)}
          onSave={async (input, id) => {
            await onSaveServer(input, id);
            setLoginFor(null);
          }}
        />
      )}
      <div className="import-actions">
        {user && (
          <button type="button" className="ghost text-danger push" onClick={() => onRemove(user)}>
            Remove
          </button>
        )}
        <button type="button" className="ghost" onClick={onClose}>Cancel</button>
        <button className="primary" disabled={busy || !username.trim() || (!user && password.length < 8) || limitFromGb(limit) === undefined}>
          {user ? "Save" : "Add user"}
        </button>
      </div>
    </Dialog>
  );
}

/** The same choices for a server only one person gets. */
const ONE_LOGIN_CHOICES = [
  { ask: false, name: "Saved here", about: "Type their login here. Leonida signs in with it, so they never type it" },
  { ask: true, name: "They type it", about: "Leonida asks them for it, and the key's password if it has one, the first time they connect. It's kept in their system's password store" },
];

const LOGIN_CHOICES = [
  { ask: false, name: "The same for everyone", about: "Type it here. Leonida signs in with it, so people never see it" },
  { ask: true, name: "Each person types their own", about: "Leonida asks for it, and the key's password if it has one, the first time they connect. It's kept in their system's password store" },
];

/** An OpenVPN server's login as the owner edits it. Passwords left untouched stay saved. */
type LoginInput = { ask: boolean; username: string; password?: string; key?: string };
const loginOf = (s: Server): LoginInput => ({ ask: s.ask_login, username: s.login_username });
const loginInput = (l: LoginInput | null) =>
  l
    ? { login_username: l.username.trim(), login_password: l.password, key_password: l.key, ask_login: l.ask }
    : { login_username: "", login_password: "", key_password: "", ask_login: false };

/** What a server's whole input is, from what's saved, to change one part of it. */
export const inputOf = (s: Server): ServerInput => ({
  name: s.name,
  config: s.config,
  data_limit: s.data_limit,
  login_username: s.login_username,
  updates: s.updates,
  ask_login: s.ask_login,
  icon: s.icon,
  api: s.api,
  inbound: s.inbound,
  single: s.single,
  relay: s.relay,
});

/** Whether a server signs in with an OpenVPN login the panel can hold. */
const hasOpenVpnLogin = (s: Server) => !s.remote && s.tunnel === null && protocolOf(s.config) === "OpenVPN";

function OpenVpnLogin({ server, single, login, onChange }: { server: Server; single: boolean; login: LoginInput; onChange: (l: LoginInput) => void }) {
  const set = (part: Partial<LoginInput>) => onChange({ ...login, ...part });
  return (
    <>
      <span className="sub-head">
        OpenVPN login
        <small>Only if the profile needs a username and password</small>
      </span>
      <div className="list choices" role="radiogroup" aria-label="OpenVPN login">
        {(single ? ONE_LOGIN_CHOICES : LOGIN_CHOICES).map((c) => (
          <label className={`item choice ${login.ask === c.ask ? "selected" : ""}`} key={String(c.ask)}>
            <input type="radio" name="ask-login" checked={login.ask === c.ask} onChange={() => set({ ask: c.ask })} />
            <span className="choice-text">
              {c.name}
              <small>{c.about}</small>
            </span>
          </label>
        ))}
      </div>
      {!login.ask && (
        <div className="pair">
          <label>
            Username
            <input className="field" value={login.username} onChange={(e) => set({ username: e.target.value })} spellCheck={false} autoComplete="off" placeholder="None" />
          </label>
          <label>
            Password
            <input className="field" type="password" value={login.password ?? ""} onChange={(e) => set({ password: e.target.value })} autoComplete="new-password" placeholder={server.has_login_password ? "Saved. Type to change" : "None"} />
          </label>
        </div>
      )}
      {!login.ask && (
        <label>
          Key password
          <input className="field" type="password" value={login.key ?? ""} onChange={(e) => set({ key: e.target.value })} autoComplete="new-password" placeholder={server.has_key_password ? "Saved. Type to change" : "Only if the profile's key has one"} />
        </label>
      )}
    </>
  );
}

/** Just an OpenVPN server's login, opened from a user's server list. */
function ServerLoginDialog({ server, onClose, onSave }: { server: Server; onClose: () => void; onSave: (s: ServerInput, id: number) => Promise<void> }) {
  const [login, setLogin] = useState<LoginInput>(() => loginOf(server));
  const [icon, setIcon] = useState(server.icon);
  const { busy, error, submit } = useSubmit(() => onSave({ ...inputOf(server), ...loginInput(login), icon }, server.id));
  return (
    <Dialog title={`${server.name} login`} onClose={onClose} onSubmit={submit} over>
      <IconPicker value={icon} onChange={setIcon} />
      <OpenVpnLogin server={server} single={server.single} login={login} onChange={setLogin} />
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        <button type="button" className="ghost" onClick={onClose}>Cancel</button>
        <button className="primary" disabled={busy}>Save</button>
      </div>
    </Dialog>
  );
}

function ServerDialog({ server, counting, relaying, onClose, onSave, onRemove, onReset }: { server: Server; counting: Counting; relaying: boolean; onClose: () => void; onSave: (s: ServerInput, id: number) => Promise<void>; onRemove: (s: Server) => void; onReset: (s: Server) => void }) {
  const [name, setName] = useState(server.name);
  const [config, setConfig] = useState(server.config);
  const [limit, setLimit] = useState(limitToGb(server.data_limit));
  const [login, setLogin] = useState<LoginInput>(() => loginOf(server));
  const [updates, setUpdates] = useState(server.updates);
  const [icon, setIcon] = useState(server.icon);
  const [apiAddress, setApiAddress] = useState(server.api);
  const single = server.single;
  const [inbound, setInbound] = useState(server.inbound);
  const [relay, setRelay] = useState(server.relay);
  const [remote, setRemote] = useState<RemoteInput | null>(server.remote ? { ...server.remote } : null);
  const openvpn = !remote && server.tunnel === null && protocolOf(config) === "OpenVPN";
  const countable = !remote && canCount(config);
  const relayable = relaying && server.own === null && server.tunnel === null;
  const status = server.counting;
  const { busy, error, submit } = useSubmit(() =>
    onSave(
      {
        ...(remote ? { remote } : {}),
        name: name.trim(),
        config: config.trim(),
        data_limit: limitFromGb(limit) ?? null,
        ...loginInput(openvpn ? login : null),
        updates,
        icon,
        api: countable ? apiAddress.trim() : "",
        inbound: countable ? inbound.trim() : "",
        single,
        relay: relayable ? relay : server.relay,
      },
      server.id,
    ),
  );
  return (
    <Dialog title={`Edit ${server.name}`} onClose={onClose} onSubmit={submit}>
      <label>
        Name
        <input className="field" value={name} onChange={(e) => setName(e.target.value)} placeholder={nameFromConfig(config)} />
      </label>
      <IconPicker value={icon} onChange={setIcon} />
      {server.tunnel !== null ? (
        <p className="limit-note">
          The panel runs it. Its settings are on the VPN page, and each person gets a {protocolOf(server.config) === "WireGuard" ? "key" : "login"} of their own, counted here
        </p>
      ) : server.own !== null ? (
        <p className="limit-note">
          Runs on this panel's xray. Its link comes from the Xray page, and each person gets a key of their own.{" "}
          {status?.ok ? `${status.people === 1 ? "1 person" : `${status.people} people`} let in now` : status && !status.ok ? status.error : ""}
        </p>
      ) : remote ? (
        <>
          <RemoteFields value={remote} saved={server.remote} onChange={setRemote} />
          {status?.ok ? (
            <small className="limit-note">In step. {status.people === 1 ? "1 account" : `${status.people} accounts`} there</small>
          ) : status ? (
            <small className="error">{status.error}</small>
          ) : (
            <small className="limit-note">Connecting</small>
          )}
        </>
      ) : (
        <label>
          Link, subscription or OpenVPN profile
          <textarea className="field mono" rows={8} value={config} spellCheck={false} onChange={(e) => setConfig(e.target.value)} />
        </label>
      )}
      {openvpn && <OpenVpnLogin server={server} single={false} login={login} onChange={setLogin} />}
      {counting === "server" && countable && server.own === null && (
        <>
          <span className="sub-head">
            Counting on this server
            <small>The panel gives each person a key of their own on this server's xray and counts their data there. Keep the API private: on the same machine, or a private network</small>
          </span>
          <div className="pair">
            <label>
              xray API address
              <input className="field" value={apiAddress} onChange={(e) => setApiAddress(e.target.value)} spellCheck={false} autoComplete="off" placeholder="127.0.0.1:10085" />
            </label>
            <label>
              Inbound tag
              <input className="field" value={inbound} onChange={(e) => setInbound(e.target.value)} spellCheck={false} autoComplete="off" placeholder="Found by the link's port" />
            </label>
          </div>
          {!apiAddress.trim() ? (
            <small className="limit-note">Without it, Leonida reports the data used here</small>
          ) : apiAddress.trim() !== server.api ? null : status?.ok ? (
            <small className="limit-note">Counting. {status.people === 1 ? "1 person" : `${status.people} people`} let in now</small>
          ) : status ? (
            <small className="error">{status.error}</small>
          ) : (
            <small className="limit-note">Connecting</small>
          )}
        </>
      )}
      <LimitField label="Data limit" hint="For everyone on this server together" value={limit} onChange={setLimit} used={server.used} onReset={() => onReset(server)} />
      {relayable && <div className="switch-row">
        <span id="server-relay">
          Through the panel
          <small>{server.relay_all
            ? "On for every server, from Everything through the panel in Settings"
            : relay && server.relay_ports.length > 0
            ? `People connect to this panel on ${server.relay_ports.length === 1 ? "port" : "ports"} ${server.relay_ports.join(", ")}, and the panel connects to the server. Keep ${server.relay_ports.length === 1 ? "it" : "them"} open on this machine`
            : "People connect to this panel, and the panel connects to the server, so their apps never reach the server's own address. A subscription's servers each get a port of their own"}</small>
        </span>
        <button type="button" className="switch" role="switch" aria-checked={relay || server.relay_all} aria-labelledby="server-relay" disabled={server.relay_all} onClick={() => setRelay((v) => !v)} />
      </div>}
      <div className="switch-row">
        <span id="server-updates">
          Updates over this VPN
          <small>Leonida waits for the VPN to be off before downloading an update. Turn this on to let it download while connected here</small>
        </span>
        <button type="button" className="switch" role="switch" aria-checked={updates} aria-labelledby="server-updates" onClick={() => setUpdates((v) => !v)} />
      </div>
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        <button type="button" className="ghost text-danger push" onClick={() => onRemove(server)}>
          Remove
        </button>
        <button type="button" className="ghost" onClick={onClose}>Cancel</button>
        <button className="primary" disabled={busy || !name.trim() || (!remote && !config.trim()) || (!!remote && !remoteReady(remote, server.remote)) || limitFromGb(limit) === undefined}>{busy && remote ? "Signing in" : "Save"}</button>
      </div>
    </Dialog>
  );
}

/** What each panel needs, in the words its own pages use. */
const PANEL_HELP: Record<PanelKind, { address: string; list: string; login: "password" | "either" | "token" | "link"; sub: boolean }> = {
  leonida: { address: "https://de1.example.com:8080", list: "Servers", login: "token", sub: true },
  marzban: { address: "https://panel.example.com:8000", list: "Inbounds", login: "password", sub: false },
  pasarguard: { address: "https://panel.example.com:8000", list: "Groups", login: "password", sub: false },
  marzneshin: { address: "https://panel.example.com:8000", list: "Services", login: "password", sub: false },
  "3x-ui": { address: "https://example.com:2053/path", list: "Inbounds", login: "either", sub: true },
  "x-ui": { address: "https://example.com:54321/path", list: "Inbounds", login: "password", sub: true },
  hiddify: { address: "https://example.com/path/secret-code/", list: "", login: "link", sub: true },
  "s-ui": { address: "https://example.com:2095/app", list: "Inbounds", login: "token", sub: true },
};

/** Enough to sign in with: a new password or token, or one already saved. */
function remoteReady(r: RemoteInput, saved?: RemoteInput | { has_password: boolean; has_token: boolean } | null) {
  if (!/^https?:\/\/\S+$/i.test(r.address.trim())) return false;
  const help = PANEL_HELP[r.kind];
  const keptPassword = !!saved && "has_password" in saved && saved.has_password && r.password === undefined;
  const keptToken = !!saved && "has_token" in saved && saved.has_token && r.token === undefined;
  const password = !!r.username.trim() && (!!r.password || keptPassword);
  const token = !!r.token?.trim() || keptToken;
  if (help.login === "password") return password;
  if (help.login === "either") return password || token;
  if (help.login === "token") return token;
  return true;
}

function RemoteFields({ value, saved, onChange }: { value: RemoteInput; saved?: { has_password: boolean; has_token: boolean } | null; onChange: (r: RemoteInput) => void }) {
  const set = (patch: Partial<RemoteInput>) => onChange({ ...value, ...patch });
  const help = PANEL_HELP[value.kind];
  return (
    <>
      <div className="label">
        Panel
        <div className="kinds" role="radiogroup" aria-label="Panel">
          {PANELS.map((p) => (
            <button type="button" key={p.id} role="radio" aria-checked={value.kind === p.id} className={value.kind === p.id ? "on" : ""} onClick={() => set({ kind: p.id })}>
              {p.name}
            </button>
          ))}
        </div>
      </div>
      <label>
        {help.login === "link" ? "Admin link" : "Address"}
        <input className="field" value={value.address} onChange={(e) => set({ address: e.target.value })} spellCheck={false} autoComplete="off" placeholder={help.address} />
        {help.login === "link" && <small>The link you open Hiddify's admin pages with. Its secret code signs the panel in</small>}
      </label>
      {(help.login === "password" || help.login === "either") && (
        <div className="pair">
          <label>
            Admin username
            <input className="field" value={value.username} onChange={(e) => set({ username: e.target.value })} spellCheck={false} autoComplete="off" />
          </label>
          <label>
            Password
            <input className="field" type="password" value={value.password ?? ""} onChange={(e) => set({ password: e.target.value })} autoComplete="new-password" placeholder={saved?.has_password ? "Saved. Type to change" : ""} />
          </label>
        </div>
      )}
      {(help.login === "token" || help.login === "either") && (
        <label>
          {value.kind === "leonida" ? "API key" : "API token"}{help.login === "either" ? ", instead of the password" : ""}
          <input className="field" type="password" value={value.token ?? ""} onChange={(e) => set({ token: e.target.value })} autoComplete="off" spellCheck={false} placeholder={saved?.has_token ? "Saved. Type to change" : value.kind === "leonida" ? "lp_..." : help.login === "token" ? "From Admins, then API tokens" : "Optional"} />
          {value.kind === "leonida" && <small>Make one on that panel, in Settings under API keys, that can also change things</small>}
        </label>
      )}
      <div className={help.list && help.sub ? "pair" : ""}>
        {help.list && (
          <label>
            {help.list} people get
            <input className="field" value={value.inbounds} onChange={(e) => set({ inbounds: e.target.value })} spellCheck={false} autoComplete="off" placeholder="All. Or names, with commas" />
          </label>
        )}
        {help.sub && (
          <label>
            Subscription address
            <input className="field" value={value.sub} onChange={(e) => set({ sub: e.target.value })} spellCheck={false} autoComplete="off" placeholder={value.kind === "leonida" ? "The address above" : "Read from the panel"} />
          </label>
        )}
      </div>
      <div className="switch-row">
        <span id="remote-insecure">
          Accept a self-signed certificate
          <small>Only for a panel you run, reached by its IP address</small>
        </span>
        <button type="button" className="switch" role="switch" aria-checked={value.insecure} aria-labelledby="remote-insecure" onClick={() => set({ insecure: !value.insecure })} />
      </div>
    </>
  );
}

function RemoteDialog({ onClose, onSave }: { onClose: () => void; onSave: (name: string, r: RemoteInput) => Promise<void> }) {
  const [remote, setRemote] = useState<RemoteInput>({ kind: "leonida", address: "", username: "", inbounds: "", sub: "", insecure: false });
  const [name, setName] = useState("");
  const kindName = PANELS.find((p) => p.id === remote.kind)?.name ?? "Panel";
  const fallback = (() => {
    try {
      return `${kindName} ${new URL(remote.address.trim()).hostname}`;
    } catch {
      return kindName;
    }
  })();
  const { busy, error, submit } = useSubmit(() => onSave(name.trim() || fallback, remote));
  return (
    <Dialog title="Connect another panel" onClose={onClose} onSubmit={submit}>
      <p className="dialog-text">Everyone you give this server gets an account of their own there. Leonida Panel keeps it on or off, ends it with theirs, counts what it uses and hands Leonida its subscription</p>
      <RemoteFields value={remote} onChange={setRemote} />
      <label>
        Name
        <input className="field" value={name} onChange={(e) => setName(e.target.value)} placeholder={fallback} />
      </label>
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        <button type="button" className="ghost" onClick={onClose}>Cancel</button>
        <button className="primary" disabled={busy || !remoteReady(remote)}>{busy ? "Signing in" : "Connect"}</button>
      </div>
    </Dialog>
  );
}

/** Copies text, on plain HTTP too, where browsers leave the clipboard out. */
async function copy(text: string) {
  if (navigator.clipboard) return navigator.clipboard.writeText(text);
  const box = document.createElement("textarea");
  box.value = text;
  box.style.position = "fixed";
  document.body.append(box);
  box.select();
  document.execCommand("copy");
  box.remove();
}

export function CopyButton({ text, label }: { text: string; label: string }) {
  const [done, setDone] = useState(false);
  return (
    <button
      type="button"
      className="ghost"
      onClick={() => {
        void copy(text).then(() => {
          setDone(true);
          setTimeout(() => setDone(false), 1500);
        });
      }}
    >
      {done ? <Check {...ICON} /> : <Copy {...ICON} />} {done ? "Copied" : label}
    </button>
  );
}

function ShareDialog({ address, username, password, userId, guard, onClose }: { address: string; username: string; password?: string; userId?: number; guard: Guard; onClose: () => void }) {
  const link = signInLink(address, username);
  const [qr, setQr] = useState("");
  useEffect(() => {
    QRCode.toString(link, { type: "svg", margin: 0, color: { dark: "#ededed", light: "#0000" }, errorCorrectionLevel: "M" }).then(setQr, () => setQr(""));
  }, [link]);
  const details = useMemo(
    () => [`Panel: ${address}`, `Username: ${username}`, ...(password ? [`Password: ${password}`] : [])].join("\n"),
    [address, username, password],
  );

  return (
    <Dialog title={`Share ${username}`} onClose={onClose}>
      <p className="dialog-text">The link opens Leonida with the panel and username filled in, so they only type the password</p>
      <div className="share">
        <div className="qr" aria-label="QR code of the sign-in link" role="img" dangerouslySetInnerHTML={{ __html: qr }} />
        <div className="share-text">
          <code className="link">{link}</code>
          <dl className="facts">
            <div><dt>Panel</dt><dd>{address}</dd></div>
            <div><dt>Username</dt><dd>{username}</dd></div>
            {password && <div><dt>Password</dt><dd className="mono">{password}</dd></div>}
          </dl>
        </div>
      </div>
      {password && <p className="note-warn">Copy the password now. The panel keeps only a hash of it, so it can't show it again</p>}
      <div className="import-actions">
        <CopyButton text={link} label="Copy link" />
        <CopyButton text={details} label={password ? "Copy all" : "Copy details"} />
      </div>
      {userId !== undefined && <SubLink userId={userId} address={address} guard={guard} />}
    </Dialog>
  );
}

/** A user's subscription link, for V2Ray apps other than Leonida. */
function SubLink({ userId, address, guard }: { userId: number; address: string; guard: Guard }) {
  const [path, setPath] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [renewing, setRenewing] = useState(false);
  useEffect(() => {
    guard(() => api.userSub(userId)).then((s) => setPath(s.path), (e) => setError(errorText(e)));
  }, [userId, guard]);
  const url = path ? `${address}${path}` : "";
  return (
    <div className="sub-link">
      <span className="sub-head">
        Subscription link
        <small>For other V2Ray apps, like v2rayNG, Hiddify or Streisand. In a browser, the same link opens a page with their OpenVPN and WireGuard files to download, their data and end date</small>
      </span>
      {error ? <p className="error">{error}</p> : <code className="link">{url || "Loading"}</code>}
      <div className="import-actions">
        <button
          type="button"
          className="ghost push"
          disabled={!path || renewing}
          onClick={() => {
            setRenewing(true);
            guard(() => api.renewSub(userId))
              .then((s) => setPath(s.path), (e) => setError(errorText(e)))
              .finally(() => setRenewing(false));
          }}
        >
          <RefreshCw {...ICON} /> New link
        </button>
        {url && <CopyButton text={url} label="Copy subscription link" />}
      </div>
    </div>
  );
}
