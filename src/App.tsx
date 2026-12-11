import { useEffect, useState } from "react";
import { ArrowLeft, ArrowRight, Plus, Power, X } from "lucide-react";
import { api, Profile, Status } from "./api";

function formatUptime(ms: number) {
  const s = Math.max(0, Math.floor(ms / 1000));
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(s / 3600))}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
}

function splitServer(server: string | null): [string, string] {
  if (!server) return ["—", "—"];
  const i = server.lastIndexOf(":");
  return i > 0 ? [server.slice(0, i), server.slice(i + 1)] : [server, "—"];
}

const protocolLabel = (p: Profile) =>
  p.kind === "openvpn"
    ? "OpenVPN"
    : ({ vmess: "VMess", vless: "VLESS", trojan: "Trojan", ss: "Shadowsocks" }[p.protocol] ?? p.protocol);

export default function App() {
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [status, setStatus] = useState<Status>({ state: "disconnected" });
  const [selected, setSelected] = useState<string | null>(null);
  const [view, setView] = useState<"info" | "profiles">("info");
  const [importing, setImporting] = useState(false);
  const [importText, setImportText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(Date.now());

  useEffect(() => {
    Promise.all([api.listProfiles(), api.status()])
      .then(([p, s]) => {
        setProfiles(p);
        setStatus(s);
        setSelected(s.state === "connected" ? s.profile_id : (p[0]?.id ?? null));
        if (p.length === 0) setView("profiles");
      })
      .catch((e) => setError(String(e)));
  }, []);

  useEffect(() => {
    if (status.state !== "connected") return;
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [status.state]);

  async function run(fn: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const connected = status.state === "connected";
  const current = profiles.find((p) => p.id === (connected ? status.profile_id : selected));
  const [host, port] = splitServer(current?.server ?? null);

  const toggle = () =>
    run(async () => {
      if (connected) setStatus(await api.disconnect());
      else if (selected) setStatus(await api.connect(selected));
    });

  const doImport = () =>
    run(async () => {
      const p = await api.importProfile(importText);
      setProfiles((list) => [...list, p]);
      setSelected(p.id);
      setImportText("");
      setImporting(false);
    });

  const remove = (id: string) =>
    run(async () => {
      await api.removeProfile(id);
      setProfiles((list) => list.filter((p) => p.id !== id));
      if (selected === id) setSelected(null);
    });

  const rows: [string, string][] = [
    ["Profile", current?.name ?? "—"],
    ["Protocol", current ? protocolLabel(current) : "—"],
    ["Server", host],
    ["Port", port],
    ["Core", current ? (current.kind === "openvpn" ? "OpenVPN" : "Xray") : "—"],
    ["Session", connected ? formatUptime(now - status.since) : "—"],
    ["Received", "—"],
    ["Sent", "—"],
  ];

  return (
    <div className="shell">
      <aside className="control">
        <div className="brand">Leonida</div>

        <div className="dial">
          <button
            className={`power ${connected ? "on" : ""}`}
            onClick={toggle}
            disabled={busy || (!connected && !selected)}
            aria-label={connected ? "Disconnect" : "Connect"}
          >
            <Power size={40} strokeWidth={1.5} />
          </button>
          <p className="dial-title">{connected ? "Connected" : "Not connected"}</p>
          <p className="dial-sub">
            {connected
              ? formatUptime(now - status.since)
              : selected
                ? "Press to connect"
                : "Add a profile first"}
          </p>
        </div>

        <button
          className="current"
          onClick={() => setView(view === "profiles" ? "info" : "profiles")}
          aria-label="Choose profile"
        >
          <span className="current-text">
            <span className="current-name">{current?.name ?? "No profile"}</span>
            <span className="current-meta">{current ? protocolLabel(current) : "Choose or import one"}</span>
          </span>
          <span className="current-go">
            <ArrowRight size={16} strokeWidth={1.5} />
          </span>
        </button>
      </aside>

      <main className="panel">
        {view === "info" ? (
          <>
            <header className="panel-head">
              <h1>Connection</h1>
              <span className={`state ${connected ? "on" : ""}`}>
                <span className="dot" />
                {connected ? "Live" : "Idle"}
              </span>
            </header>
            <dl className="readout">
              {rows.map(([k, v]) => (
                <div className="row" key={k}>
                  <dt>{k}</dt>
                  <dd>{v}</dd>
                </div>
              ))}
            </dl>
          </>
        ) : (
          <>
            <header className="panel-head">
              <button className="icon-btn" onClick={() => setView("info")} aria-label="Back">
                <ArrowLeft size={16} strokeWidth={1.5} />
              </button>
              <h1>Profiles</h1>
              <span className="count">{profiles.length}</span>
              <button className="ghost" onClick={() => setImporting((v) => !v)}>
                {importing ? (
                  "Cancel"
                ) : (
                  <>
                    <Plus size={16} strokeWidth={1.5} /> Import
                  </>
                )}
              </button>
            </header>

            {importing && (
              <div className="import">
                <textarea
                  value={importText}
                  onChange={(e) => setImportText(e.target.value)}
                  placeholder="vmess://, vless://, trojan://, ss:// link or .ovpn contents"
                  rows={4}
                  autoFocus
                />
                <button className="primary" onClick={doImport} disabled={busy || !importText.trim()}>
                  Add profile
                </button>
              </div>
            )}

            {profiles.length === 0 && !importing && (
              <p className="empty">No profiles yet. Import a share link or an .ovpn file</p>
            )}

            <ul className="list">
              {profiles.map((p) => (
                <li key={p.id}>
                  <button
                    className={`item ${current?.id === p.id ? "selected" : ""}`}
                    disabled={connected}
                    onClick={() => {
                      setSelected(p.id);
                      setView("info");
                    }}
                  >
                    <span className="item-name">{p.name}</span>
                    <span className="item-meta">
                      {protocolLabel(p)}
                      {p.server ? ` · ${p.server}` : ""}
                    </span>
                  </button>
                  <button className="icon-btn" aria-label={`Remove ${p.name}`} onClick={() => remove(p.id)}>
                    <X size={16} strokeWidth={1.5} />
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}
        {error && <p className="error">{error}</p>}
      </main>
    </div>
  );
}
