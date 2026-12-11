import { useEffect, useRef, useState } from "react";
import { AppWindow, FolderOpen, Plus, X } from "lucide-react";
import { api, type AppRule, type Settings as Values, type TunnelMode } from "./api";
import type { Platform } from "./TitleBar";

const MODES: { mode: TunnelMode; name: string; about: string }[] = [
  { mode: "proxy", name: "Browsers", about: "And other apps that use the system proxy" },
  { mode: "all", name: "All apps", about: "Everything on this computer" },
  { mode: "only", name: "Only some apps", about: "Everything else connects without the tunnel" },
  { mode: "except", name: "All but some apps", about: "The ones you choose connect without the tunnel" },
];

const isIp = (s: string) => /^(\d{1,3}\.){3}\d{1,3}$/.test(s) && s.split(".").every((n) => Number(n) < 256);

function AppIcon({ app }: { app: AppRule }) {
  return (
    <span className="app-icon">
      {app.icon ? (
        <img src={`data:image/png;base64,${app.icon}`} width="20" height="20" alt="" />
      ) : (
        <AppWindow size={16} strokeWidth={1.5} />
      )}
    </span>
  );
}

interface Props {
  platform: Platform;
  /** Connected with other settings than these. */
  stale: boolean;
  busy: boolean;
  onChange: () => void;
  onReconnect: () => void;
  onClose: () => void;
}

