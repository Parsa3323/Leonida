import { DeviceCard, PhoneCard } from "./PhoneCard";
import { brief } from "./brief";
import { arrive, makeRoom } from "./arrive";
import PhoneHome from "./PhoneHome";
import { together } from "./together";
import { usePullToRefresh, PullIndicator } from "./PullToRefresh";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useTransition } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown, CircleUserRound, MonitorSmartphone, ClipboardPaste, EllipsisVertical, FileUp, Gauge, Image as Picture, Link2, List, LogIn, Terminal, Waypoints, LogOut, Plus, QrCode, RefreshCw, Settings2, Shield, ShieldAlert, Trash2 } from "lucide-react";
import { checkPermissions, requestPermissions } from "@tauri-apps/plugin-barcode-scanner";
import { listen } from "@tauri-apps/api/event";
import LoginDialog from "./LoginDialog";
import AccountDialog from "./AccountDialog";
import SshDialog from "./SshDialog";
import ChainDialog from "./ChainDialog";
import PanelDialog, { readLink, type PanelSignIn } from "./PanelDialog";
import { type ModelState, api, Credentials, dataLeft, daysLeft, formatBytes, isLoginRequest, LoginRequest, NearbyDevice, NearbyPhone, Profile, type SafetyReport, Settings as Values, Status, Subscription } from "./api";
import { readText } from "@tauri-apps/plugin-clipboard-manager";
import ConfirmDialog from "./ConfirmDialog";
import Safety, { verdict } from "./Safety";
import { useModel } from "./model";
import LeoShare, { onLeoShare, type LeoNews, type Shared } from "./LeoShare";
import ShareDialog from "./ShareDialog";
import ContextMenu, { MenuItem } from "./ContextMenu";
import { ExportDialog, OpenDialog } from "./VaultDialogs";
import Flag from "./Flag";
import { LeoOrbit } from "./Leo";
import Tooltip from "./Tooltip";
import Settings from "./Settings";
import Slider from "./Slider";
import CriticalUpdate from "./CriticalUpdate";
import PanelAsks from "./PanelAsks";
import { useUpdate } from "./UpdateButton";
import { cleanName, hostOf, isInfoEntry, timeAgo } from "./names";
import TitleBar, { detectPlatform, type Platform } from "./TitleBar";
import { shake, step, success, toggled } from "./haptics";
import { useSwipePages } from "./swipePages";


/** Counts by itself, so the rest of the page isn't gone through every second. */
function Uptime({ since }: { since: number }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    // Not while nobody sees it, which on a phone would use the battery.
    const look = () => document.visibilityState === "visible" && setNow(Date.now());
    look();
    const t = setInterval(look, 1000);
    document.addEventListener("visibilitychange", look);
    return () => {
      clearInterval(t);
      document.removeEventListener("visibilitychange", look);
    };
  }, [since]);
  return formatUptime(now - since);
}

function formatUptime(ms: number) {
  const s = Math.max(0, Math.floor(ms / 1000));
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(s / 3600))}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
}

const protocolLabel = (p: Profile) =>
  p.kind === "openvpn"
    ? "OpenVPN"
    : ({ vmess: "VMess", vless: "VLESS", trojan: "Trojan", ss: "Shadowsocks", wireguard: "WireGuard", smart: "Leoray", hysteria2: "Hysteria2", socks: "SOCKS", http: "HTTP", ssh: "SSH", chain: "Chain", newer: "Needs update" }[p.protocol] ?? p.protocol);

/** A `.leonida` file's bytes as base64, or null for any other file. */
async function protectedFile(f: File): Promise<string | null> {
  if ((await f.slice(0, 8).text()) !== "LEONIDA\0") return null;
  // More than vault.rs takes, so no need to read it all.
  if (f.size > 9 * 1024 * 1024) return btoa("LEONIDA\0");
  const bytes = new Uint8Array(await f.arrayBuffer());
  let out = "";
  for (let i = 0; i < bytes.length; i += 0x8000) out += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(out);
}

/** Settings that can change on the connection in use. */
const LIVE = new Set<string>(["mode", "apps", "system_proxy", "bypass", "live_changes"]);

/** undefined: not measured yet, null: timed out. */
type PingMap = Record<string, number | null | undefined>;

function PingValue({ ms, pending }: { ms: number | null | undefined; pending: boolean }) {
  if (ms === undefined)
    return pending ? <span className="ping skeleton" role="status" aria-label="Testing" /> : <span className="ping" />;
  if (ms === null) return <span className="ping bad">Timeout</span>;
  return <span className={`ping ${ms < 300 ? "good" : ""}`}>{ms} ms</span>;
}

