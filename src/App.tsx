import { useEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, ChevronRight, ClipboardPaste, FileUp, Gauge, Link2, Power, RefreshCw, Trash2, X } from "lucide-react";
import { api, dataLeft, daysLeft, formatBytes, Ping, Profile, Status, Subscription } from "./api";
import Slider from "./Slider";
import { cleanName, hostOf, isInfoEntry, timeAgo } from "./names";
import TitleBar, { detectPlatform } from "./TitleBar";

function formatUptime(ms: number) {
  const s = Math.max(0, Math.floor(ms / 1000));
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(s / 3600))}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
}

const protocolLabel = (p: Profile) =>
  p.kind === "openvpn"
    ? "OpenVPN"
    : ({ vmess: "VMess", vless: "VLESS", trojan: "Trojan", ss: "Shadowsocks" }[p.protocol] ?? p.protocol);

/** undefined: not measured yet, null: timed out. */
type PingMap = Record<string, number | null | undefined>;

function PingValue({ ms, pending }: { ms: number | null | undefined; pending: boolean }) {
  if (ms === undefined) return <span className="ping muted">{pending ? "···" : ""}</span>;
  if (ms === null) return <span className="ping bad">Timeout</span>;
  return <span className={`ping ${ms < 300 ? "good" : ""}`}>{ms} ms</span>;
}

function Usage({ sub }: { sub: Subscription }) {
  const left = dataLeft(sub);
  const days = daysLeft(sub);
  const used = sub.total ? Math.min(1, ((sub.upload ?? 0) + (sub.download ?? 0)) / sub.total) : null;
  return (
    <div className="usage">
      <div className="stat">
        <span className="stat-value">{left === null ? "∞" : formatBytes(left)}</span>
        <span className="stat-label">{left === null ? "Unlimited data" : `left of ${formatBytes(sub.total!)}`}</span>
      </div>
      <div className="stat">
        <span className={`stat-value ${days !== null && days <= 3 ? "warn" : ""}`}>
          {days === null ? "∞" : days === 0 ? "Expired" : days}
        </span>
        <span className="stat-label">{days === null ? "No expiry" : days === 0 ? "" : days === 1 ? "day left" : "days left"}</span>
      </div>
      {used !== null && (
        <div className="usage-bar" aria-hidden="true">
          <div className={1 - used < 0.1 ? "low" : ""} style={{ width: `${(1 - used) * 100}%` }} />
        </div>
      )}
    </div>
  );
}

/** Providers often send a generic title; the host says more. */
const subTitle = (s: Subscription) => {
  const t = cleanName(s.name).text;
  return /^(subscription|sub|default)?$/i.test(t) ? hostOf(s.url) : t;
};

function Name({ raw }: { raw: string }) {
  const { country, text } = cleanName(raw);
  return (
    <span className="item-name">
      {country && <span className="cc">{country}</span>}
      <bdi>{text}</bdi>
    </span>
  );
}

type Sheet = null | "text" | "subscription";

