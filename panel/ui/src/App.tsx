import { useCallback, useEffect, useMemo, useState } from "react";
import { Check, Copy, KeyRound, LogOut, Plus, RefreshCw, Server as ServerIcon, Settings2, Share2, Users, X } from "lucide-react";
import QRCode from "qrcode";
import {
  api,
  daysLeft,
  nameFromConfig,
  protocolOf,
  randomPassword,
  signInLink,
  SignedOut,
  type PanelSettings,
  type Server,
  type Status,
  type User,
  type UserInput,
} from "./api";

function Mark({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="24 20 208 208" fill="currentColor" aria-hidden="true">
      <path d="M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 150 211.3V164h22a12 12 0 0 0 12-12v-6a18 18 0 0 0-18-18H90a18 18 0 0 0-18 18v6a12 12 0 0 0 12 12h22v47.3a8 8 0 0 1-13.66 5.66L52.7 177.3A16 16 0 0 1 48 166z" />
    </svg>
  );
}

const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

// Signing in

function Gate() {
  const [status, setStatus] = useState<Status | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    api.status().then(setStatus, (e) => setError(errorText(e)));
  }, []);
  useEffect(load, [load]);

  if (error) return <Center><p className="error">{error}</p></Center>;
  if (!status) return null;
  if (status.setup) return <Setup onDone={load} />;
  if (!status.signed_in) return <Login name={status.name} onDone={load} />;
  return <Panel onSignedOut={load} />;
}

function Center({ children }: { children: React.ReactNode }) {
  return <main className="center">{children}</main>;
}

function Field({ label, children, hint }: { label: string; children: React.ReactNode; hint?: string }) {
  return (
    <label className="field-row">
      <span className="field-label">{label}</span>
      {children}
      {hint && <small className="field-hint">{hint}</small>}
    </label>
  );
}

function Setup({ onDone }: { onDone: () => void }) {
  const [code, setCode] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await api.setup(code, username, password);
      onDone();
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  };
  return (
    <Center>
      <form className="card" onSubmit={submit}>
        <span className="card-mark"><Mark size={24} /></span>
        <h1>Set up your panel</h1>
        <p className="muted">Make the owner's account. The setup code is printed in the panel's log when it starts.</p>
        <Field label="Setup code">
          <input className="field" value={code} onChange={(e) => setCode(e.target.value)} autoFocus spellCheck={false} autoComplete="off" />
        </Field>
        <Field label="Username">
          <input className="field" value={username} onChange={(e) => setUsername(e.target.value)} autoComplete="username" spellCheck={false} />
        </Field>
        <Field label="Password" hint="At least 8 characters">
          <input className="field" type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="new-password" />
        </Field>
        {error && <p className="error">{error}</p>}
        <button className="primary wide" disabled={busy || !code || !username || password.length < 8}>
          Create account
        </button>
      </form>
    </Center>
  );
}

function Login({ name, onDone }: { name: string; onDone: () => void }) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await api.login(username, password);
      onDone();
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  };
  return (
    <Center>
      <form className="card" onSubmit={submit}>
        <span className="card-mark"><Mark size={24} /></span>
        <h1>Sign in to {name}</h1>
        <Field label="Username">
          <input className="field" value={username} onChange={(e) => setUsername(e.target.value)} autoFocus autoComplete="username" spellCheck={false} />
        </Field>
        <Field label="Password">
          <input className="field" type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" />
        </Field>
        {error && <p className="error">{error}</p>}
        <button className="primary wide" disabled={busy || !username || !password}>
          Sign in
        </button>
      </form>
    </Center>
  );
}

// The panel

type Page = "users" | "servers" | "settings";