export default function Settings({ platform, stale, busy, onChange, onReconnect, onClose }: Props) {
  const [values, setValues] = useState<Values | null>(null);
  const [adding, setAdding] = useState(false);
  const [installed, setInstalled] = useState<AppRule[] | null>(null);
  const [search, setSearch] = useState("");
  const [dns, setDns] = useState("");
  const [error, setError] = useState<string | null>(null);
  const file = useRef<HTMLInputElement>(null);

  useEffect(() => {
    api
      .getSettings()
      .then((s) => {
        setValues(s);
        setDns(s.dns.join(", "));
      })
      .catch((e) => setError(String(e)));
  }, []);

  const chooses = values?.mode === "only" || values?.mode === "except";

  // Takes a few seconds, so start before it's asked for.
  useEffect(() => {
    if (chooses && !installed) api.listApps().then(setInstalled, () => setInstalled([]));
  }, [chooses]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onClose]);

  if (!values) return <main className="panel">{error && <p className="error settings-error">{error}</p>}</main>;

  const change = (part: Partial<Values>) => {
    const next = { ...values, ...part };
    setValues(next);
    setError(null);
    api.setSettings(next).then(onChange, (e) => setError(String(e)));
  };

  const chosen = new Set(values.apps.map((a) => a.id));
  const add = (apps: AppRule[]) => change({ apps: [...values.apps, ...apps.filter((a) => !chosen.has(a.id))] });

  const saveDns = () => {
    const list = dns.split(/[\s,]+/).filter(Boolean);
    if (list.join() === values.dns.join()) return setDns(values.dns.join(", "));
    if (!list.length || !list.every(isIp)) return setError("DNS servers are IP addresses, like 1.1.1.1");
    setDns(list.join(", "));
    change({ dns: list });
  };

  const query = search.trim().toLowerCase();
  const matches = installed?.filter((a) => !chosen.has(a.id) && `${a.name} ${a.id}`.toLowerCase().includes(query));

  return (
    <main className="panel settings">
      <header className="panel-head">
        <h1>Settings</h1>
        <button className="icon-btn" aria-label="Close settings" onClick={onClose}>
          <X size={16} strokeWidth={1.5} />
        </button>
      </header>
      {stale && (
        <div className="stale">
          <span>Reconnect to use your changes</span>
          <button className="ghost" onClick={onReconnect} disabled={busy}>
            Reconnect
          </button>
        </div>
      )}
      <div className="scroll" tabIndex={-1}>
        {error && <p className="error settings-error">{error}</p>}

        <section className="group">
          <div className="group-head">
            <div className="group-name">
              <h2 id="tunnel-title">What goes through the tunnel</h2>
              <small>For V2Ray. An OpenVPN profile decides this itself</small>
            </div>
          </div>
          <div className="list" role="radiogroup" aria-labelledby="tunnel-title">
            {MODES.map(({ mode, name, about }) => (
              <label className={`item choice ${values.mode === mode ? "selected" : ""}`} key={mode}>
                <input type="radio" name="mode" checked={values.mode === mode} onChange={() => change({ mode })} />
                <span className="choice-text">
                  {name}
                  <small>{about}</small>
                </span>
              </label>
            ))}
          </div>
          {values.mode !== "proxy" && (
            <p className="hint">Needs admin permission, once each time you open Leonida</p>
          )}
        </section>

        {chooses && (
          <section className="group">
            <div className="group-head">
              <div className="group-name">
                <h2>{values.mode === "only" ? "Tunneled apps" : "Apps outside the tunnel"}</h2>
              </div>
              <button className={`ghost ${adding ? "active" : ""}`} aria-expanded={adding} onClick={() => setAdding((v) => !v)}>
                {adding ? (
                  "Done"
                ) : (
                  <>
                    <Plus size={16} strokeWidth={1.5} /> Add
                  </>
                )}
              </button>
            </div>
            {values.apps.length > 0 ? (
              <ul className="list">
                {values.apps.map((a) => (
                  <li className="item app-row" key={a.id}>
                    <AppIcon app={a} />
                    <bdi className="item-name">{a.name}</bdi>
                    <button
                      className="icon-btn"
                      aria-label={`Remove ${a.name}`}
                      onClick={() => change({ apps: values.apps.filter((x) => x.id !== a.id) })}
                    >
                      <X size={16} strokeWidth={1.5} />
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              !adding && <p className="hint">No apps yet</p>
            )}
            {adding && (
              <div className="picker">
                <div className="picker-head">
                  <input
                    className="field"
                    placeholder="Search"
                    aria-label="Search apps"
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    spellCheck={false}
                    autoFocus
                  />
                  {platform !== "macos" && (
                    <button className="ghost" onClick={() => file.current?.click()}>
                      <FolderOpen size={16} strokeWidth={1.5} /> Browse
                    </button>
                  )}
                  <input
                    ref={file}
                    type="file"
                    accept={platform === "windows" ? ".exe" : undefined}
                    multiple
                    hidden
                    onChange={(e) => {
                      // Apps are recognized by file name, so that's all we need.
                      const names = Array.from(e.target.files ?? []).map((f) => f.name.replace(/\.exe$/i, ""));
                      e.target.value = "";
                      add(names.map((n) => ({ id: n, name: n, icon: null })));
                    }}
                  />
                </div>
                <ul className="list picker-list" aria-busy={!matches}>
                  {matches
                    ? matches.map((a) => (
                        <li key={a.id}>
                          <button className="item" onClick={() => add([a])}>
                            <AppIcon app={a} />
                            <bdi className="item-name">{a.name}</bdi>
                            <Plus size={16} strokeWidth={1.5} className="add" />
                          </button>
                        </li>
                      ))
                    : [0, 1, 2, 3].map((i) => (
                        <li className="item" key={i}>
                          <span className="ping skeleton" />
                        </li>
                      ))}
                  {matches?.length === 0 && <li className="hint">No apps found</li>}
                </ul>
              </div>
            )}
          </section>
        )}

        {values.mode !== "proxy" && platform === "windows" && (
          <section className="group">
            <div className="group-head">
              <div className="group-name">
                <h2 id="dns-title">DNS servers</h2>
                <small>All apps use these while connected</small>
              </div>
            </div>
            <div className="settings-field">
              <input
                className="field"
                aria-labelledby="dns-title"
                value={dns}
                onChange={(e) => setDns(e.target.value)}
                onBlur={saveDns}
                onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
                spellCheck={false}
              />
            </div>
          </section>
        )}
      </div>
    </main>
  );
}