export default function App() {
  const platform = useMemo(detectPlatform, []);
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [subs, setSubs] = useState<Subscription[]>([]);
  const [status, setStatus] = useState<Status>({ state: "disconnected" });
  const [selected, setSelected] = useState<string | null>(null);
  const [pings, setPings] = useState<PingMap>({});
  const [pinging, setPinging] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [sheet, setSheet] = useState<Sheet>(null);
  const [input, setInput] = useState("");
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [refreshing, setRefreshing] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(Date.now());
  const fileInput = useRef<HTMLInputElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const apply = (s: { profiles: Profile[]; subscriptions: Subscription[] }) => {
    setProfiles(s.profiles);
    setSubs(s.subscriptions);
    setSelected((cur) => (cur && s.profiles.some((p) => p.id === cur) ? cur : (s.profiles[0]?.id ?? null)));
  };

  const pingAll = async () => {
    setPinging(true);
    setPings({});
    try {
      const res: Ping[] = await api.pingAll();
      setPings(Object.fromEntries(res.map((p) => [p.id, p.ms])));
    } catch (e) {
      setError(String(e));
    } finally {
      setPinging(false);
    }
  };

  const refreshSub = async (id: string) => {
    setRefreshing((r) => ({ ...r, [id]: true }));
    try {
      apply(await api.refreshSubscription(id));
    } catch (e) {
      setError(String(e));
    } finally {
      setRefreshing((r) => ({ ...r, [id]: false }));
    }
  };

  // On open: load saved state, refresh subscriptions, then ping everything.
  useEffect(() => {
    (async () => {
      try {
        const [snap, st] = await Promise.all([api.getState(), api.status()]);
        apply(snap);
        setStatus(st);
        if (st.state === "connected") setSelected(st.profile_id);
        await Promise.allSettled(snap.subscriptions.map((s) => refreshSub(s.id)));
        await pingAll();
      } catch (e) {
        setError(String(e));
      }
    })();
  }, []);

  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), status.state === "connected" ? 1000 : 60_000);
    return () => clearInterval(t);
  }, [status.state]);

  useEffect(() => {
    if (!menuOpen) return;
    const close = (e: MouseEvent | KeyboardEvent) => {
      if (e instanceof KeyboardEvent ? e.key === "Escape" : !menuRef.current?.contains(e.target as Node))
        setMenuOpen(false);
    };
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", close);
    return () => {
      document.removeEventListener("mousedown", close);
      document.removeEventListener("keydown", close);
    };
  }, [menuOpen]);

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
  const currentSub = subs.find((s) => s.id === current?.subscription_id);

  const toggle = (on: boolean) =>
    run(async () => {
      if (!on) setStatus(await api.disconnect());
      else if (selected) setStatus(await api.connect(selected));
    });

  const importText = (text: string) =>
    run(async () => {
      const added = await api.importText(text);
      setProfiles((list) => [...list, ...added]);
      setSelected((cur) => cur ?? added[0]?.id ?? null);
      setInput("");
      setSheet(null);
      const res = await api.pingAll();
      setPings(Object.fromEntries(res.map((p) => [p.id, p.ms])));
    });

  const addSub = () =>
    run(async () => {
      apply(await api.addSubscription(input));
      setInput("");
      setSheet(null);
      await pingAll();
    });

  const onFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(e.target.files ?? []);
    e.target.value = "";
    for (const f of files) await importText(await f.text());
  };

  const choose = (what: "text" | "file" | "subscription") => {
    setMenuOpen(false);
    setError(null);
    if (what === "file") fileInput.current?.click();
    else {
      setInput("");
      setSheet(what);
    }
  };

  const removeProfile = (id: string) =>
    run(async () => {
      await api.removeProfile(id);
      setProfiles((list) => list.filter((p) => p.id !== id));
      if (selected === id) setSelected(null);
    });

  const removeSub = (id: string) => run(async () => apply(await api.removeSubscription(id)));

  const rows: [string, React.ReactNode][] = [
    ["Protocol", current ? protocolLabel(current) : "—"],
    ["Server", current?.host ?? "—"],
    ["Port", current?.port ?? "—"],
    ["Latency", current ? <PingValue ms={pings[current.id]} pending={pinging} /> : "—"],
    ["Session", connected ? formatUptime(now - status.since) : "—"],
  ];
  if (currentSub) {
    const left = dataLeft(currentSub);
    const days = daysLeft(currentSub, now);
    rows.push(["Data left", left === null ? "Unlimited" : formatBytes(left)]);
    rows.push(["Expires", days === null ? "Never" : days === 0 ? "Expired" : `${days} ${days === 1 ? "day" : "days"}`]);
  }

  const manual = profiles.filter((p) => !p.subscription_id);
  const groups: { sub: Subscription | null; items: Profile[] }[] = [
    ...(manual.length ? [{ sub: null, items: manual }] : []),
    ...subs.map((s) => ({ sub: s, items: profiles.filter((p) => p.subscription_id === s.id && !isInfoEntry(p)) })),
  ];

  const renderItem = (p: Profile) => (
    <li key={p.id}>
      <button
        className={`item ${current?.id === p.id ? "selected" : ""}`}
        disabled={connected}
        onClick={() => setSelected(p.id)}
      >
        <span className="item-main">
          <Name raw={p.name} />
          <span className="item-meta">
            {protocolLabel(p)}
            {p.host ? ` · ${p.host}${p.port ? `:${p.port}` : ""}` : ""}
          </span>
        </span>
        <PingValue ms={pings[p.id]} pending={pinging} />
      </button>
      {p.subscription_id ? (
        <span className="icon-spacer" aria-hidden="true" />
      ) : (
        <button className="icon-btn" aria-label={`Remove ${p.name}`} onClick={() => removeProfile(p.id)}>
          <X size={16} strokeWidth={1.5} />
        </button>
      )}
    </li>
  );

  return (
    <div className={`app ${platform}`}>
      <TitleBar platform={platform} />
      <div className="shell">
        <aside className="control">
          <div className="dial">
            <div key={connected ? "on" : "off"} className={`power ${connected ? "on" : ""}`} aria-hidden="true">
              <Power size={28} strokeWidth={1.5} />
            </div>
            <p className="dial-title">{current ? <bdi>{cleanName(current.name).text}</bdi> : "No profile selected"}</p>
            {currentSub && <p className="dial-sub">{subTitle(currentSub)}</p>}
          </div>

          <dl className="readout">
            {rows.map(([k, v]) => (
              <div className="row" key={k}>
                <dt>{k}</dt>
                <dd>{v}</dd>
              </div>
            ))}
          </dl>

          <div className="connect">
            {error && <p className="error connect-error">{error}</p>}
            <Slider
              on={connected}
              disabled={busy || (!connected && !selected)}
              label={
                busy && !connected
                  ? "Connecting"
                  : connected
                    ? "Slide to disconnect"
                    : selected
                      ? "Slide to connect"
                      : "Choose a profile"
              }
              onChange={toggle}
            />
            {connected && status.warning && <p className="note-warn">{status.warning}</p>}
            {connected && !status.warning && (
              <p className="note">System proxy set to 127.0.0.1:10809 · SOCKS 10808</p>
            )}
          </div>
        </aside>

        <main className="panel">
          <header className="panel-head">
            <h1>Profiles</h1>
            <span className="count">{profiles.length}</span>
            <button className="ghost" onClick={pingAll} disabled={pinging || profiles.length === 0}>
              <Gauge size={16} strokeWidth={1.5} /> {pinging ? "Testing" : "Test"}
            </button>
            <div className="menu-wrap" ref={menuRef}>
              <button className={`ghost ${menuOpen ? "active" : ""}`} onClick={() => setMenuOpen((v) => !v)}>
                Add <ChevronDown size={16} strokeWidth={1.5} className={`chev ${menuOpen ? "up" : ""}`} />
              </button>
              {menuOpen && (
                <div className="menu" role="menu">
                  <button role="menuitem" onClick={() => choose("subscription")}>
                    <Link2 size={16} strokeWidth={1.5} />
                    <span>
                      Subscription
                      <small>Link from your provider</small>
                    </span>
                  </button>
                  <button role="menuitem" onClick={() => choose("file")}>
                    <FileUp size={16} strokeWidth={1.5} />
                    <span>
                      File
                      <small>.ovpn, .txt or .conf</small>
                    </span>
                  </button>
                  <button role="menuitem" onClick={() => choose("text")}>
                    <ClipboardPaste size={16} strokeWidth={1.5} />
                    <span>
                      Paste
                      <small>Share links or config text</small>
                    </span>
                  </button>
                </div>
              )}
            </div>
            <input
              ref={fileInput}
              type="file"
              accept=".ovpn,.conf,.txt,.json"
              multiple
              hidden
              onChange={onFile}
            />
          </header>

          {sheet && (
            <div className="import" key={sheet}>
              {sheet === "text" ? (
                <textarea
                  value={input}
                  onChange={(e) => setInput(e.target.value)}
                  placeholder="vmess://, vless://, trojan://, ss:// links, one per line, or .ovpn contents"
                  rows={4}
                  autoFocus
                />
              ) : (
                <input
                  className="field"
                  value={input}
                  onChange={(e) => setInput(e.target.value)}
                  onKeyDown={(e) => e.key === "Enter" && input.trim() && addSub()}
                  placeholder="https://provider.example/sub/…"
                  autoFocus
                />
              )}
              <div className="import-actions">
                <button className="ghost" onClick={() => setSheet(null)}>
                  Cancel
                </button>
                <button
                  className="primary"
                  onClick={sheet === "text" ? () => importText(input) : addSub}
                  disabled={busy || !input.trim()}
                >
                  {sheet === "text" ? "Add profiles" : busy ? "Fetching" : "Add subscription"}
                </button>
              </div>
            </div>
          )}

          {profiles.length === 0 && !sheet && (
            <p className="empty">No profiles yet. Add a subscription, a file, or paste a link</p>
          )}

          {groups.map(({ sub, items }) => {
            const key = sub?.id ?? "manual";
            const open = !collapsed[key];
            const notes = sub ? profiles.filter((p) => p.subscription_id === sub.id && isInfoEntry(p)) : [];
            return (
              <section className="group" key={key}>
                <div className="group-head">
                  <button
                    className="group-toggle"
                    aria-expanded={open}
                    onClick={() => setCollapsed((c) => ({ ...c, [key]: open }))}
                  >
                    <ChevronRight size={16} strokeWidth={1.5} className={`chev-r ${open ? "open" : ""}`} />
                    <span className="group-name">
                      <bdi>{sub ? subTitle(sub) : "Added manually"}</bdi>
                      {sub && (
                        <small>
                          {subTitle(sub) === hostOf(sub.url) ? "" : `${hostOf(sub.url)} · `}updated{" "}
                          {timeAgo(sub.updated_at, now)}
                        </small>
                      )}
                    </span>
                    <span className="count">{items.length}</span>
                  </button>
                  {sub && (
                    <>
                      <button
                        className="icon-btn"
                        aria-label={`Refresh ${sub.name}`}
                        onClick={() => refreshSub(sub.id)}
                        disabled={refreshing[sub.id]}
                      >
                        <RefreshCw size={16} strokeWidth={1.5} className={refreshing[sub.id] ? "spin" : ""} />
                      </button>
                      <button className="icon-btn" aria-label={`Remove ${sub.name}`} onClick={() => removeSub(sub.id)}>
                        <Trash2 size={16} strokeWidth={1.5} />
                      </button>
                    </>
                  )}
                </div>
                {sub && <Usage sub={sub} />}
                {notes.length > 0 && (
                  <ul className="notes">
                    {notes.map((n) => (
                      <li key={n.id} dir="auto">
                        <bdi>{cleanName(n.name).text}</bdi>
                      </li>
                    ))}
                  </ul>
                )}
                {open && <ul className="list">{items.map(renderItem)}</ul>}
              </section>
            );
          })}

        </main>
      </div>
    </div>
  );
}