function Panel({ onSignedOut }: { onSignedOut: () => void }) {
  const [page, setPage] = useState<Page>("users");
  const [users, setUsers] = useState<User[] | null>(null);
  const [servers, setServers] = useState<Server[] | null>(null);
  const [settings, setSettings] = useState<PanelSettings | null>(null);
  const [error, setError] = useState<string | null>(null);

  const guard = useCallback(
    async (f: () => Promise<unknown>) => {
      setError(null);
      try {
        await f();
      } catch (e) {
        if (e instanceof SignedOut) onSignedOut();
        else setError(errorText(e));
        throw e;
      }
    },
    [onSignedOut],
  );
  const reload = useCallback(
    () =>
      guard(async () => {
        const [u, s, st] = await Promise.all([api.users(), api.servers(), api.settings()]);
        setUsers(u);
        setServers(s);
        setSettings(st);
      }).catch(() => {}),
    [guard],
  );
  useEffect(() => void reload(), [reload]);

  const address = settings?.address || window.location.origin;
  const nav: { id: Page; label: string; icon: React.ReactNode; count?: number }[] = [
    { id: "users", label: "Users", icon: <Users size={16} strokeWidth={1.5} />, count: users?.length },
    { id: "servers", label: "Servers", icon: <ServerIcon size={16} strokeWidth={1.5} />, count: servers?.length },
    { id: "settings", label: "Settings", icon: <Settings2 size={16} strokeWidth={1.5} /> },
  ];

  return (
    <div className="shell">
      <aside className="side">
        <div className="brand">
          <Mark />
          <span className="brand-name">{settings?.name ?? "Leonida Panel"}</span>
        </div>
        <nav className="nav" aria-label="Panel">
          {nav.map((n) => (
            <button key={n.id} className={`nav-item ${page === n.id ? "selected" : ""}`} aria-current={page === n.id ? "page" : undefined} onClick={() => setPage(n.id)}>
              {n.icon}
              <span>{n.label}</span>
              {n.count !== undefined && <small>{n.count}</small>}
            </button>
          ))}
        </nav>
        <button className="nav-item signout" onClick={() => void api.logout().finally(onSignedOut)}>
          <LogOut size={16} strokeWidth={1.5} />
          <span>Sign out</span>
        </button>
      </aside>
      <main className="content">
        {error && <p className="error banner">{error}</p>}
        {page === "users" && users && servers && <UsersPage users={users} servers={servers} address={address} guard={guard} reload={reload} />}
        {page === "servers" && servers && <ServersPage servers={servers} guard={guard} reload={reload} />}
        {page === "settings" && settings && <SettingsPage settings={settings} guard={guard} onSaved={setSettings} />}
      </main>
    </div>
  );
}

type Guard = (f: () => Promise<unknown>) => Promise<void>;

function Head({ title, about, action }: { title: string; about?: string; action?: React.ReactNode }) {
  return (
    <header className="page-head">
      <div>
        <h1>{title}</h1>
        {about && <p className="muted">{about}</p>}
      </div>
      {action}
    </header>
  );
}

function Empty({ title, text, action }: { title: string; text: string; action?: React.ReactNode }) {
  return (
    <div className="empty">
      <h2>{title}</h2>
      <p className="muted">{text}</p>
      {action}
    </div>
  );
}

function expiryText(u: User): { text: string; tone: "" | "warn" | "off" } {
  if (!u.enabled) return { text: "Turned off", tone: "off" };
  const d = daysLeft(u.expire);
  if (d === null) return { text: "No end", tone: "" };
  if (d <= 0) return { text: "Expired", tone: "off" };
  return { text: d === 1 ? "1 day left" : `${d} days left`, tone: d <= 3 ? "warn" : "" };
}

