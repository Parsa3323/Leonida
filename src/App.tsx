import { useEffect, useState } from "react";
import { api, Profile, Status } from "./api";

function formatUptime(ms: number) {
  const s = Math.max(0, Math.floor(ms / 1000));
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(s / 3600))}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
}

export default function App() {
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [status, setStatus] = useState<Status>({ state: "disconnected" });
  const [selected, setSelected] = useState<string | null>(null);
  const [importText, setImportText] = useState("");
  const [showImport, setShowImport] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(Date.now());

  useEffect(() => {
    Promise.all([api.listProfiles(), api.status()])
      .then(([p, s]) => {
        setProfiles(p);
        setStatus(s);
        setSelected(s.state === "connected" ? s.profile_id : (p[0]?.id ?? null));
      })
      .catch((e) => setError(String(e)));
  }, []);

  useEffect(() => {
    if (status.state !== "connected") return;
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [status.state]);

  async function run<T>(fn: () => Promise<T>) {
    setBusy(true);
    setError(null);
    try {
      return await fn();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const connected = status.state === "connected";
  const active = connected ? profiles.find((p) => p.id === status.profile_id) : undefined;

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
      setShowImport(false);
    });

  const remove = (id: string) =>
    run(async () => {
      await api.removeProfile(id);
      setProfiles((list) => list.filter((p) => p.id !== id));
      if (selected === id) setSelected(null);
    });

  return (
    <main className="app">
      <header className="top">
        <h1>Leonida</h1>
        <span className={`pill ${connected ? "on" : ""}`}>
          {connected ? "Connected" : "Disconnected"}
        </span>
      </header>

      <section className="hero">
        <button
          className={`power ${connected ? "on" : ""}`}
          onClick={toggle}
          disabled={busy || (!connected && !selected)}
          aria-label={connected ? "Disconnect" : "Connect"}
        >
          <svg viewBox="0 0 24 24" width="44" height="44" aria-hidden="true">
            <path d="M12 3v9" />
            <path d="M6.3 6.3a8 8 0 1 0 11.4 0" />
          </svg>
        </button>
        <p className="hero-title">{connected ? active?.name ?? "Connected" : "Not connected"}</p>
        <p className="hero-sub">
          {connected
            ? formatUptime(now - status.since)
            : selected
              ? "Tap to connect"
              : "Import a profile to get started"}
        </p>
      </section>

      <section className="profiles">
        <div className="section-head">
          <h2>Profiles</h2>
          <button className="link" onClick={() => setShowImport((v) => !v)}>
            {showImport ? "Cancel" : "Import"}
          </button>
        </div>

        {showImport && (
          <div className="import">
            <textarea
              value={importText}
              onChange={(e) => setImportText(e.target.value)}
              placeholder="Paste a vmess://, vless://, trojan:// or ss:// link, or the contents of an .ovpn file"
              rows={4}
            />
            <button className="primary" onClick={doImport} disabled={busy || !importText.trim()}>
              Add profile
            </button>
          </div>
        )}

        {profiles.length === 0 && !showImport && <p className="empty">No profiles yet.</p>}

        <ul>
          {profiles.map((p) => (
            <li
              key={p.id}
              className={selected === p.id ? "selected" : ""}
              onClick={() => !connected && setSelected(p.id)}
            >
              <span className={`badge ${p.kind}`}>{p.kind === "v2ray" ? p.protocol : "ovpn"}</span>
              <span className="meta">
                <span className="name">{p.name}</span>
                {p.server && <span className="server">{p.server}</span>}
              </span>
              <button
                className="remove"
                aria-label={`Remove ${p.name}`}
                onClick={(e) => {
                  e.stopPropagation();
                  remove(p.id);
                }}
              >
                ×
              </button>
            </li>
          ))}
        </ul>
      </section>

      {error && <p className="error">{error}</p>}
    </main>
  );
}