function Usage({ sub }: { sub: Subscription }) {
  const left = dataLeft(sub);
  const days = daysLeft(sub);
  const used = sub.total ? Math.min(1, ((sub.upload ?? 0) + (sub.download ?? 0)) / sub.total) : null;
  return (
    <div className="usage">
      <span>
        {left === null ? "Unlimited data" : <><b>{formatBytes(left)}</b> left of {formatBytes(sub.total!)}</>}
      </span>
      <span className={days !== null && days <= 3 ? "warn" : ""}>
        {days === null ? "No expiry" : days === 0 ? "Expired" : <><b>{days}</b> {days === 1 ? "day" : "days"} left</>}
      </span>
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

type Sheet = null | "text" | "subscription";

/** What was saved, loaded before the first frame. */
export interface Initial {
  state: { profiles: Profile[]; subscriptions: Subscription[] };
  status: Status;
  settings: Values;
}

/** What a connection would cover. */
function coverage(s: Values, kind: Profile["kind"], platform: Platform) {
  const n = s.apps.length;
  const apps = n === 1 ? "1 app" : `${n} apps`;
  // A phone has no system proxy, so that choice takes every app there.
  if (platform === "android" && s.mode === "proxy") return "All apps";
  if (kind === "openvpn" && (s.ovpn_routes || (platform === "macos" && s.mode !== "all"))) return "Set by the profile";
  return { proxy: "Browsers", all: "All apps", only: n ? apps : "No apps", except: n ? `All but ${apps}` : "All apps" }[s.mode];
}

/** The last test results, so they're there on the next start. */
function savedPings(): PingMap {
  try {
    return JSON.parse(localStorage.getItem("pings") ?? "{}");
  } catch {
    return {};
  }
}

/** The fastest first, then the ones not tested, then the ones that timed out. The rest keep their order. */
function byPing(items: Profile[], pings: PingMap) {
  const rank = (p: Profile) => pings[p.id] ?? (pings[p.id] === null ? Infinity : Number.MAX_VALUE);
  return [...items].sort((a, b) => {
    const [x, y] = [rank(a), rank(b)];
    return x === y ? 0 : x - y;
  });
}

/** The server to start with: the last one, or the first. */
function lastUsed(profiles: Profile[]) {
  const last = localStorage.getItem("last");
  return (profiles.find((p) => p.id === last) ?? profiles[0])?.id ?? null;
}

export default function App({ initial }: { initial: Initial | null }) {
  const platform = useMemo(detectPlatform, []);
  const [profiles, setProfiles] = useState<Profile[]>(initial?.state.profiles ?? []);
  const [subs, setSubs] = useState<Subscription[]>(initial?.state.subscriptions ?? []);
  const [status, setStatus] = useState<Status>(initial?.status ?? { state: "disconnected" });
  const [selected, setSelected] = useState<string | null>(
    initial?.status.state === "connected" ? initial.status.profile_id : lastUsed(initial?.state.profiles ?? []),
  );
  const [settings, setSettings] = useState<Values | null>(initial?.settings ?? null);
  /** Information entries, unless they're shown as servers like the rest. */
  const infoAs = settings?.info_entries ?? "notes";
  const isInfo = (p: Profile) => infoAs !== "servers" && isInfoEntry(p);
  /** Not what only works here: through a paired device, a smart server, or a panel that says no. */
  const shareable = (p: Profile) => !isInfo(p) && !p.paired_device && !p.panel_no_share && !p.smart && p.protocol !== "newer";
  const settingsNow = useRef(settings);
  settingsNow.current = settings;
  const [pings, setPings] = useState<PingMap>(savedPings);
  const [pinging, setPinging] = useState(false);
  /** Goes up once the model is downloaded. */
  const [modelAt, setModelAt] = useState(0);
  useEffect(() => {
    const got = listen<ModelState>("model", (e) => e.payload.newest && setModelAt((n) => n + 1));
    // It turns its options on when it's first here.
    const read = () => void api.getSettings().then(setSettings, () => {});
    const on = listen("settings", read);
    void on.then(read);
    return () => {
      void got.then((off) => off());
      void on.then((off) => off());
    };
  }, []);
  // It downloads on its own, but not over a VPN or mobile data. So it's asked
  // for again once one of these may have ended.
  useEffect(() => {
    if (status.state !== "disconnected") return;
    const get = () => document.visibilityState === "visible" && void api.getModel().catch(() => {});
    get();
    const network = (navigator as { connection?: EventTarget }).connection;
    document.addEventListener("visibilitychange", get);
    window.addEventListener("focus", get);
    window.addEventListener("online", get);
    network?.addEventListener("change", get);
    return () => {
      document.removeEventListener("visibilitychange", get);
      window.removeEventListener("focus", get);
      window.removeEventListener("online", get);
      network?.removeEventListener("change", get);
    };
  }, [status.state]);
  const sortedBy = useRef(pings);
  /** From Leonida's own model, with Advanced server sorting on. */
  const [ranks, setRanks] = useState<Record<string, number>>({});
  const rankedBy = useRef(ranks);
  /** Goes up when the servers' pages are in, a while after their pings. */
  const [rankedAt, setRankedAt] = useState(0);
  useEffect(() => {
    const stop = listen("ranked", () => setRankedAt((n) => n + 1));
    return () => void stop.then((f) => f());
  }, []);
  /** Phones: the subscriptions whose servers the model is looking at. */
  const [ranking, setRanking] = useState<string[]>([]);
  useEffect(() => {
    if (platform !== "android") return;
    const stops = [listen<string[]>("ranking", (e) => rankingFrom(e.payload)), listen("ranked", rankingDone)];
    return () => {
      clearTimeout(rankingEnd.current);
      for (const s of stops) void s.then((f) => f());
    };
  }, [platform]);
  const rankingSince = useRef(0);
  const rankingEnd = useRef(0);
  const [rankingLeaves, setRankingLeaves] = useState(false);
  /** What a subscription's line said last, which fades into the stars. */
  const said = useRef<Record<string, string>>({});
  const rankingFrom = (ids: string[]) => {
    clearTimeout(rankingEnd.current);
    rankingSince.current = Date.now();
    setRankingLeaves(false);
    setRanking(ids);
  };
  /** Stays long enough to be read, however quick the model was. */
  const rankingDone = () => {
    clearTimeout(rankingEnd.current);
    rankingEnd.current = window.setTimeout(
      () => {
        setRankingLeaves(true);
        rankingEnd.current = window.setTimeout(() => setRanking([]), 650);
      },
      Math.max(0, 3200 - (Date.now() - rankingSince.current)),
    );
  };
  /** Phones: refreshed, and its servers are being tested, which is still part of refreshing. */
  const [refreshTests, setRefreshTests] = useState<Record<string, boolean>>({});
  const check = (ids: string[], on: boolean) => setRefreshTests((c) => ({ ...c, ...Object.fromEntries(ids.map((i) => [i, on])) }));
  /** The model starts right after, so the words don't change in between. */
  const checked = (ids: string[]) => void setTimeout(() => check(ids, false), 200);
  const [menuOpen, setMenuOpen] = useState(false);
  const [sheet, setSheet] = useState<Sheet>(null);
  const [input, setInput] = useState("");
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  /** Subscriptions being tested on their own, after a refresh. */
  const [pingingSubs, setPingingSubs] = useState<Record<string, boolean>>({});
  const [refreshing, setRefreshing] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(Date.now());
  const fileInput = useRef<HTMLInputElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const apply = (s: { profiles: Profile[]; subscriptions: Subscription[] }) => {
    setProfiles(s.profiles);
    setSubs(s.subscriptions);
    // A removed profile leaves nothing selected, not its neighbour.
    setSelected((cur) => (cur && s.profiles.some((p) => p.id === cur) ? cur : null));
  };

  const subsNow = useRef(subs);
  subsNow.current = subs;
  const pingRun = useRef(0);
  const connection = useRef(status);
  connection.current = status;
  /** A tunnel for all apps answers every connect itself, so there's nothing to measure. */
  const cantPing = () => connection.current.state === "connected" && connection.current.tunnel;
  const pingAll = async (keepOld = false) => {
    if (cantPing()) return;
    // A newer run takes over, so a slow old one can't overwrite its results.
    const run = ++pingRun.current;
    setPinging(true);
    if (!keepOld) setPings({});
    const results = together<number | null>((some) => run === pingRun.current && setPings((all) => ({ ...all, ...some })));
    try {
      await api.pingAll((p) => results.add(p.id, p.ms));
    } catch {
      // Each server shows its own result.
    } finally {
      results.now();
      if (run === pingRun.current) setPinging(false);
    }
  };

  /** Pulling the list down: new servers from every subscription, then fresh pings. Looks for a new Leonida meanwhile. */
  const listScroll = useRef<HTMLDivElement>(null);
  const pulled = usePullToRefresh(
    listScroll,
    async () => {
      void api.checkUpdate().catch(() => {});
      await refreshThenPing(subsNow.current.map((s) => s.id));
    },
    platform === "android",
  );

  const pingSub = async (id: string, ids: string[]) => {
    if (cantPing()) return;
    setPingingSubs((s) => ({ ...s, [id]: true }));
    setPings((all) => ({ ...all, ...Object.fromEntries(ids.map((i) => [i, undefined])) }));
    const results = together<number | null>((some) => setPings((all) => ({ ...all, ...some })));
    try {
      await api.pingAll((p) => results.add(p.id, p.ms), id);
    } catch {
      // Each server shows its own result.
    } finally {
      results.now();
      setPingingSubs((s) => ({ ...s, [id]: false }));
    }
  };

  /**
   * Why each subscription's last refresh failed, shown under its name. It has
   * nothing to do with connecting, so it stays away from the slider's error.
   */
  const [notRefreshed, setNotRefreshed] = useState<Record<string, string>>({});
  /** `auto` is Leonida refreshing by itself: the user asked for nothing, so failing says nothing. */
  const refreshSub = async (id: string, thenPing: boolean | (() => boolean) = false, auto = false) => {
    setRefreshing((r) => ({ ...r, [id]: true }));
    setNotRefreshed(({ [id]: _, ...rest }) => rest);
    // A quick panel answers before the icon could turn; let it turn once.
    const shown = new Promise((r) => setTimeout(r, 700));
    try {
      const snap = await api.refreshSubscription(id);
      apply(snap);
      if (typeof thenPing === "function" ? thenPing() : thenPing) {
        const ids = snap.profiles.filter((p) => p.subscription_id === id).map((p) => p.id);
        check([id], true);
        void pingSub(id, ids).finally(() => checked([id]));
      }
    } catch (e) {
      const sub = subsNow.current.find((s) => s.id === id);
      // A panel account that was signed out, turned off or changed asks again.
      if (sub?.panel && String(e).includes("Sign in to this panel again")) {
        setSignIn({ address: sub.url, username: sub.panel, id, reason: String(e).replace(/\. Sign in to this panel again$/, "") });
      } else if (!auto) {
        const why = brief(e);
        const line = /^(Couldn't (connect|find the server)|Timed out)/.test(why) ? "Couldn't refresh" : why;
        setNotRefreshed((all) => ({ ...all, [id]: line }));
      }
    } finally {
      await shown;
      setRefreshing((r) => ({ ...r, [id]: false }));
    }
  };

  /** Subscriptions first, then every ping. One that takes long doesn't hold up the others: its servers are pinged when it's here. */
  const refreshThenPing = async (ids: string[], auto = false) => {
    let late = false;
    check(ids, true);
    const all = Promise.allSettled(ids.map((id) => refreshSub(id, () => late, auto)));
    await Promise.race([all, new Promise((r) => setTimeout(r, 3000))]);
    late = true;
    await pingAll(true);
    checked(ids);
  };

  /** Panel accounts follow the panel: refreshed on open, on connect, on Test
   * and when the window comes back, at most once every half minute. */
  const panelsAt = useRef(0);
  const refreshPanels = async (force = false, auto = true) => {
    const panels = subsNow.current.filter((s) => s.panel);
    if (panels.length === 0 || (!force && Date.now() - panelsAt.current < 30_000)) return;
    panelsAt.current = Date.now();
    await Promise.allSettled(panels.map((s) => refreshSub(s.id, false, auto)));
  };
  useEffect(() => {
    const back = () => document.visibilityState === "visible" && void refreshPanels();
    document.addEventListener("visibilitychange", back);
    window.addEventListener("focus", back);
    return () => {
      document.removeEventListener("visibilitychange", back);
      window.removeEventListener("focus", back);
    };
  }, []);

  // On open: refresh subscriptions, then ping everything.
  useEffect(() => {
    (async () => {
      try {
        const snap = initial?.state ?? (await api.getState());
        if (!initial) apply(snap);
        const s = settingsNow.current ?? (await api.getSettings());
        setSettings(s);
        const last = lastUsed(snap.profiles);
        if (s.auto_connect && last && connection.current.state !== "connected") await connectTo(last, null, false, true);
        panelsAt.current = Date.now();
        await refreshThenPing(snap.subscriptions.map((s) => s.id), true);
      } catch (e) {
        setError(brief(e));
      }
    })();
  }, []);

  /** Phones: the battery in words while Leonida saves it, or "". */
  const [saving, setSaving] = useState("");
  useEffect(() => {
    if (platform !== "android") return;
    void api.saving().then(setSaving, () => {});
    const stop = listen<string>("saving", (e) => setSaving(e.payload));
    return () => void stop.then((f) => f());
  }, [platform]);
  /** The VPN isn't on, and nothing may go around it. */
  const [held, setHeld] = useState(false);
  useEffect(() => {
    void api.held().then(setHeld, () => {});
    const stop = listen<boolean>("held", (e) => setHeld(e.payload));
    return () => void stop.then((f) => f());
  }, [platform]);
  useEffect(() => {
    document.documentElement.classList.toggle("saving", !!saving);
  }, [!!saving]);

  // Waits for the battery while it's low.
  const refreshHours = saving ? 0 : (settings?.refresh_hours ?? 0);
  useEffect(() => {
    if (!refreshHours) return;
    const t = setInterval(() => subs.forEach((s) => void refreshSub(s.id, true, true)), refreshHours * 3_600_000);
    return () => clearInterval(t);
  }, [refreshHours, subs.map((s) => s.id).join()]);
  // Without a choice of the person's own, as often as each panel asks.
  const asked = !saving && settings?.refresh_hours === 0 && subs.some((s) => s.every);
  useEffect(() => {
    if (!asked) return;
    const t = setInterval(() => {
      const now = Date.now() / 1000;
      for (const s of subsNow.current) if (s.every && now - s.updated_at >= s.every * 3600) void refreshSub(s.id, true, true);
    }, 30 * 60_000);
    return () => clearInterval(t);
  }, [asked]);

  useEffect(() => {
    if (!pinging) localStorage.setItem("pings", JSON.stringify(pings));
  }, [pings, pinging]);

  // The tray's menu: it does what the same buttons here do.
  const fromTray = useRef((_what: string) => {});
  fromTray.current = (what) => {
    if (what === "connect") {
      if (connection.current.state === "connected") return;
      const id = localStorage.getItem("last") ?? selected;
      if (!id) return void api.showWindow();
      // A login or an error needs the window.
      void connectTo(id).then((ok) => {
        if (!ok) void api.showWindow();
      });
    } else if (what.startsWith("connect:")) {
      const id = what.slice(8);
      if (!profiles.some((p) => p.id === id)) return setError("This server isn't in Leonida anymore");
      if (connection.current.state === "connected" && connection.current.profile_id === id) return;
      setSelected(id);
      void connectTo(id);
    } else if (what === "add") {
      openPage(1);
      setMenuOpen(true);
    } else if (what === "scan") void scanQr();
    else if (what === "paste") choose("text");
    else if (what === "file") void openFile();
    else if (what === "test") void pingAll();
    else if (what === "refresh") void Promise.allSettled(subsNow.current.map((s) => refreshSub(s.id))).then(() => pingAll(true));
    else if (what === "settings") openPage(2);
    else if (what === "disconnect" && connection.current.state === "connected") void toggle(false);
  };
  useEffect(() => {
    const stop = listen<string>("tray", (e) => fromTray.current(e.payload));
    return () => void stop.then((f) => f());
  }, []);
  // Phones: some of what holding Leonida's icon offers opens Leonida, with
  // the shortcut to act on.
  useEffect(() => {
    if (platform !== "android") return;
    const take = () => {
      if (document.visibilityState !== "visible") return;
      // A widget or the tile may have connected while Leonida was away.
      // One that was asked before a slide says what was true before it.
      const asked = turns.current;
      void api.status().then((s) => asked === turns.current && setStatus(s), () => {});
      void api.takeShortcut().then((what) => what && fromTray.current(what), () => {});
    };
    // After the first load, which may connect by itself.
    const first = window.setTimeout(take, 1200);
    document.addEventListener("visibilitychange", take);
    // A file opened from a notification over Leonida, which never left.
    window.addEventListener("focus", take);
    return () => {
      clearTimeout(first);
      document.removeEventListener("visibilitychange", take);
      window.removeEventListener("focus", take);
    };
  }, [platform]);

  /**
   * Phones: the server picked here is also picked in the widgets, and the
   * other way around. What a widget picked is read first, so opening Leonida
   * doesn't put its own back.
   */
  const [widgetPick, setWidgetPick] = useState<{ id: string | null } | null>(null);
  const [pickRead, setPickRead] = useState(false);
  useEffect(() => {
    if (platform !== "android") return;
    const read = () => {
      if (document.visibilityState === "visible") void api.pickedServer().then((id) => setWidgetPick({ id }), () => {});
    };
    read();
    document.addEventListener("visibilitychange", read);
    return () => document.removeEventListener("visibilitychange", read);
  }, [platform]);
  useEffect(() => {
    if (!widgetPick || profiles.length === 0) return;
    if (profiles.some((p) => p.id === widgetPick.id)) setSelected(widgetPick.id);
    setPickRead(true);
  }, [widgetPick, profiles.length > 0]);
  const pickedNow = profiles.find((p) => p.id === (status.state === "connected" ? status.profile_id : selected))?.id;
  useEffect(() => {
    if (pickRead && pickedNow) void api.pickServer(pickedNow).catch(() => {});
  }, [pickRead, pickedNow]);

  // The tunnel can end on its own.
  useEffect(() => {
    const stop = listen<Status>("status", (e) => setStatus(e.payload));
    const lost = listen("openvpn-dropped", () => setLost(localStorage.getItem("last")));
    // A panel's data limit was reached: it already disconnected, if in use.
    const limit = listen<{ id: string; why: string }>("panel-limit", (e) => {
      setError(brief(e.payload.why));
      void refreshSub(e.payload.id, false, true);
    });
    const drop = listen<string>("dropped", (e) => {
      setError(brief(e.payload));
      reconnectLater.current(0);
    });
    return () => {
      void stop.then((f) => f());
      void drop.then((f) => f());
      void lost.then((f) => f());
      void limit.then((f) => f());
    };
  }, []);

  useEffect(() => {
    // Not while nobody sees it, which on a phone would use the battery.
    const look = () => document.visibilityState === "visible" && setNow(Date.now());
    const t = setInterval(look, 60_000);
    document.addEventListener("visibilitychange", look);
    return () => {
      clearInterval(t);
      document.removeEventListener("visibilitychange", look);
    };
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
    turns.current++;
    try {
      await fn();
    } catch (e) {
      setError(brief(e));
    } finally {
      turns.current++;
      setBusy(false);
    }
  }

  const connected = status.state === "connected";
  // Felt on a phone: a connection made. An error only shows.
  const wasConnected = useRef(connected);
  useEffect(() => {
    if (connected && !wasConnected.current) success();
    wasConnected.current = connected;
  }, [connected]);
  /**
   * Connecting or disconnecting went wrong. The slider turns red as it glides
   * back, and on phones the screen shakes too. Only a failed connect is felt,
   * and only on the connection page.
   */
  const [refused, setRefused] = useState<null | "on" | "off">(null);
  const refuse = (way: "on" | "off") => {
    // The page now, as it may have changed since the connect began.
    if (platform !== "android" || aim.current === 0) setRefused(way);
  };
  useEffect(() => {
    if (!refused) return;
    // Here rather than in refuse, so the ticks start with the screen's shake.
    if (refused === "on") shake();
    const t = window.setTimeout(() => setRefused(null), 1000);
    return () => clearTimeout(t);
  }, [refused]);
  const current = profiles.find((p) => p.id === (connected ? status.profile_id : selected));
  const currentSub = subs.find((s) => s.id === current?.subscription_id);

  const [switching, setSwitching] = useState<null | "on" | "off">(null);
  // Connecting longer than this is slow. OpenVPN takes longer than the others,
  // and a smart server may try several.
  const [slow, setSlow] = useState(false);
  const [connectingKind, setConnectingKind] = useState<string | null>(null);
  useEffect(() => {
    if (switching !== "on") return setSlow(false);
    const t = window.setTimeout(() => setSlow(true), connectingKind === "smart" ? 30000 : connectingKind === "openvpn" ? 15000 : 8000);
    return () => clearTimeout(t);
  }, [switching, connectingKind]);
  const [login, setLogin] = useState<(LoginRequest & { id: string }) | null>(null);
  // A connect from the tray that asks for a login brings the window back for it.
  useEffect(() => {
    if (login && platform !== "android") void api.showWindow();
  }, [!!login]);
  /** A sign-in that's asked for is still connecting, so the slider waits for it. */
  const underway = switching ?? (login ? "on" : null);
  const update = useUpdate();
  /** A critical update has to be installed before it can connect again. */
  const blocked = !!update.critical && update.critical.level !== "install" && !connected && underway !== "off";
  const offline = update.critical?.level === "quarantine";

  /** Phones: countries found for servers whose names don't say one, by profile. */
  const [places, setPlaces] = useState<Record<string, string>>(() => {
    try {
      return JSON.parse(localStorage.getItem("places") ?? "{}");
    } catch {
      return {};
    }
  });
  const placeOf = (p: Profile) => cleanName(p.name).country ?? places[p.id] ?? null;
  const foundPlaces = (found: Record<string, string>) =>
    setPlaces((was) => {
      const next = Object.fromEntries(Object.entries({ ...was, ...found }).filter(([id]) => profilesNow.current.some((p) => p.id === id)));
      localStorage.setItem("places", JSON.stringify(next));
      return next;
    });
  const profilesNow = useRef(profiles);
  profilesNow.current = profiles;
  useEffect(() => {
    if (platform !== "android") return;
    const ids = profiles.filter((p) => p.host && !placeOf(p) && !isInfoEntry(p)).map((p) => p.id);
    if (!ids.length) return;
    // Once Leonida has opened, so it doesn't open any slower.
    const t = window.setTimeout(() => void api.findCountries(ids).then(foundPlaces, () => {}), 1500);
    return () => clearTimeout(t);
  }, [profiles]);
  // Where the connection really comes out, which its address may not say.
  const usedId = connected ? status.profile_id : null;
  useEffect(() => {
    const p = profilesNow.current.find((x) => x.id === usedId);
    if (platform !== "android" || !p || p.kind === "openvpn" || cleanName(p.name).country) return;
    const t = window.setTimeout(() => void api.exitCountry().then((c) => c && foundPlaces({ [p.id]: c }), () => {}), 1000);
    return () => clearTimeout(t);
  }, [usedId]);
  /** Advanced security: what the tests of each server found last. */
  const [reports, setReports] = useState<Record<string, SafetyReport>>({});
  const [checking, setChecking] = useState(false);
  const [safetyOpen, setSafetyOpen] = useState(false);
  // Leo-v1.5 does part of it, so it waits for that.
  const model = useModel();
  const modelHere = !!model?.here;
  const checksSafety = modelHere && !!settings && settings.security !== "off";
  useEffect(() => {
    if (!checksSafety) return setReports({});
    void api.safetyReports().then((r) => setReports((now) => ({ ...r, ...now })), () => {});
  }, [checksSafety]);
  const checkSafety = async () => {
    const on = connection.current;
    const p = on.state === "connected" && profilesNow.current.find((x) => x.id === on.profile_id);
    if (!p) return;
    setChecking(true);
    try {
      const r = await api.checkSafety(cleanName((on.state === "connected" && on.via) || p.name).country);
      setReports((now) => ({ ...now, [p.id]: r }));
    } catch {
      // Disconnected meanwhile: the last report stays.
    } finally {
      setChecking(false);
    }
  };
  const connectedAt = connected ? status.since : 0;
  useEffect(() => {
    if (!checksSafety || !connectedAt) return;
    // After the first pages, so it doesn't slow them down.
    const t = window.setTimeout(() => void checkSafety(), 3000);
    return () => clearTimeout(t);
  }, [checksSafety, connectedAt]);
  const retry = useRef(0);
  /** Counts connects and disconnects, as each starts and ends. */
  const turns = useRef(0);
  /** Phones: the internet again, without the VPN. */
  const unblock = () => {
    clearTimeout(retry.current);
    void run(async () => setStatus(await api.disconnect()));
  };
  /** `hold`: another connection follows. */
  const toggle = async (on: boolean, hold = false) => {
    clearTimeout(retry.current);
    if (on && selected) return connectTo(selected);
    setRefused(null);
    setSwitching("off");
    await run(async () => {
      try {
        setStatus(await api.disconnect(hold));
      } catch (e) {
        refuse("off");
        throw e;
      }
    });
    setSwitching(null);
  };

  /** `auto` is Leonida connecting by itself, which fails without a shake or a haptic. */
  const connectTo = async (id: string, credentials: Credentials | null = null, save = false, auto = false) => {
    clearTimeout(retry.current);
    setLogin(null);
    const to = profiles.find((p) => p.id === id);
    setConnectingKind(to?.smart ? "smart" : (to?.kind ?? null));
    setRefused(null);
    setSwitching("on");
    let done = false;
    localStorage.setItem("last", id);
    await run(async () => {
      try {
        const next = await api.connect(id, credentials, save);
        const s = settingsNow.current;
        const kind = profiles.find((p) => p.id === id)?.kind;
        setCovers(s && kind ? coverage(s, kind, platform) : null);
        setStatus(next);
        done = true;
        void refreshPanels(true);
      } catch (e) {
        if (!isLoginRequest(e)) {
          if (!auto) refuse("on");
          throw e;
        }
        done = true;
        setLogin({ ...e, id });
      }
    });
    setSwitching(null);
    return done;
  };

  /** What the connection covers, as settings were when it was made. */
  const [covers, setCovers] = useState<string | null>(null);

  // After a drop, try again, less and less often.
  const reconnectLater = useRef((_attempt: number) => {});
  reconnectLater.current = (attempt) => {
    const id = localStorage.getItem("last");
    const p = profiles.find((x) => x.id === id);
    // OpenVPN asks instead, with its own pop-up.
    if (!id || !p || !settings?.reconnect || p.kind === "openvpn") return;
    // Each try needs admin permission there, so don't keep asking.
    const tries = p.kind === "v2ray" && settings.mode === "proxy" ? [2, 5, 15, 30, 60] : [2];
    if (attempt >= tries.length) return;
    clearTimeout(retry.current);
    retry.current = window.setTimeout(async () => {
      if (connection.current.state === "connected") return;
      if (!(await connectTo(id, null, false, true))) reconnectLater.current(attempt + 1);
    }, tries[attempt] * 1000);
  };

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [page, setPage] = useState<"connection" | "profiles">("connection");
  /** Phones: which side the page that just opened slides in from. */
  const pageIndex = settingsOpen ? 2 : page === "profiles" ? 1 : 0;
  const lastIndex = useRef(pageIndex);
  // Nothing slides in when Leonida opens, only when the page changes.
  const [slideFrom, setSlideFrom] = useState<"left" | "right" | "none">("none");
  if (lastIndex.current !== pageIndex) {
    setSlideFrom(pageIndex > lastIndex.current ? "right" : "left");
    lastIndex.current = pageIndex;
  }
  /**
   * The highlight moves at once, and the page follows when it's ready. Quick
   * taps skip the pages in between instead of building each one.
   */
  const [tabNext, setTabNext] = useState<number | null>(null);
  const [opening, startOpening] = useTransition();
  // Once nothing is on its way, the tab is always the page that shows.
  const tabAt = opening ? tabNext : null;
  const openPage = (i: number) => {
    setTabNext(i);
    startOpening(() => {
      if (i === 2) setSettingsOpen(true);
      else {
        setSettingsOpen(false);
        setPage(i === 1 ? "profiles" : "connection");
      }
    });
  };
  /**
   * Dragging along the tab pill moves the highlight under the finger, and
   * the page it rests on opens when the finger lifts, so pages aren't
   * built and thrown away on the way.
   */
  const [dragAt, setDragAt] = useState<number | null>(null);
  // Read by the touches themselves. What's on screen can be a frame behind
  // them, and a quick flick ended before its own drag was drawn.
  const drag = useRef<number | null>(null);
  const aim = useRef(pageIndex);
  aim.current = tabAt ?? pageIndex;
  const dragTabs = (e: React.TouchEvent<HTMLElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const i = Math.max(0, Math.min(2, Math.floor(((e.targetTouches[0].clientX - box.left) / box.width) * 3)));
    if (i === drag.current) return;
    if (i !== (drag.current ?? aim.current)) step();
    drag.current = i;
    setDragAt(i);
  };
  useSwipePages(tabAt ?? pageIndex, 2, platform === "android", openPage);
  const dropTabs = (e: React.TouchEvent<HTMLElement>) => {
    const dragged = drag.current;
    drag.current = null;
    setDragAt(null);
    // The phone took the touch away: the highlight goes back.
    if (e.type !== "touchend") return;
    // The web view drops the click of a tap that comes right after a slide,
    // like the slider's, so taps are taken from the touch itself.
    e.preventDefault();
    const at = (e.target as Element).closest<HTMLElement>("[data-page]")?.dataset.page;
    const i = dragged ?? (at ? ["connection", "profiles", "settings"].indexOf(at) : -1);
    if (i < 0) return;
    if (dragged === null) step();
    if (i !== aim.current) openPage(i);
  };
  // Phones show one page at a time, picked from the bar at the bottom.
  /** Settings changed since connecting. */
  const [stale, setStale] = useState(false);
  /** The app choice or system proxy changed, but not on the connection in use. */
  const [waiting, setWaiting] = useState(false);
  useEffect(() => {
    setStale(false);
    setWaiting(false);
  }, [connected ? status.since : 0]);
  const changeSettings = async (part: Partial<Values>, nextConnect: boolean) => {
    const old = settingsNow.current;
    if (!old) return;
    const next = { ...old, ...part };
    settingsNow.current = next;
    setSettings(next);
    try {
      await api.setSettings(next);
      if (!nextConnect) return;
      const live = next.live_changes && Object.keys(part).every((k) => LIVE.has(k));
      if (!live) return setStale(true);
      if (connection.current.state !== "connected") return;
      let applied = false;
      try {
        applied = await api.applyLive();
      } finally {
        setWaiting(!applied);
      }
      const on = connection.current;
      const kind = on.state === "connected" && profiles.find((p) => p.id === on.profile_id)?.kind;
      if (applied && kind && !(next.mode === "only" && !next.apps.length)) setCovers(coverage(next, kind, platform));
    } catch (e) {
      setSettings(await api.getSettings().catch(() => old));
      throw e;
    }
  };
  const reconnect = async () => {
    if (!connected) return;
    const id = status.profile_id;
    await toggle(false, true);
    await connectTo(id);
  };

  /** `pick`: it's picked too, and said, as nobody sees it being added. */
  const importText = (text: string, name?: string, pick = false) =>
    run(async () => {
      const added = await api.importText(text, name);
      setProfiles((list) => [...list, ...added]);
      setSelected((cur) => (pick ? null : cur) ?? added[0]?.id ?? cur);
      if (pick && added[0]) showToast(`Added ${cleanName(added[0].name).text}`);
      setInput("");
      setSheet(null);
      void pingAll();
    });

  /** Leonida on a phone whose hotspot this computer is on. */
  const [phone, setPhone] = useState<NearbyPhone | null>(null);
  const onPhone = profiles.find((p) => p.protocol === "socks" && p.id === (connected ? status.profile_id : null));
  useEffect(() => {
    if (platform === "android" || onPhone) return;
    let gone = false;
    const look = () => {
      if (document.visibilityState !== "visible") return;
      void api.findPhone().then((p) => !gone && setPhone((old) => (JSON.stringify(old) === JSON.stringify(p) ? old : p)), () => {});
    };
    look();
    const t = window.setInterval(look, 5000);
    return () => {
      gone = true;
      clearInterval(t);
    };
  }, [!!onPhone]);
  const usePhone = (user: string, pass: string) =>
    run(async () => {
      if (!phone) return;
      const same = (p: Profile) => p.protocol === "socks" && p.host === phone.address && p.port === phone.port;
      let profile = profiles.find(same);
      if (!profile || user) {
        if (profile) await api.removeProfile(profile.id);
        const login = user ? `${encodeURIComponent(user)}:${encodeURIComponent(pass)}@` : "";
        const link = `socks://${login}${phone.address}:${phone.port}#${encodeURIComponent(`${phone.server} via ${phone.device}`)}`;
        const [added] = await api.importText(link);
        setProfiles((list) => [...list.filter((p) => !same(p)), added]);
        profile = added;
      }
      setSelected(profile.id);
      await connectTo(profile.id);
    });

  /** Paired devices on this network sharing their connection. */
  const [devices, setDevices] = useState<NearbyDevice[]>([]);
  const through = profiles.find((p) => p.paired_device && p.id === (connected ? status.profile_id : null))?.paired_device;
  useEffect(() => {
    if (saving) return;
    let gone = false;
    const look = () => {
      if (document.visibilityState !== "visible") return;
      void api.findDevices(true).then((found) => {
        if (gone) return;
        const sharing = found.filter((d) => d.paired && d.port && d.server);
        setDevices((old) => (JSON.stringify(old) === JSON.stringify(sharing) ? old : sharing));
      }, () => {});
    };
    look();
    const t = window.setInterval(look, 5000);
    return () => {
      gone = true;
      clearInterval(t);
    };
  }, [!!saving]);
  /** Paired devices using this one's connection now. */
  const [users, setUsers] = useState<{ id: string; name: string }[]>([]);
  useEffect(() => {
    if (!connected) {
      setUsers([]);
      return;
    }
    const look = () => {
      if (document.visibilityState !== "visible") return;
      void api.devicesUsing().then((u) => setUsers((old) => (JSON.stringify(old) === JSON.stringify(u) ? old : u)), () => {});
    };
    look();
    const t = window.setInterval(look, 5000);
    return () => clearInterval(t);
  }, [connected]);
  /** The device this one connects through, by name, if it does. */
  const throughName = connected
    ? (profiles.find((p) => p.id === status.profile_id && (p.paired_device || p === onPhone))?.name ?? null)
    : null;
  const [unlinking, setUnlinking] = useState(false);
  const usersNames = users.map((u) => u.name).join(", ");

  const useDevice = (d: NearbyDevice) =>
    run(async () => {
      const added = await api.throughDevice(d);
      setProfiles((list) => (list.some((p) => p.id === added.id) ? list.map((p) => (p.id === added.id ? added : p)) : [...list, added]));
      setSelected(added.id);
      await connectTo(added.id);
    });

  const addSub = (link = input) =>
    run(async () => {
      apply(await api.addSubscription(link));
      setInput("");
      setSheet(null);
      await pingAll();
    });

  /** The `.leonida` file being opened, or the servers one is being made of. */
  const [vault, setVault] = useState<{ name: string; data: string } | { ids: string[] } | null>(null);
  const openVault = async (data: string, password: string) => {
    const { added, known } = await api.importFile(data, password);
    setProfiles((list) => [...list, ...added]);
    setSelected((cur) => cur ?? added[0]?.id ?? cur);
    setVault(null);
    showToast(!added.length ? "These servers are already here" : `Added ${added.length === 1 ? "1 server" : `${added.length} servers`}${known ? `, ${known} already here` : ""}`);
    void pingAll();
  };

  const onFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(e.target.files ?? []);
    e.target.value = "";
    // A file's name names what it holds, when it holds one profile.
    for (const f of files) {
      const data = await protectedFile(f);
      // One at a time, as each asks for its password.
      if (data) return setVault({ name: f.name, data });
      await importText(await f.text(), f.name.replace(/\.[^.]+$/, ""));
    }
  };

  /** Phones: a file opened with Leonida from another app. */
  const openFile = async () => {
    openPage(1);
    try {
      const f = await api.openedFile();
      if (f.data) return setVault({ name: f.name, data: f.data });
      await importText(f.text, f.name.replace(/\.[^.]+$/, ""), true);
    } catch (e) {
      setError(brief(e));
    }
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

  /** Phones: a QR code from the camera, as a subscription link or as profiles. */
  /** On phones Settings' tabs and a subscription's header fold away while the page scrolls down, and come back on the way up. */
  const [navHidden, setNavHidden] = useState(false);
  useEffect(() => {
    if (platform !== "android") return;
    // Where the page last turned around, so slow scrolling counts as well.
    const turned = new WeakMap<EventTarget, { from: number; at: number }>();
    const onScroll = (e: Event) => {
      const el = e.target as HTMLElement;
      // Only the page itself: a list inside it, like the apps, leaves them be.
      if (!(el instanceof HTMLElement) || (el.id !== "settings-page" && el.id !== "profiles-page")) return;
      const top = el.scrollTop;
      const was = turned.get(el) ?? { from: top, at: top };
      const from = (top - was.at) * (was.at - was.from) < 0 ? was.at : was.from;
      turned.set(el, { from, at: top });
      if (top <= 8) setNavHidden(false);
      else if (top - from > 12) setNavHidden(true);
      else if (from - top > 12) setNavHidden(false);
    };
    // The page took room away above the list: nobody scrolled up.
    const onRoom = (e: Event) => {
      const was = turned.get(e.target!);
      const gone = (e as CustomEvent<number>).detail;
      if (was) turned.set(e.target!, { from: was.from - gone, at: was.at - gone });
    };
    document.addEventListener("scroll", onScroll, true);
    document.addEventListener("roomgone", onRoom, true);
    return () => {
      document.removeEventListener("scroll", onScroll, true);
      document.removeEventListener("roomgone", onRoom, true);
    };
  }, [platform]);
  useEffect(() => setNavHidden(false), [page, settingsOpen]);

  /** The camera is open behind the page, with the scan frame over it, then a moment of "found". */
  const [scanPhase, setScanPhase] = useState<"looking" | "found" | null>(null);
  useEffect(() => {
    document.documentElement.classList.toggle("scanning", scanPhase === "looking");
    document.documentElement.classList.toggle("scan-found", scanPhase === "found");
  }, [scanPhase]);

  /** What a QR code said, from the camera or a picture. */
  const useCode = async (text: string) => {
    // A panel's code holds its sign-in link.
    const ask = readLink(text);
    if (ask) return openSignIn(ask);
    // A subscription link opens its sheet to check first; anything else is added.
    if (/^https?:\/\//i.test(text)) {
      setInput(text);
      setSheet("subscription");
    } else {
      await importText(text);
    }
  };
  /** From the scanner: a picture with a QR code instead of the camera. */
  const scanPicture = async () => {
    (window as unknown as { leonidaStopScan?: () => void }).leonidaStopScan?.();
    setError(null);
    try {
      const text = (await api.scanImage()).trim();
      // Nothing was picked.
      if (!text) return;
      success();
      await useCode(text);
    } catch (e) {
      setError(brief(e));
    }
  };

  const scanQr = async () => {
    if (scanPhase) return;
    setMenuOpen(false);
    setError(null);
    try {
      let allowed = await checkPermissions();
      if (allowed !== "granted") allowed = await requestPermissions();
      if (allowed !== "granted") {
        setError("Leonida needs the camera to scan a QR code");
        return;
      }
      const w = window as unknown as { leonidaStopScan?: () => void };
      w.leonidaStopScan = () => {
        w.leonidaStopScan = undefined;
        void api.stopScan().catch(() => {});
      };
      let text: string;
      setScanPhase("looking");
      try {
        // The camera shows behind the page, so the frame can sit over it.
        text = (await api.scanQr()).trim();
      } catch (e) {
        setScanPhase(null);
        throw e;
      } finally {
        w.leonidaStopScan = undefined;
      }
      if (!text) {
        setScanPhase(null);
        return;
      }
      // Found: the frame closes in on a check, with a double tap.
      setScanPhase("found");
      success();
      await new Promise((r) => setTimeout(r, 750));
      setScanPhase(null);
      await useCode(text);
    } catch (e) {
      // Cancel and back end the scan on purpose: nothing to report.
      const said = typeof e === "object" && e !== null ? JSON.stringify(e) + String((e as { message?: unknown }).message ?? "") : String(e);
      if (!/cancel/i.test(said + String(e))) setError(brief(e));
    }
  };

  // Info entries aren't shown, so don't look busy waiting for them.
  // Local profiles are tested together under "".
  const isPinging = (p: Profile) => pinging || !!pingingSubs[p.subscription_id ?? ""];
  const testing = pinging && profiles.some((p) => !isInfo(p) && pings[p.id] === undefined);

  const removeProfile = (id: string) =>
    run(async () => {
      await api.removeProfile(id);
      setProfiles((list) => list.filter((p) => p.id !== id));
      if (selected === id) setSelected(null);
    });

  /** The subscription that's about to be removed, if the user agrees. */
  const [resetting, setResetting] = useState(false);
  const [stopsTraining, setStopsTraining] = useState(false);
  const [removing, setRemoving] = useState<Subscription | null>(null);
  /** The panel sign-in that's open. */
  const [signIn, setSignIn] = useState<PanelSignIn | null>(null);
  const [signInError, setSignInError] = useState<string | null>(null);
  const [signingIn, setSigningIn] = useState(false);
  const [accountOpen, setAccountOpen] = useState(false);
  /** The account dialog is coming back from sign-in or sign-out, not opening. */
  const accountBack = useRef(false);
  useEffect(() => {
    if (!accountOpen) accountBack.current = false;
    else if (signIn || removing) accountBack.current = true;
    if (accountOpen && accounts.length === 0 && !signIn && !removing) setAccountOpen(false);
  });
  const accounts = subs.filter((s) => s.panel);
  /** A short line at the bottom, like "Signed in to Parsa VPN as ali". */
  const [toast, setToast] = useState<string | null>(null);
  const toastTimer = useRef<number>(undefined);
  const showToast = (text: string) => {
    clearTimeout(toastTimer.current);
    setToast(text);
    toastTimer.current = window.setTimeout(() => setToast(null), 3500);
  };
  const openSignIn = (ask: PanelSignIn) => {
    setMenuOpen(false);
    setSettingsOpen(false);
    setSignInError(null);
    setSignIn(ask);
  };
  const submitSignIn = async (address: string, username: string, password: string) => {
    if (!signIn) return;
    setSigningIn(true);
    setSignInError(null);
    try {
      const snap = await api.panelLogin(address, username, password, signIn.id);
      apply(snap);
      setSignIn(null);
      const id = signIn.id ?? snap.subscriptions[snap.subscriptions.length - 1]?.id;
      const sub = snap.subscriptions.find((s) => s.id === id);
      if (sub) showToast(`Signed in to ${sub.name} as ${sub.panel ?? username}`);
      if (id) {
        setCollapsed((c) => ({ ...c, [id]: false }));
        setSettingsOpen(false);
        // Show the panel's servers, wherever they are in the list.
        requestAnimationFrame(() =>
          document.querySelector(`[data-sub="${CSS.escape(id)}"]`)?.scrollIntoView({ behavior: "smooth", block: "start" }),
        );
        void pingSub(id, snap.profiles.filter((p) => p.subscription_id === id).map((p) => p.id));
      }
    } catch (e) {
      setSignInError(brief(e));
    } finally {
      setSigningIn(false);
    }
  };
  // A sign-in link from a panel, whether it opened Leonida or came while it ran.
  useEffect(() => {
    const open = (link: string | null) => {
      const ask = link ? readLink(link) : null;
      if (ask) openSignIn(ask);
    };
    void api.takeLink().then(open, () => {});
    const off = listen<string>("link", (e) => {
      void api.takeLink();
      open(e.payload);
    });
    return () => void off.then((f) => f());
  }, []);
  const [removingProfile, setRemovingProfile] = useState<Profile | null>(null);
  /** The server or subscription being shared with another device. */
  const [sharing, setSharing] = useState<{ title: string; name: string; kind: string; text: string; note: string } | null>(null);
  /** Phones: LeoShare's panel, sharing something or waiting for it. */
  const [leo, setLeo] = useState<{ give: Shared | null; news: LeoNews | null } | null>(null);
  useEffect(() => {
    if (platform !== "android") return;
    return onLeoShare((n) =>
      setLeo((was) => {
        const now = was?.news?.what;
        // One thing at a time: what's here waits for an answer first.
        if (now === "got" || now === "sent") return was;
        // Sharing something, only how that goes matters. Otherwise whatever
        // comes in opens the panel by itself.
        if (n.coming === !!was?.give) return was;
        if (!was && (!n.coming || n.what === "lost")) return was;
        return { give: was?.give ?? null, news: n };
      }),
    );
  }, [platform]);
  const closeLeo = useCallback(() => setLeo(null), []);
  const addShared = async (text: string) => {
    setLeo(null);
    openPage(1);
    if (readLink(text)) return useCode(text);
    if (/^https?:\/\/\S+$/i.test(text.trim())) return addSub(text.trim());
    await importText(text, undefined, true);
  };
  /** The OpenVPN profile whose connection just dropped. */
  const [lost, setLost] = useState<string | null>(null);
  const lostProfile = lost && !connected ? profiles.find((p) => p.id === lost) : undefined;
  const removeSub = (id: string) => run(async () => apply(await api.removeSubscription(id)));
  const serverCount = (id: string) => profiles.filter((p) => p.subscription_id === id && !isInfo(p)).length;

  const rows: [string, React.ReactNode][] = [
    ["Protocol", current ? protocolLabel(current) : "—"],
    ...((current?.smart
      ? [["Server", <bdi>{(connected && status.via && cleanName(status.via).text) || "Picked when you connect"}</bdi>]]
      : current?.protocol === "newer"
        ? [["Server", "Update Leonida to use it"]]
        : [
          ["Server", current?.host ?? "—"],
          ["Port", current?.port ?? "—"],
        ]) as [string, React.ReactNode][]),
    ["Latency", current && current.protocol !== "newer" ? <PingValue ms={pings[current.id]} pending={isPinging(current)} /> : "—"],
  ];
  if (current && settings) {
    rows.push(["Covers", (connected && covers) || coverage(settings, current.kind, platform)]);
  }
  const report = checksSafety && current ? reports[current.id] : undefined;
  const told = report && verdict(report, settings?.security ?? "low");
  const checkingThis = checking && connected && status.profile_id === current?.id;
  const checkingTold = checkingThis && settings?.security === "max";
  if (currentSub) {
    const left = dataLeft(currentSub);
    const days = daysLeft(currentSub, now);
    rows.push(["Data left", left === null ? "Unlimited" : formatBytes(left)]);
    rows.push(["Expires", days === null ? "Never" : days === 0 ? "Expired" : `${days} ${days === 1 ? "day" : "days"}`]);
  }

  /** What to know about the connection, under the words that say how it is. */
  const notice =
    held && !connected && !underway ? (
      <div className="held">
        <p className="note-warn">Internet blocked until you connect</p>
        <button className="ghost" disabled={busy} onClick={unblock}>
          Unblock
        </button>
      </div>
    ) : connected && switching !== "off" && status.warning ? (
      <p className="note-warn">{status.warning}</p>
    ) : null;

  const manual = profiles.filter((p) => !p.subscription_id);
  // Sorted by the last finished test: while one runs, rows stay where they are.
  const measuring = pinging || Object.values(pingingSubs).some(Boolean);
  if (!measuring) [sortedBy.current, rankedBy.current] = [pings, ranks];
  const intelligent = !!settings?.sort_by_ping && settings.sort_smart;
  // After a test, and after a connection worked, failed or ended.
  useEffect(() => {
    if (!intelligent) return setRanks({});
    if (!measuring) void api.rankServers().then(setRanks, () => {});
  }, [intelligent, measuring, status.state, profiles.length, modelAt, rankedAt]);
  // Phones: through a tunnel nothing can be tested, so after a refresh the model
  // sorts the servers that came by what it knows of them.
  const wasBusy = useRef<string[]>([]);
  useLayoutEffect(() => {
    const busy = subs.map((s) => s.id).filter((id) => refreshing[id] || refreshTests[id]);
    const done = wasBusy.current.filter((id) => !busy.includes(id) && !notRefreshed[id]);
    wasBusy.current = busy;
    if (platform !== "android" || !intelligent || !modelHere || !done.length || !cantPing()) return;
    for (const id of done) said.current[id] = "Refreshing";
    rankingFrom(done);
    void api.rankServers().then(setRanks, () => {}).finally(rankingDone);
  }, [refreshing, refreshTests]);
  const order = (items: Profile[]) => {
    if (!settings?.sort_by_ping) return items;
    const r = rankedBy.current;
    if (intelligent && Object.keys(r).length) return [...items].sort((a, b) => (r[b.id] ?? -1) - (r[a.id] ?? -1));
    return byPing(items, sortedBy.current);
  };
  const groups: { sub: Subscription | null; items: Profile[] }[] = [
    ...(manual.length ? [{ sub: null, items: order(manual) }] : []),
    ...subs.map((s) => ({ sub: s, items: order(profiles.filter((p) => p.subscription_id === s.id && !isInfo(p))) })),
  ];

  const formHeight = useRef(0);
  useLayoutEffect(() => {
    if (platform === "android" && listScroll.current) formHeight.current = makeRoom(listScroll.current, formHeight.current);
  }, [platform, sheet]);
  const known = useRef<Set<string> | null>(null);
  useLayoutEffect(() => {
    const before = known.current;
    known.current = new Set([...subs.map((s) => s.id), ...profiles.filter((p) => !p.subscription_id).map((p) => p.id)]);
    if (platform !== "android" || !before || !listScroll.current) return;
    const fresh = (id: string) => !before.has(id);
    arrive(listScroll.current, subs.map((s) => s.id).filter(fresh), profiles.filter((p) => !p.subscription_id).map((p) => p.id).filter(fresh));
  }, [platform, subs, profiles]);

  /** Making a server here: one over SSH, or a chain of those there are. */
  const [maker, setMaker] = useState<"ssh" | "chain" | null>(null);
  const [makerError, setMakerError] = useState<string | null>(null);
  const openMaker = (what: "ssh" | "chain") => {
    setMenuOpen(false);
    setMakerError(null);
    setMaker(what);
  };
  const linkable = profiles.filter((p) => p.kind === "v2ray" && !p.smart && !p.paired_device && !["chain", "newer", "smart"].includes(p.protocol) && !isInfo(p));
  const make = async (how: () => Promise<Profile[]>) => {
    setMakerError(null);
    try {
      const added = await how();
      setProfiles((list) => [...list, ...added]);
      if (added[0] && !connected) setSelected(added[0].id);
      setMaker(null);
      void pingAll(true);
    } catch (e) {
      setMakerError(brief(e));
    }
  };

  /** What "Add" offers. */
  const addItems = (
    <>
      <button role="menuitem" onClick={() => choose("subscription")}>
        <Link2 size={16} strokeWidth={1.5} />
        <span>
          Subscription
          <small>Link from your provider</small>
        </span>
      </button>
      <button role="menuitem" onClick={() => openSignIn({ address: "", username: "" })}>
        <LogIn size={16} strokeWidth={1.5} />
        <span>
          Panel account
          <small>Sign in with a username</small>
        </span>
      </button>
      <button role="menuitem" onClick={() => choose("file")}>
        <FileUp size={16} strokeWidth={1.5} />
        <span>
          File
          <small>.leonida, .ovpn, .conf or .txt</small>
        </span>
      </button>
      <button role="menuitem" onClick={() => choose("text")}>
        <ClipboardPaste size={16} strokeWidth={1.5} />
        <span>
          Paste
          <small>Share links or config text</small>
        </span>
      </button>
      <button role="menuitem" onClick={() => openMaker("ssh")}>
        <Terminal size={16} strokeWidth={1.5} />
        <span>
          SSH server
          <small>Any server you can sign in to</small>
        </span>
      </button>
      <button role="menuitem" disabled={linkable.length < 2} onClick={() => openMaker("chain")}>
        <Waypoints size={16} strokeWidth={1.5} />
        <span>
          Proxy Chain
          <small>One server through another</small>
        </span>
      </button>
      {platform === "android" && (
        <button role="menuitem" onClick={() => void scanQr()}>
          <QrCode size={16} strokeWidth={1.5} />
          <span>
            QR code
            <small>Scan a link with the camera</small>
          </span>
        </button>
      )}
    </>
  );

  const renderItem = (p: Profile) => {
    const { text } = cleanName(p.name);
    const country = placeOf(p);
    const address = p.host ? `${p.host}${p.port ? `:${p.port}` : ""}` : undefined;
    return (
      <li key={p.id}>
        <button
          className={`item ${current?.id === p.id ? "selected" : ""}`}
          data-profile={p.id}
          data-tip={address}
          aria-pressed={current?.id === p.id}
          aria-disabled={connected}
          onClick={() => !connected && setSelected(p.id)}
        >
          <Flag country={country} icon={p.panel_icon} />
          <bdi className="item-name">{text}</bdi>
          <span className="item-protocol">{protocolLabel(p)}</span>
          {p.protocol !== "newer" && <PingValue ms={pings[p.id]} pending={isPinging(p)} />}
        </button>
      </li>
    );
  };

  /** What right-clicking an element offers. */
  const menuFor = (el: Element): MenuItem[] => {
    if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
      const [from, to] = [el.selectionStart ?? 0, el.selectionEnd ?? 0];
      const paste = async () => {
        try {
          const clip = await readText();
          el.focus();
          el.setRangeText(clip, from, to, "end");
          el.dispatchEvent(new Event("input", { bubbles: true }));
        } catch {
          // Clipboard is empty or doesn't hold text.
        }
      };
      return [
        { label: "Cut", disabled: from === to, run: () => document.execCommand("cut") },
        { label: "Copy", disabled: from === to, run: () => document.execCommand("copy") },
        { label: "Paste", run: paste },
      ];
    }
    const pid = el.closest<HTMLElement>("[data-profile]")?.dataset.profile;
    const p = profiles.find((x) => x.id === pid);
    // Subscription profiles come back on refresh, so only local ones can go.
    const forget: MenuItem[] =
      p?.kind === "openvpn"
        ? [{ label: "Forget saved login", run: () => void run(() => api.forgetLogin(p.id)) }]
        : [];
    // Phones: every server has something to hold it for.
    const here = connected && status.profile_id === p?.id;
    const use: MenuItem[] =
      p && platform === "android" && !isInfo(p)
        ? [
            here
              ? { label: "Disconnect", disabled: busy || switching !== null, run: () => void toggle(false) }
              : {
                  label: "Connect",
                  disabled: busy || switching !== null,
                  run: () => {
                    setSelected(p.id);
                    void connectTo(p.id);
                  },
                },
          ]
        : [];
    const share: MenuItem[] =
      p && shareable(p)
        ? [
            {
              label: "Share",
              run: () =>
                setSharing({
                  title: `Share ${cleanName(p.name).text}`,
                  name: p.name,
                  kind: protocolLabel(p),
                  text: p.raw,
                  note:
                    p.protocol === "ssh"
                      ? "It has the login of your SSH server, so anyone with it can sign in there as you"
                      : p.protocol === "chain"
                        ? ""
                        : "",
                }),
            },
            { label: "Export", run: () => setVault({ ids: [p.id] }) },
          ]
        : [];
    if (p?.subscription_id) return [...use, ...share, ...forget];
    if (p) {
      return [
        ...use,
        ...share,
        ...forget,
        {
          label: "Remove",
          danger: true,
          disabled: connected && status.profile_id === p.id,
          run: () => setRemovingProfile(p),
        },
      ];
    }
    const sid = el.closest<HTMLElement>("[data-sub]")?.dataset.sub;
    if (sid) {
      return [
        { label: "Refresh", disabled: refreshing[sid], run: () => refreshSub(sid, true) },
        {
          label: "Share",
          run: () => {
            const s = subs.find((x) => x.id === sid);
            if (!s) return;
            setSharing({
              title: `Share ${s.name}`,
              name: s.name,
              kind: "Subscription",
              // A panel account is shared by its sign-in, and its password stays out of it.
              text: s.panel ? `leonida://login?${new URLSearchParams({ panel: s.url, user: s.panel })}` : s.url,
              note: s.panel ? "It opens the sign-in in Leonida. They still need the password" : "",
            });
          },
        },
        ...(subs.find((s) => s.id === sid)?.panel
          ? [
              {
                label: "Sign in again",
                run: () => {
                  const s = subs.find((x) => x.id === sid);
                  if (s?.panel) openSignIn({ address: s.url, username: s.panel, id: s.id });
                },
              },
            ]
          : []),
        {
          label: "Export",
          disabled: !profiles.some((x) => x.subscription_id === sid && shareable(x)),
          run: () => setVault({ ids: profiles.filter((x) => x.subscription_id === sid && shareable(x)).map((x) => x.id) }),
        },
        // Phones: here instead of under the name.
        ...(platform === "android"
          ? (["support", "page"] as const).flatMap((what) => {
              const url = subs.find((s) => s.id === sid)?.[what];
              return url ? [{ label: what === "support" ? "Get help" : "Account page", run: () => void api.openPage(url).catch((e) => setError(String(e))) }] : [];
            })
          : []),
        {
          label: subs.find((s) => s.id === sid)?.panel ? "Sign out" : "Remove",
          danger: true,
          disabled: connected && current?.subscription_id === sid,
          run: () => setRemoving(subs.find((s) => s.id === sid) ?? null),
        },
      ];
    }
    return [];
  };

  return (
    <div className={`app ${platform} page-${settingsOpen ? "settings" : page} from-${slideFrom}${navHidden ? " nav-hidden" : ""}${switching === "on" ? " switching" : ""}${refused ? " refused" : ""}`}>
      {scanPhase &&
        createPortal(
          <div className={`scan ${scanPhase}`}>
            <div className="scan-frame">
              <Check className="scan-check" size={56} strokeWidth={2.5} />
            </div>
            <p className="scan-hint">{scanPhase === "found" ? "Found it" : "Point the camera at a QR code"}</p>
            <button className="scan-cancel" onClick={() => (window as unknown as { leonidaStopScan?: () => void }).leonidaStopScan?.()}>
              Cancel
            </button>
            <button className="scan-gallery" onClick={() => void scanPicture()}>
              <Picture size={18} strokeWidth={1.5} /> From gallery
            </button>
          </div>,
          document.body,
        )}
      <TitleBar
        platform={platform}
        settingsOpen={settingsOpen}
        onSettings={() => setSettingsOpen((v) => !v)}
        extra={
          (throughName || users.length > 0) && (
            <button
              className="icon-btn device-link"
              aria-label={throughName ? `Connected through ${cleanName(throughName).text}` : `Sharing with ${usersNames}`}
              data-tip={throughName ? `Through ${cleanName(throughName).text}` : `Sharing with ${usersNames}`}
              data-tip-below=""
              onClick={() => setUnlinking(true)}
            >
              <MonitorSmartphone size={16} strokeWidth={1.5} />
              <span className="device-dot" aria-hidden="true" />
            </button>
          )
        }
      />
      <CriticalUpdate update={update} phone={platform === "android"} connected={connected} onDisconnect={() => void toggle(false)} />
      <PanelAsks phone={platform === "android"} />
      {unlinking && (
        <ConfirmDialog
          title={throughName ? `Disconnect from ${cleanName(throughName).text}?` : `Stop sharing with ${usersNames}?`}
          text={
            throughName
              ? "This device stops using its connection"
              : `${users.length === 1 ? "It loses" : "They lose"} this connection until Leonida restarts. Leonida reconnects for this`
          }
          action={throughName ? "Disconnect" : "Stop sharing"}
          onCancel={() => setUnlinking(false)}
          onConfirm={() => {
            setUnlinking(false);
            if (throughName) void toggle(false);
            else
              void Promise.all(users.map((u) => api.stopSharingWith(u.id))).then(() => {
                setUsers([]);
                return reconnect();
              });
          }}
        />
      )}
      <ContextMenu itemsFor={menuFor} />
      <Tooltip />
      {login && (
        <LoginDialog
          ask={login}
          name={cleanName(profiles.find((p) => p.id === login.id)?.name ?? "").text}
          onCancel={() => setLogin(null)}
          onSubmit={(c, save) => connectTo(login.id, c, save)}
        />
      )}
      {vault && "data" in vault && (
        <OpenDialog name={vault.name} onOpen={(password) => openVault(vault.data, password)} onClose={() => setVault(null)} />
      )}
      {vault && "ids" in vault && (
        <ExportDialog
          servers={profiles.filter(shareable)}
          first={vault.ids}
          label={protocolLabel}
          phone={platform === "android"}
          onExport={api.exportProfiles}
          onClose={() => setVault(null)}
        />
      )}
      {maker === "ssh" && (
        <SshDialog busy={busy} error={makerError} onCancel={() => setMaker(null)} onSubmit={(link) => void make(() => api.importText(link))} />
      )}
      {maker === "chain" && (
        <ChainDialog
          servers={linkable}
          label={protocolLabel}
          busy={busy}
          error={makerError}
          onCancel={() => setMaker(null)}
          onSubmit={(ids, name) => void make(async () => [await api.addChain(ids, name)])}
        />
      )}
      {removing && (
        <ConfirmDialog
          swap={accountOpen}
          title={removing.panel ? `Sign out of ${subTitle(removing)}?` : `Remove ${subTitle(removing)}?`}
          text={serverCount(removing.id) === 1 ? "Its server goes too" : `Its ${serverCount(removing.id)} servers go too`}
          action={removing.panel ? "Sign out" : "Remove"}
          onCancel={() => setRemoving(null)}
          onConfirm={() => {
            setRemoving(null);
            void removeSub(removing.id);
          }}
        />
      )}
      {safetyOpen && report && current && (
        <Safety
          name={cleanName(current.name).text}
          report={report}
          profileOnly={platform === "android" && current.kind === "openvpn"}
          checking={checking}
          onAgain={connected && status.profile_id === current.id ? () => void checkSafety() : undefined}
          onClose={() => setSafetyOpen(false)}
        />
      )}
      {sharing && (
        <ShareDialog
          {...sharing}
          onLeo={() => {
            setLeo({ give: sharing, news: null });
            setSharing(null);
          }}
          onClose={() => setSharing(null)}
        />
      )}
      {leo && <LeoShare {...leo} onAdd={(t) => void addShared(t)} onClose={closeLeo} />}
      {removingProfile && (
        <ConfirmDialog
          title={`Remove ${cleanName(removingProfile.name).text}?`}
          text="To use it again, you'll have to add it again"
          action="Remove"
          onCancel={() => setRemovingProfile(null)}
          onConfirm={() => {
            setRemovingProfile(null);
            void removeProfile(removingProfile.id);
          }}
        />
      )}
      {lostProfile && (
        <ConfirmDialog
          title="OpenVPN disconnected"
          text={`${cleanName(lostProfile.name).text} stopped, ${held ? "and the internet is blocked until you connect" : "so your connection is no longer protected"}`}
          action="Connect again"
          cancel="Close"
          danger={false}
          onCancel={() => setLost(null)}
          onConfirm={() => {
            setLost(null);
            clearTimeout(retry.current);
            void connectTo(lostProfile.id);
          }}
        />
      )}
      {accountOpen && accounts.length > 0 && !signIn && !removing && (
        <AccountDialog
          swap={accountBack.current}
          accounts={accounts}
          servers={serverCount}
          refreshing={refreshing}
          now={now}
          onRefresh={(id) => void refreshSub(id, true)}
          onSignOut={(sub) => setRemoving(sub)}
          onAnother={() => openSignIn({ address: "", username: "" })}
          onPassword={async (id, current, password) => {
            await api.panelPassword(id, current, password);
            const sub = accounts.find((a) => a.id === id);
            showToast(`Password changed${sub ? ` for ${sub.panel} on ${sub.name}` : ""}`);
          }}
          onClose={() => setAccountOpen(false)}
        />
      )}
      {toast && (
        <div className="toast" role="status">
          {toast}
        </div>
      )}
      {signIn && (
        <PanelDialog
          swap={accountOpen}
          key={`${signIn.address} ${signIn.username} ${signIn.id ?? ""}`}
          ask={signIn}
          busy={signingIn}
          error={signInError}
          onCancel={() => setSignIn(null)}
          onSubmit={(a, u, p) => void submitSignIn(a, u, p)}
        />
      )}
      {stopsTraining && (
        <ConfirmDialog
          title="Turn off Help train AI?"
          text="It changes nothing for you or your VPN provider. It only makes it easier for us to make Leonida better for you"
          action="Turn off"
          cancel="Keep on"
          danger={false}
          onCancel={() => setStopsTraining(false)}
          onConfirm={() => {
            setStopsTraining(false);
            toggled(false);
            void run(() => changeSettings({ train_ai: false }, false));
          }}
        />
      )}
      {resetting && (
        <ConfirmDialog
          title="Reset settings?"
          text="Everything goes back to how it was at first. Your profiles stay"
          action="Reset"
          onCancel={() => setResetting(false)}
          onConfirm={() => {
            setResetting(false);
            void run(async () => changeSettings(await api.defaultSettings(), true));
          }}
        />
      )}
      <div className="shell" inert={login !== null || removing !== null || removingProfile !== null || sharing !== null || !!lostProfile || !!signIn || resetting || stopsTraining || (accountOpen && accounts.length > 0)}>
        <aside className={`control ${current ? "" : "no-profile"}`}>
          {platform === "android" ? (
            <PhoneHome
              connected={connected}
              pending={underway}
              time={connected ? <Uptime since={status.since} /> : ""}
              since={connected ? status.since : 0}
              slower={!!saving}
              error={error}
              slow={slow && switching === "on"}
              notice={notice}
              server={
                current
                  ? { name: cleanName(current.name).text, country: placeOf(current), icon: current.panel_icon, from: currentSub ? subTitle(currentSub) : "" }
                  : null
              }
              any={profiles.length > 0}
              main={["Latency", ...(currentSub ? ["Data left", "Expires"] : ["Protocol", "Covers"])].flatMap((k) => rows.filter((row) => row[0] === k))}
              rows={rows}
              onServers={() => openPage(1)}
            />
          ) : (
            <>
          <div className="status" role="status">
            <p className="status-label">
              {connected ? "Connected for" : "Your connection"}
            </p>
            <p className="status-value">{connected ? <Uptime since={status.since} /> : switching === "on" ? "Connecting" : "Not connected"}</p>
            {notice}
          </div>

          <ol className={`route ${connected ? "on" : ""}`}>
            <svg width="12" height="56" viewBox="0 0 12 56" aria-hidden="true">
              <circle className="node" cx="6" cy="6" r="5" />
              {connected ? (
                <path className="link" d="M6 15v26" />
              ) : (
                [18, 24, 30, 36].map((y) => <circle className="dot" key={y} cx="6" cy={y + 1} r="1" />)
              )}
              <circle className="node" cx="6" cy="50" r="5" />
            </svg>
            <li>
              <span>This computer</span>
            </li>
            <li>
              <bdi>{current ? cleanName(current.name).text : "No profile selected"}</bdi>
              {currentSub && <small>{subTitle(currentSub)}</small>}
            </li>
          </ol>

          <dl className="readout">
            {rows.map(([k, v]) => (
              <div className="row" key={k}>
                <dt>{k}</dt>
                <dd>{v}</dd>
              </div>
            ))}
          </dl>
            </>
          )}

          <div className="connect">
            {error && platform !== "android" && <p className="error connect-error">{error}</p>}
            {slow && switching === "on" && platform !== "android" && <p className="note-slow">Taking more time than expected</p>}
            {/* On a computer it keeps its place while there's nothing to say, so the slider doesn't move. */}
            {checksSafety && current && current.protocol !== "newer" && (
              <button className="score" disabled={!told} onClick={() => setSafetyOpen(true)}>
                {(told || checkingTold) && (
                  <>
                    {told?.warns && !checkingTold ? (
                      <ShieldAlert className="bad" size={16} strokeWidth={1.5} aria-label="Problems found" />
                    ) : (
                      <Shield size={16} strokeWidth={1.5} aria-hidden />
                    )}
                    <span>{checkingTold || !told ? "Checking safety" : told.text}</span>
                  </>
                )}
              </button>
            )}
            <Slider
              on={connected}
              threshold={platform === "android" ? 0.65 : undefined}
              disabled={busy || blocked || (!connected && !selected)}
              pending={underway}
              refused={refused}
              label={
                refused
                  ? refused === "on"
                    ? "Couldn't connect"
                    : "Couldn't disconnect"
                : underway === "on"
                  ? "Connecting"
                  : underway === "off"
                    ? "Disconnecting"
                  : connected
                    ? "Slide to disconnect"
                    : blocked
                      ? "Update needed"
                    : selected
                      ? "Slide to connect"
                      : "Choose a profile"
              }
              onChange={(on) => void toggle(on)}
            />
          </div>
        </aside>

        {settingsOpen && settings && (
          <Settings
            platform={platform}
            values={settings}
            stale={(stale || waiting) && connected}
            busy={busy}
            onChange={changeSettings}
            onReset={() => setResetting(true)}
            onStopTraining={() => setStopsTraining(true)}
            onReconnect={reconnect}
            onLeo={() => setLeo({ give: null, news: null })}
            onClose={() => !leo && !login && !removing && !removingProfile && !sharing && !lostProfile && !signIn && !resetting && !stopsTraining && setSettingsOpen(false)}
          />
        )}
        {/* Kept while hidden, so it's where you left it. */}
        <main className="panel" hidden={settingsOpen}>
          <header className="panel-head">
            <h1>Profiles</h1>
            {accounts.length > 0 ? (
              <button className="icon-btn account-btn" aria-label="Panel account" data-tip="Panel account" onClick={() => (setMenuOpen(false), setAccountOpen(true))}>
                <CircleUserRound size={16} strokeWidth={1.5} />
                <span className="account-name" aria-hidden="true">Account</span>
              </button>
            ) : (
              <button className="icon-btn sign-in" aria-label="Sign in to a panel" data-tip="Sign in to a panel" onClick={() => openSignIn({ address: "", username: "" })}>
                <LogIn size={16} strokeWidth={1.5} />
              </button>
            )}
            {/* Phones test each group from its own button instead. */}
            {platform !== "android" && (
              <button className="ghost" onClick={() => void refreshPanels(true, false).then(() => pingAll())} disabled={offline || testing || profiles.length === 0 || (connected && status.tunnel)}>
                <Gauge size={16} strokeWidth={1.5} /> {testing ? "Testing" : "Test"}
              </button>
            )}
            <div className="menu-wrap" ref={menuRef}>
              {platform === "android" ? (
                <>
                  {menuOpen && <div className="menu-catch" onClick={() => setMenuOpen(false)} />}
                  <button className="add-btn" aria-label="Add" aria-expanded={menuOpen} onClick={() => setMenuOpen((v) => !v)}>
                    <Plus size={20} strokeWidth={1.75} />
                    <ChevronDown size={16} strokeWidth={1.75} className={`chev ${menuOpen ? "up" : ""}`} />
                  </button>
                  {menuOpen && (
                    <div className="menu add-menu" role="menu">
                      {addItems}
                    </div>
                  )}
                </>
              ) : (
                <>
                  <button className={`ghost ${menuOpen ? "active" : ""}`} onClick={() => setMenuOpen((v) => !v)}>
                    Add <ChevronDown size={16} strokeWidth={1.5} className={`chev ${menuOpen ? "up" : ""}`} />
                  </button>
                  {menuOpen && (
                    <div className="menu" role="menu">
                      {addItems}
                    </div>
                  )}
                </>
              )}
            </div>
            <input
              ref={fileInput}
              type="file"
              // Android's file manager knows files by type, and has none for
              // .ovpn or .conf, so it would gray them out.
              accept={platform === "android" ? undefined : ".leonida,.ovpn,.conf,.txt,.json"}
              multiple
              hidden
              onChange={onFile}
            />
          </header>

          <div className="scroll" id="profiles-page" tabIndex={-1} ref={listScroll}>
          {platform === "android" && <PullIndicator {...pulled} />}
          {phone && !onPhone && <PhoneCard phone={phone} busy={switching !== null} onUse={(u, p) => void usePhone(u, p)} />}
          {devices.filter((d) => d.id !== through).map((d) => (
            <DeviceCard key={d.id} device={d} busy={switching !== null} onUse={() => void useDevice(d)} />
          ))}
          {sheet && (
            <div className="import" key={sheet}>
              {sheet === "text" ? (
                <textarea
                  value={input}
                  onChange={(e) => setInput(e.target.value)}
                  placeholder="vmess://, vless://, trojan://, ss://, wireguard://, ssh:// links, one per line, or an .ovpn or WireGuard file's text"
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
                  onClick={sheet === "text" ? () => importText(input) : () => addSub()}
                  disabled={busy || !input.trim()}
                >
                  {sheet === "text" ? "Add profiles" : busy ? "Fetching" : "Add subscription"}
                </button>
              </div>
            </div>
          )}

          {profiles.length === 0 && !sheet && !Object.values(refreshing).some(Boolean) && (
            <p className="empty">No profiles yet. Add a subscription, a file, or paste a link</p>
          )}

          {groups.map(({ sub, items }) => {
            const key = sub?.id ?? "manual";
            const open = !collapsed[key];
            const notes = sub && infoAs === "notes" ? profiles.filter((p) => p.subscription_id === sub.id && isInfoEntry(p)) : [];
            return (
              <section className="group" key={key}>
                <div className="group-head" data-sub={sub?.id}>
                  <button
                    className="group-toggle"
                    data-tip={sub ? hostOf(sub.url) : undefined}
                    aria-expanded={open}
                    onClick={(e) => {
                      // Phones: folded from its header stuck at the top, the
                      // list goes back to where it starts first.
                      const group = e.currentTarget.closest<HTMLElement>(".group");
                      const list = listScroll.current;
                      if (platform === "android" && open && group && list) {
                        const above = group.getBoundingClientRect().top + parseFloat(getComputedStyle(group).paddingTop) - list.getBoundingClientRect().top;
                        if (above < 0) list.scrollTop += above;
                      }
                      setCollapsed((c) => ({ ...c, [key]: open }));
                    }}
                  >
                    <span className="group-name">
                      <span className="group-title">
                        <bdi>{sub ? subTitle(sub) : "Local"}</bdi>
                        <ChevronDown size={16} strokeWidth={1.5} className={`chev ${open ? "up" : ""}`} />
                      </span>
                      {sub && notRefreshed[sub.id] && (
                        <small className="not-refreshed" role="status">
                          {notRefreshed[sub.id]}
                        </small>
                      )}
                      {sub && !notRefreshed[sub.id] && (
                        <small>
                          {sub.panel && <>Signed in as <bdi>{sub.panel}</bdi> · </>}{platform === "android" && (refreshing[sub.id] || refreshTests[sub.id]) ? (
                            (said.current[sub.id] = "Refreshing")
                          ) : ranking.includes(sub.id) ? (
                            <span className="ranking">
                              <span className="before" aria-hidden="true">{said.current[sub.id]}</span>
                              <LeoOrbit name={model?.name ?? "Leo"} leaving={rankingLeaves} />
                              {rankingLeaves && <span className="after" aria-hidden="true">{`Updated ${timeAgo(sub.updated_at, now)}`}</span>}
                            </span>
                          ) : (
                            (said.current[sub.id] = `Updated ${timeAgo(sub.updated_at, now)}`)
                          )}
                        </small>
                      )}
                    </span>
                  </button>
                  {platform === "android" && (
                    <button
                      className="icon-btn"
                      aria-label={`Test ${sub ? sub.name : "local profiles"}`}
                      onClick={() => void pingSub(sub?.id ?? "", items.map((p) => p.id))}
                      disabled={offline || pinging || !!pingingSubs[sub?.id ?? ""] || items.length === 0 || (connected && status.tunnel)}
                    >
                      <Gauge size={16} strokeWidth={1.5} />
                    </button>
                  )}
                  {/* Phones: the rest is in the menu that holding the name opens too. */}
                  {sub && platform === "android" && (
                    <button
                      className="icon-btn"
                      aria-label={`More for ${sub.name}`}
                      onClick={(e) => e.currentTarget.parentElement?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }))}
                    >
                      <EllipsisVertical size={16} strokeWidth={1.5} />
                    </button>
                  )}
                  {sub && platform !== "android" && (
                    <>
                      <button
                        className="icon-btn"
                        aria-label={`Refresh ${sub.name}`}
                        onClick={() => refreshSub(sub.id, true)}
                        disabled={offline || refreshing[sub.id]}
                      >
                        <RefreshCw size={16} strokeWidth={1.5} className={refreshing[sub.id] ? "spin" : ""} />
                      </button>
                      <button className="icon-btn" aria-label={sub.panel ? `Sign out of ${sub.name}` : `Remove ${sub.name}`} data-tip={sub.panel ? "Sign out" : undefined} onClick={() => setRemoving(sub)}>
                        {sub.panel ? <LogOut size={16} strokeWidth={1.5} /> : <Trash2 size={16} strokeWidth={1.5} />}
                      </button>
                    </>
                  )}
                </div>
                {sub && <Usage sub={sub} />}
                {sub?.blocked && <p className="group-note">{sub.blocked}</p>}
                {sub?.announce && <p className="group-note said" dir="auto">{sub.announce}</p>}
                {platform !== "android" && (sub?.support || sub?.page) && (
                  <div className="sub-links">
                    {sub.support && <button onClick={() => void api.openPage(sub.support!).catch((e) => setError(String(e)))}>Get help</button>}
                    {sub.page && <button onClick={() => void api.openPage(sub.page!).catch((e) => setError(String(e)))}>Account page</button>}
                  </div>
                )}
                {notes.length > 0 && (
                  <ul className="notes">
                    {notes.map((n) => (
                      <li key={n.id} dir="auto">
                        <bdi>{cleanName(n.name).text}</bdi>
                      </li>
                    ))}
                  </ul>
                )}
                {open && items.length > 0 && <ul className="list">{items.map(renderItem)}</ul>}
                {/* Servers on their way: rows of the same shape, so nothing jumps when they land. */}
                {open && items.length === 0 && sub && refreshing[sub.id] && (
                  <ul className="list" aria-busy="true" aria-label="Loading servers">
                    {[0, 1, 2].map((i) => (
                      <li className="item skeleton-row" key={i}>
                        <span className="bone bone-flag" />
                        <span className="bone bone-name" style={{ width: `${[52, 38, 46][i]}%` }} />
                        <span className="bone bone-ping" />
                      </li>
                    ))}
                  </ul>
                )}
              </section>
            );
          })}
          </div>
        </main>
      </div>
      {/* Phones: a tap beside or just above the bar isn't for the server behind it. */}
      {platform === "android" && pageIndex !== 0 && <div className="pages-guard" aria-hidden="true" />}
      {platform === "android" && (
        <nav className="pages" role="tablist" onTouchMove={dragTabs} onTouchEnd={dropTabs} onTouchCancel={dropTabs} inert={login !== null || removing !== null || removingProfile !== null || sharing !== null || !!lostProfile || !!signIn || resetting || stopsTraining || (accountOpen && accounts.length > 0)}>
          {/* One highlight that slides to the open page, so quick taps can't leave two lit. */}
          <span className="pages-thumb" aria-hidden="true" style={{ transform: `translateX(${(dragAt ?? tabAt ?? pageIndex) * 100}%)` }} />
          {(
            [
              ["connection", "Connection", Shield],
              ["profiles", "Profiles", List],
              ["settings", "Settings", Settings2],
            ] as const
          ).map(([id, label, Icon]) => {
            const index = id === "settings" ? 2 : id === "profiles" ? 1 : 0;
            const on = (dragAt ?? tabAt ?? pageIndex) === index;
            return (
              <button
                key={id}
                role="tab"
                data-page={id}
                aria-selected={on}
                onClick={() => {
                  if (index !== aim.current) openPage(index);
                }}
              >
                <Icon size={22} strokeWidth={1.5} />
                <span>{label}</span>
              </button>
            );
          })}
        </nav>
      )}
    </div>
  );
}