function UsersPage({ users, servers, address, guard, reload }: { users: User[]; servers: Server[]; address: string; guard: Guard; reload: () => Promise<void> }) {
  const [editing, setEditing] = useState<User | "new" | null>(null);
  const [sharing, setSharing] = useState<{ username: string; password?: string } | null>(null);
  const [removing, setRemoving] = useState<User | null>(null);
  const [query, setQuery] = useState("");
  const shown = users.filter((u) => `${u.username} ${u.note}`.toLowerCase().includes(query.trim().toLowerCase()));
  const add = (
    <button className="ghost" onClick={() => setEditing("new")} disabled={servers.length === 0}>
      <Plus size={16} strokeWidth={1.5} /> Add
    </button>
  );

  return (
    <>
      <Head title="Users" about="People who sign in to Leonida with an account you made" action={users.length > 0 ? add : undefined} />
      {users.length === 0 ? (
        servers.length === 0 ? (
          <Empty title="Add a server first" text="Users get servers from this panel, so start in Servers." />
        ) : (
          <Empty title="No users yet" text="Make an account, choose its servers, then share the sign-in link." action={add} />
        )
      ) : (
        <>
          {users.length > 6 && <input className="field search" placeholder="Search" aria-label="Search users" value={query} onChange={(e) => setQuery(e.target.value)} />}
          <ul className="list">
            {shown.map((u) => {
              const ex = expiryText(u);
              return (
                <li key={u.id} className="row-wrap">
                  <button className="row" onClick={() => setEditing(u)}>
                    <span className={`dot ${ex.tone}`} aria-hidden="true" />
                    <span className="row-name">
                      <bdi>{u.username}</bdi>
                      {u.note && <small>{u.note}</small>}
                    </span>
                    <span className="row-meta">{u.servers.length === 1 ? "1 server" : `${u.servers.length} servers`}</span>
                    <span className={`row-meta wide ${ex.tone}`}>{ex.text}</span>
                  </button>
                  <button className="icon-btn" aria-label={`Share sign-in for ${u.username}`} title="Share sign-in" onClick={() => setSharing({ username: u.username })}>
                    <Share2 size={16} strokeWidth={1.5} />
                  </button>
                </li>
              );
            })}
          </ul>
          {shown.length === 0 && <p className="muted pad">No one matches</p>}
        </>
      )}
      {editing && (
        <UserDialog
          user={editing === "new" ? null : editing}
          servers={servers}
          onClose={() => setEditing(null)}
          onRemove={(u) => {
            setEditing(null);
            setRemoving(u);
          }}
          onSave={async (input, id) => {
            await guard(() => (id === undefined ? api.addUser(input) : api.updateUser(id, input)));
            await reload();
            setEditing(null);
            if (input.password) setSharing({ username: input.username, password: input.password });
          }}
        />
      )}
      {sharing && <ShareDialog address={address} {...sharing} onClose={() => setSharing(null)} />}
      {removing && (
        <Confirm
          title={`Remove ${removing.username}?`}
          text="They're signed out of Leonida and lose their servers"
          action="Remove"
          onCancel={() => setRemoving(null)}
          onConfirm={async () => {
            await guard(() => api.removeUser(removing.id)).catch(() => {});
            setRemoving(null);
            await reload();
          }}
        />
      )}
    </>
  );
}

function ServersPage({ servers, guard, reload }: { servers: Server[]; guard: Guard; reload: () => Promise<void> }) {
  const [editing, setEditing] = useState<Server | "new" | null>(null);
  const [removing, setRemoving] = useState<Server | null>(null);
  const add = (
    <button className="ghost" onClick={() => setEditing("new")}>
      <Plus size={16} strokeWidth={1.5} /> Add
    </button>
  );
  return (
    <>
      <Head title="Servers" about="Share links and OpenVPN profiles that you hand out to users" action={servers.length > 0 ? add : undefined} />
      {servers.length === 0 ? (
        <Empty title="No servers yet" text="Paste a vless://, vmess://, trojan:// or ss:// link, or an OpenVPN profile." action={add} />
      ) : (
        <ul className="list">
          {servers.map((s) => (
            <li key={s.id} className="row-wrap">
              <button className="row" onClick={() => setEditing(s)}>
                <span className="row-name"><bdi>{s.name}</bdi></span>
                <span className="row-meta">{protocolOf(s.config)}</span>
                <span className="row-meta wide">{s.users === 1 ? "1 user" : `${s.users} users`}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {editing && (
        <ServerDialog
          server={editing === "new" ? null : editing}
          onClose={() => setEditing(null)}
          onRemove={(s) => {
            setEditing(null);
            setRemoving(s);
          }}
          onSave={async (name, config, id) => {
            await guard(() => (id === undefined ? api.addServer(name, config) : api.updateServer(id, name, config)));
            await reload();
            setEditing(null);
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
            await guard(() => api.removeServer(removing.id)).catch(() => {});
            setRemoving(null);
            await reload();
          }}
        />
      )}
    </>
  );
}

function SettingsPage({ settings, guard, onSaved }: { settings: PanelSettings; guard: Guard; onSaved: (s: PanelSettings) => void }) {
  const [name, setName] = useState(settings.name);
  const [address, setAddress] = useState(settings.address);
  const [saved, setSaved] = useState(false);
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [changed, setChanged] = useState(false);
  const dirty = name !== settings.name || address !== settings.address;

  return (
    <>
      <Head title="Settings" />
      <form
        className="group"
        onSubmit={(e) => {
          e.preventDefault();
          void guard(async () => {
            onSaved(await api.saveSettings({ name, address }));
            setSaved(true);
          }).catch(() => {});
        }}
      >
        <h2>Panel</h2>
        <Field label="Name" hint="Users see it in Leonida as the name of their server list">
          <input className="field" value={name} onChange={(e) => (setName(e.target.value), setSaved(false))} />
        </Field>
        <Field label="Address" hint="Where users reach this panel, used in sign-in links">
          <input className="field" value={address} placeholder={window.location.origin} onChange={(e) => (setAddress(e.target.value), setSaved(false))} spellCheck={false} />
        </Field>
        {address.startsWith("http://") || (!address && window.location.protocol === "http:") ? (
          <p className="warn-text">Without https://, passwords cross the network unencrypted. The docs show how to add it.</p>
        ) : null}
        <div className="actions">
          {saved && !dirty && <span className="muted"><Check size={14} strokeWidth={2} /> Saved</span>}
          <button className="primary" disabled={!dirty}>Save</button>
        </div>
      </form>
      <form
        className="group"
        onSubmit={(e) => {
          e.preventDefault();
          void guard(async () => {
            await api.changePassword(current, next);
            setCurrent("");
            setNext("");
            setChanged(true);
          }).catch(() => {});
        }}
      >
        <h2>Your password</h2>
        <Field label="Current password">
          <input className="field" type="password" value={current} onChange={(e) => (setCurrent(e.target.value), setChanged(false))} autoComplete="current-password" />
        </Field>
        <Field label="New password" hint="At least 8 characters. Signs you out everywhere else">
          <input className="field" type="password" value={next} onChange={(e) => (setNext(e.target.value), setChanged(false))} autoComplete="new-password" />
        </Field>
        <div className="actions">
          {changed && <span className="muted"><Check size={14} strokeWidth={2} /> Changed</span>}
          <button className="primary" disabled={!current || next.length < 8}>Change password</button>
        </div>
      </form>
    </>
  );
}

// Dialogs

function Dialog({ title, onClose, children, wide }: { title: string; onClose: () => void; children: React.ReactNode; wide?: boolean }) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onClose]);
  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className={`dialog ${wide ? "wide" : ""}`} role="dialog" aria-modal="true" aria-label={title}>
        <header className="dialog-head">
          <h2>{title}</h2>
          <button className="icon-btn" aria-label="Close" onClick={onClose}>
            <X size={16} strokeWidth={1.5} />
          </button>
        </header>
        {children}
      </div>
    </div>
  );
}

function Confirm({ title, text, action, onCancel, onConfirm }: { title: string; text: string; action: string; onCancel: () => void; onConfirm: () => void }) {
  return (
    <Dialog title={title} onClose={onCancel}>
      <p className="muted">{text}</p>
      <div className="actions">
        <button className="ghost" onClick={onCancel} autoFocus>Cancel</button>
        <button className="primary danger" onClick={onConfirm}>{action}</button>
      </div>
    </Dialog>
  );
}

const toDate = (expire: number | null) => (expire ? new Date(expire * 1000).toISOString().slice(0, 10) : "");
const fromDate = (v: string) => (v ? Math.floor(new Date(`${v}T23:59:59`).getTime() / 1000) : null);

function UserDialog({
  user,
  servers,
  onClose,
  onSave,
  onRemove,
}: {
  user: User | null;
  servers: Server[];
  onClose: () => void;
  onSave: (u: UserInput, id?: number) => Promise<void>;
  onRemove: (u: User) => void;
}) {
  const [username, setUsername] = useState(user?.username ?? "");
  const [password, setPassword] = useState(user ? "" : randomPassword());
  const [note, setNote] = useState(user?.note ?? "");
  const [enabled, setEnabled] = useState(user?.enabled ?? true);
  const [ends, setEnds] = useState(toDate(user?.expire ?? null));
  const [chosen, setChosen] = useState<Set<number>>(new Set(user ? user.servers : servers.map((s) => s.id)));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const toggle = (id: number) =>
    setChosen((c) => {
      const n = new Set(c);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });

  return (
    <Dialog title={user ? `Edit ${user.username}` : "New user"} onClose={onClose} wide>
      <form
        className="form"
        onSubmit={async (e) => {
          e.preventDefault();
          setBusy(true);
          setError(null);
          try {
            await onSave({ username: username.trim(), password: password || undefined, note: note.trim(), enabled, expire: fromDate(ends), servers: [...chosen] }, user?.id);
          } catch (err) {
            setError(errorText(err));
            setBusy(false);
          }
        }}
      >
        <div className="two">
          <Field label="Username">
            <input className="field" value={username} onChange={(e) => setUsername(e.target.value)} autoFocus={!user} spellCheck={false} autoComplete="off" />
          </Field>
          <Field label={user ? "New password" : "Password"} hint={user ? "Leave empty to keep it" : undefined}>
            <span className="with-button">
              <input className="field mono" value={password} onChange={(e) => setPassword(e.target.value)} spellCheck={false} autoComplete="off" placeholder={user ? "Unchanged" : ""} />
              <button type="button" className="icon-btn" aria-label="Make a new password" title="Make a new password" onClick={() => setPassword(randomPassword())}>
                <RefreshCw size={16} strokeWidth={1.5} />
              </button>
            </span>
          </Field>
        </div>
        <div className="two">
          <Field label="Note" hint="Only you see it">
            <input className="field" value={note} onChange={(e) => setNote(e.target.value)} />
          </Field>
          <Field label="Ends on" hint="Leave empty for no end">
            <input className="field" type="date" value={ends} onChange={(e) => setEnds(e.target.value)} />
          </Field>
        </div>
        <label className="switch-row">
          <span>
            Account on
            <small>Turned off, they can't sign in or refresh</small>
          </span>
          <input type="checkbox" role="switch" className="switch" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />
        </label>
        <fieldset className="servers">
          <legend>
            Servers <small>{chosen.size} of {servers.length}</small>
          </legend>
          <ul className="list check-list">
            {servers.map((s) => (
              <li key={s.id}>
                <label className={`row check ${chosen.has(s.id) ? "selected" : ""}`}>
                  <input type="checkbox" checked={chosen.has(s.id)} onChange={() => toggle(s.id)} />
                  <span className="row-name"><bdi>{s.name}</bdi></span>
                  <span className="row-meta">{protocolOf(s.config)}</span>
                </label>
              </li>
            ))}
          </ul>
        </fieldset>
        {error && <p className="error">{error}</p>}
        <div className="actions">
          {user && (
            <button type="button" className="ghost danger-text push" onClick={() => onRemove(user)}>
              Remove user
            </button>
          )}
          <button type="button" className="ghost" onClick={onClose}>Cancel</button>
          <button className="primary" disabled={busy || !username.trim() || (!user && password.length < 8)}>
            {user ? "Save" : "Add user"}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

function ServerDialog({ server, onClose, onSave, onRemove }: { server: Server | null; onClose: () => void; onSave: (name: string, config: string, id?: number) => Promise<void>; onRemove: (s: Server) => void }) {
  const [name, setName] = useState(server?.name ?? "");
  const [config, setConfig] = useState(server?.config ?? "");
  const [named, setNamed] = useState(!!server);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <Dialog title={server ? `Edit ${server.name}` : "New server"} onClose={onClose} wide>
      <form
        className="form"
        onSubmit={async (e) => {
          e.preventDefault();
          setBusy(true);
          setError(null);
          try {
            await onSave(name.trim(), config.trim(), server?.id);
          } catch (err) {
            setError(errorText(err));
            setBusy(false);
          }
        }}
      >
        <Field label="Link or OpenVPN profile">
          <textarea
            className="field mono"
            rows={8}
            value={config}
            autoFocus={!server}
            spellCheck={false}
            placeholder="vless://… or the text of a .ovpn file"
            onChange={(e) => {
              setConfig(e.target.value);
              if (!named) setName(nameFromConfig(e.target.value));
            }}
          />
        </Field>
        <Field label="Name" hint="What users see in their list">
          <input className="field" value={name} onChange={(e) => (setName(e.target.value), setNamed(true))} />
        </Field>
        {error && <p className="error">{error}</p>}
        <div className="actions">
          {server && (
            <button type="button" className="ghost danger-text push" onClick={() => onRemove(server)}>
              Remove server
            </button>
          )}
          <button type="button" className="ghost" onClick={onClose}>Cancel</button>
          <button className="primary" disabled={busy || !name.trim() || !config.trim()}>
            {server ? "Save" : "Add server"}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

function CopyButton({ text, label }: { text: string; label: string }) {
  const [done, setDone] = useState(false);
  return (
    <button
      type="button"
      className="ghost"
      onClick={() => {
        void navigator.clipboard.writeText(text).then(() => {
          setDone(true);
          setTimeout(() => setDone(false), 1500);
        });
      }}
    >
      {done ? <Check size={16} strokeWidth={1.5} /> : <Copy size={16} strokeWidth={1.5} />} {done ? "Copied" : label}
    </button>
  );
}

function ShareDialog({ address, username, password, onClose }: { address: string; username: string; password?: string; onClose: () => void }) {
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
    <Dialog title={`Share sign-in for ${username}`} onClose={onClose} wide>
      <div className="share">
        <div className="qr" aria-label="QR code of the sign-in link" role="img" dangerouslySetInnerHTML={{ __html: qr }} />
        <div className="share-text">
          <p className="muted">Opening this link starts Leonida with the panel and username filled in. They only type the password.</p>
          <code className="link">{link}</code>
          <dl className="facts">
            <div><dt>Panel</dt><dd>{address}</dd></div>
            <div><dt>Username</dt><dd>{username}</dd></div>
            {password && (
              <div>
                <dt><KeyRound size={14} strokeWidth={1.5} /> Password</dt>
                <dd className="mono">{password}</dd>
              </div>
            )}
          </dl>
          {password && <p className="warn-text">Copy the password now. The panel keeps only a hash of it, so it can't show it again.</p>}
          <div className="actions start">
            <CopyButton text={link} label="Copy link" />
            <CopyButton text={details} label={password ? "Copy all" : "Copy details"} />
          </div>
        </div>
      </div>
    </Dialog>
  );
}

export default Gate;
