/** The panel's version, and a newer one it can update to. */
export interface UpdateInfo {
  version: string;
  supported: boolean;
  latest: string | null;
  available: boolean;
  /** A newer panel is downloaded and ready to install. */
  ready: boolean;
  busy: boolean;
  error: string | null;
  care: Care;
}

/** How a critical update of the panel is going. */
export interface Care {
  /** The newest version, when this panel is missing something critical. */
  critical: string | null;
  /** The question that's open. `browser` is set when admins can't be reached, and `why` says it. */
  ask: { id: string; version: string; shown: number; browser: boolean; why: string | null } | null;
  /** Admins signed in to Leonida. */
  admins: number;
  /** The address is one admins can be asked over safely. */
  private: boolean;
  /** Browsers that get notifications. */
  browsers: number;
  updating: boolean;
  failed: string | null;
  last: { version: string; update: boolean; by: string; at: number } | null;
}

export type CriticalAction = "install" | "warn" | "ignore";
export type Role = "user" | "admin";

export interface Server {
  id: number;
  name: string;
  config: string;
  users: number;
  /** Bytes everyone together may use on it, or null for no limit. */
  data_limit: number | null;
  /** Bytes used on it, as Leonida reported them. */
  used: number;
  /** The OpenVPN login Leonida signs in with. Passwords aren't sent back. */
  login_username: string;
  has_login_password: boolean;
  has_key_password: boolean;
  /** Leonida may download updates while connected through it. */
  updates: boolean;
  /** Leonida asks each person for their own OpenVPN username and password. */
  ask_login: boolean;
  /** What Leonida shows beside it: "flag:de", a symbol's name, or empty for the flag its name suggests. */
  icon: string;
  /** Where the panel reaches this server's xray API, to count there. */
  api: string;
  /** The inbound's tag, or empty to find it by the link's port. */
  inbound: string;
  /** Only one person may have it, like a WireGuard file with one key. */
  single: boolean;
  /** How counting on the server went last time, or for another panel, how keeping its accounts in step went. */
  counting: { ok: true; people: number } | { ok: false; error: string } | null;
  /** Another panel the server is, like Marzban. Secrets aren't sent back. */
  remote: RemoteView | null;
  /** The panel's own xray runs it: its inbound's id on the Xray page. */
  own: number | null;
  /** The panel runs it as WireGuard or OpenVPN: its id on the VPN page. */
  tunnel: number | null;
  /** People reach it through the panel. */
  relay: boolean;
  /** The panel's ports for it, one for each server address it has. */
  relay_ports: number[];
  /** Settings send every server through the panel. */
  relay_all: boolean;
  /** It follows a flow of other servers. */
  smart: boolean;
  /** A smart server that only works in Leonida, disguised where it can be. */
  only: boolean;
}

/** A server in a flow: one of the panel's, or the one a "Make a server" block keeps. */
export type ServerRef = number | { made: string };

export type Ask =
  | { test: "answers"; servers: ServerRef[]; not: boolean }
  | { test: "ping"; servers: ServerRef[]; op: "under" | "over"; ms: number }
  | { test: "unreachable"; servers: ServerRef[]; people: number; minutes: number }
  | { test: "time"; from: string; to: string }
  | { test: "device"; device: "phone" | "computer" }
  | { test: "data"; op: "under" | "over"; gb: number };
export type AskKind = Ask["test"];

export type Block =
  | { type: "connected" }
  | { type: "every"; minutes: number }
  | { type: "connect"; servers: ServerRef[]; how: "fastest" | "listed" | "random" }
  | { type: "if"; match: "all" | "any"; asks: Ask[] }
  | { type: "repeat"; times: number }
  | { type: "wait"; seconds: number }
  | { type: "tell"; text: string }
  | { type: "make"; name: string; like: number | null; spec: InboundSpec; from: number; to: number; people: number; minutes: number };

export type FlowNode = Block & { id: string; x: number; y: number };

export interface Flow {
  nodes: FlowNode[];
  /** Lines from a block's way out to another block. */
  edges: { from: string; out: string; to: string }[];
}

/** How the timed part of a flow went last. */
export interface FlowRun {
  at: number;
  path: string[];
  notes: string[];
}

export interface SmartInfo {
  flow: Flow;
  /** The server each "Make a server" block keeps now. */
  made: Record<string, number>;
  last: FlowRun | null;
}

/** What's wrong with a flow, and in which block. */
export class FlowError extends Error {
  constructor(
    message: string,
    public node: string | null,
  ) {
    super(message);
  }
}

/** Everything about an inbound on the panel's own xray. Fields that don't
 * apply to its protocol, transport or security are ignored. */
export interface InboundSpec {
  protocol: string;
  transport: string;
  security: string;
  flow: string;
  method: string;
  server_key: string;
  header: string;
  path: string;
  host: string;
  service_name: string;
  multi_mode: boolean;
  xhttp_mode: string;
  seed: string;
  sni: string;
  alpn: string;
  fingerprint: string;
  cert: string;
  /** Left empty to keep the saved one. */
  key: string;
  cert_file: string;
  key_file: string;
  pin: boolean;
  target: string;
  server_names: string;
  /** Left empty to keep the saved one, or to make one. */
  private_key: string;
  public_key: string;
  short_ids: string;
  spider_x: string;
  obfs_password: string;
  masquerade: string;
  sniffing: boolean;
  proxy_protocol: boolean;
  link_address: string;
  link_port: number | null;
  link_sni: string;
  link_host: string;
  extra: string;
}

export interface OwnInbound {
  id: number;
  server_id: number;
  port: number;
  name: string | null;
  spec: InboundSpec;
  has_private_key: boolean;
  has_key: boolean;
  /** Its share link, with a placeholder where each person's key goes. */
  link: string;
}

export interface OwnInfo {
  /** The address people reach the panel's xray at. */
  host: string;
  xray: { version: string | null; running: boolean; error: string | null };
  options: {
    protocols: string[];
    transports: string[];
    securities: string[];
    ss_methods: string[];
    kcp_headers: string[];
    xhttp_modes: string[];
    fingerprints: string[];
  };
  inbounds: OwnInbound[];
}

/** Every setting of a WireGuard or OpenVPN server the panel runs. Empty means the usual. */
export interface TunnelSpec {
  address: string;
  dns: string;
  mtu: number | null;
  full_tunnel: boolean;
  routes: string;
  client_to_client: boolean;
  keepalive: number | null;
  link_address: string;
  link_port: number | null;
  preshared: boolean;
  proto: string;
  ciphers: string;
  auth: string;
  tls: string;
  tls_min: string;
  mssfix: number | null;
  max_clients: number | null;
  many_devices: boolean;
  server_extra: string;
  client_extra: string;
}

export interface Tunnel {
  id: number;
  server_id: number;
  kind: "wireguard" | "openvpn";
  port: number;
  name: string | null;
  spec: TunnelSpec;
  /** People who may use it now. */
  people: number;
  running: boolean;
  error: string | null;
  public_key: string | null;
}

export interface TunnelInfo {
  host: string;
  /** What the machine lets the panel do. */
  rights: { linux: boolean; net_admin: boolean; tun: boolean; forward: boolean };
  options: { kinds: string[]; ciphers: string[]; auths: string[]; tls: string[]; defaults: TunnelSpec };
  tunnels: Tunnel[];
}

export interface TunnelInput {
  kind: string;
  name: string;
  port: number;
  spec: TunnelSpec;
}

export interface InboundInput {
  name: string;
  port: number;
  spec: InboundSpec;
}

export interface ApiKey {
  id: number;
  name: string;
  /** The key's last four characters. */
  hint: string;
  can_write: boolean;
  created: number;
  last_used: number | null;
}

/** The panels Leonida Panel can make accounts on. */
export const PANELS = [
  { id: "leonida", name: "Leonida Panel" },
  { id: "marzban", name: "Marzban" },
  { id: "pasarguard", name: "PasarGuard" },
  { id: "marzneshin", name: "Marzneshin" },
  { id: "3x-ui", name: "3x-ui" },
  { id: "x-ui", name: "x-ui" },
  { id: "hiddify", name: "Hiddify" },
  { id: "s-ui", name: "s-ui" },
] as const;

export type PanelKind = (typeof PANELS)[number]["id"];

export interface RemoteView {
  kind: PanelKind;
  address: string;
  username: string;
  has_password: boolean;
  has_token: boolean;
  /** Inbounds, groups or services people get, comma separated. Empty for all. */
  inbounds: string;
  /** Where subscriptions are, for panels whose API doesn't say. */
  sub: string;
  insecure: boolean;
}

export interface RemoteInput {
  kind: PanelKind;
  address: string;
  username: string;
  /** Left out to keep the saved one. */
  password?: string;
  token?: string;
  inbounds: string;
  sub: string;
  insecure: boolean;
}

/** What a server is: the other panel's name, or its link's protocol. */
export function serverKind(s: Server): string {
  if (s.smart) return "Smart";
  if (s.remote) return PANELS.find((p) => p.id === s.remote?.kind)?.name ?? "Panel";
  return protocolOf(s.config);
}

export interface ServerInput {
  name: string;
  config: string;
  data_limit: number | null;
  login_username: string;
  /** Left out to keep the saved one; empty removes it. */
  login_password?: string;
  key_password?: string;
  updates: boolean;
  ask_login?: boolean;
  icon?: string;
  api: string;
  inbound: string;
  single: boolean;
  /** People reach it through the panel. */
  relay?: boolean;
  remote?: RemoteInput;
}

export interface User {
  id: number;
  username: string;
  note: string;
  enabled: boolean;
  /** Unix seconds, or null for no end. */
  expire: number | null;
  /** The ones given to them, without those in their packs. */
  servers: number[];
  packs: number[];
  data_limit: number | null;
  used: number;
  /** Admins are asked about the panel's critical updates, in their Leonida. */
  role: Role;
}

/** Servers given to people together. */
export interface Pack {
  id: number;
  name: string;
  icon: string;
  servers: number[];
  users: number[];
}

export type PackInput = Omit<Pack, "id">;

/** Every server in someone's list, those from their packs too. */
export function serversOf(u: { servers: number[]; packs: number[] }, packs: Pack[]) {
  return new Set([...u.servers, ...packs.filter((p) => u.packs.includes(p.id)).flatMap((p) => p.servers)]);
}

export interface UserInput {
  username: string;
  password?: string;
  note: string;
  enabled: boolean;
  expire: number | null;
  servers: number[];
  packs: number[];
  data_limit: number | null;
  role?: Role;
}

export interface PanelSettings {
  name: string;
  address: string;
  /** Bytes all users together may use, or null for no limit. */
  data_limit: number | null;
  /** Bytes everyone used. Read only. */
  used?: number;
  /** Who counts data: Leonida, or each server's xray. */
  counting: Counting;
  /** Leonida may share a connection with the person's paired devices and the network. */
  sharing?: boolean;
  /** Every server goes through the panel, except those the panel runs. */
  relay_all?: boolean;
  /** The address people's apps reach the panel's xray at. Read only here. */
  own_host?: string;
  /** What the panel is for. */
  mode?: Mode;
  /** What happens with the panel's critical updates. */
  critical?: CriticalAction;
  critical_download?: boolean;
}

export type Counting = "client" | "server";

/** Host: the panel runs the servers. Middle: it passes people on to servers from elsewhere. */
export type Mode = "host" | "middle" | "both";

/** Protocols whose servers can count each person's data themselves. */
export function canCount(config: string): boolean {
  return /^(vless|vmess|trojan):\/\//i.test(config.trim());
}

export interface Status {
  setup: boolean;
  signed_in: boolean;
  name: string;
}

export class SignedOut extends Error {}

/** Requests under way, for the bar along the top. */
let pending = 0;
const watchers = new Set<(busy: boolean) => void>();
export function onBusy(f: (busy: boolean) => void): () => void {
  watchers.add(f);
  return () => void watchers.delete(f);
}
function track(step: 1 | -1) {
  const was = pending > 0;
  pending += step;
  if (was !== pending > 0) watchers.forEach((f) => f(pending > 0));
}

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  track(1);
  try {
    return await send<T>(method, path, body);
  } finally {
    track(-1);
  }
}

async function send<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api${path}`, {
    method,
    headers: body === undefined ? {} : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
    credentials: "same-origin",
  });
  const data = await res.json().catch(() => ({}));
  if (res.status === 401 && !path.startsWith("/login")) throw new SignedOut(data.error ?? "Sign in again");
  if (!res.ok && "node" in data) throw new FlowError(data.error, data.node);
  if (!res.ok) throw new Error(data.error ?? `The panel answered ${res.status}`);
  return data as T;
}

export const api = {
  status: () => call<Status>("GET", "/status"),
  update: () => call<UpdateInfo>("GET", "/update"),
  downloadUpdate: () => call<{ version: string }>("POST", "/update/download"),
  installUpdate: () => call<{ version: string }>("POST", "/update/install"),
  answerUpdate: (id: string, update: boolean) => call("POST", "/update/answer", { id, update }),
  pushKey: () => call<{ key: string }>("GET", "/push"),
  addPush: (endpoint: string) => call("POST", "/push", { endpoint }),
  tryPush: () => call("POST", "/push/try"),
  checkCode: (code: string) => call("POST", "/setup/code", { code }),
  setup: (s: { code: string; username: string; password: string; name: string; address: string; mode: Mode }) => call("POST", "/setup", s),
  login: (username: string, password: string) => call("POST", "/login", { username, password }),
  logout: () => call("POST", "/logout"),
  changePassword: (current: string, password: string) => call("POST", "/password", { current, password }),
  settings: () => call<PanelSettings>("GET", "/settings"),
  saveSettings: (s: PanelSettings) => call<PanelSettings>("PUT", "/settings", s),
  servers: () => call<Server[]>("GET", "/servers"),
  addServer: (name: string, config: string, single = false) => call<{ id: number }>("POST", "/servers", { name, config, single }),
  addRemote: (name: string, remote: RemoteInput) => call<{ id: number }>("POST", "/servers", { name, remote }),
  updateServer: (id: number, s: ServerInput) => call("PUT", `/servers/${id}`, s),
  resetUsage: (kind: "users" | "servers", id: number) => call("POST", `/${kind}/${id}/reset`),
  smart: (id: number) => call<SmartInfo>("GET", `/smart/${id}`),
  /** `make` makes its servers too, one for each way in. */
  addSmart: (name: string, icon: string, only: boolean, make: boolean) => call<{ id: number }>("POST", "/smart", { name, icon, only, make }),
  setSmartOnly: (id: number, only: boolean) => call("PUT", `/smart/${id}/only`, { only }),
  saveSmart: (id: number, flow: Flow) => call("PUT", `/smart/${id}`, { flow }),
  runSmart: (id: number) => call<{ last: FlowRun | null }>("POST", `/smart/${id}/run`),
  removeServer: (id: number) => call("DELETE", `/servers/${id}`),
  packs: () => call<Pack[]>("GET", "/packs"),
  addPack: (p: PackInput) => call<{ id: number }>("POST", "/packs", p),
  updatePack: (id: number, p: PackInput) => call("PUT", `/packs/${id}`, p),
  removePack: (id: number) => call("DELETE", `/packs/${id}`),
  users: () => call<User[]>("GET", "/users"),
  addUser: (u: UserInput) => call<{ id: number }>("POST", "/users", u),
  updateUser: (id: number, u: UserInput) => call("PUT", `/users/${id}`, u),
  removeUser: (id: number) => call("DELETE", `/users/${id}`),
  userSub: (id: number) => call<{ path: string; url: string }>("GET", `/users/${id}/sub`),
  renewSub: (id: number) => call<{ path: string; url: string }>("POST", `/users/${id}/sub/renew`),
  own: () => call<OwnInfo>("GET", "/own"),
  setOwnHost: (host: string) => call<{ host: string }>("PUT", "/own/host", { host }),
  addInbound: (i: InboundInput) => call<{ id: number }>("POST", "/own/inbounds", i),
  updateInbound: (id: number, i: InboundInput) => call("PUT", `/own/inbounds/${id}`, i),
  core: () => call<{ core: string; default: string }>("GET", "/own/core"),
  xrayLogs: () => call<{ lines: string[] }>("GET", "/own/logs"),
  setCore: (core: string) => call<{ core: string }>("PUT", "/own/core", { core }),
  removeInbound: (id: number) => call("DELETE", `/own/inbounds/${id}`),
  tunnels: () => call<TunnelInfo>("GET", "/tunnels"),
  addTunnel: (t: TunnelInput) => call<{ id: number }>("POST", "/tunnels", t),
  updateTunnel: (id: number, t: TunnelInput) => call("PUT", `/tunnels/${id}`, t),
  removeTunnel: (id: number) => call("DELETE", `/tunnels/${id}`),
  tunnelLogs: (id: number) => call<{ lines: string[] }>("GET", `/tunnels/${id}/logs`),
  keys: () => call<ApiKey[]>("GET", "/keys"),
  addKey: (name: string, can_write: boolean) => call<{ id: number; key: string }>("POST", "/keys", { name, can_write }),
  removeKey: (id: number) => call("DELETE", `/keys/${id}`),
};

/** Whether other V2Ray apps can use a server, from a subscription link. */
export function forV2Ray(s: Server) {
  return !!s.smart || !!s.remote || /^(vless|vmess|trojan|ss|hysteria2|hy2|tuic|wireguard):\/\/\S+$/i.test(s.config.trim());
}

/** The kind of server, read from its link or profile. */
export function protocolOf(config: string): string {
  const c = config.trim();
  const scheme = c.match(/^([a-z0-9]+):\/\//i)?.[1]?.toLowerCase();
  if (scheme === "https" || scheme === "http") return "Subscription";
  const names: Record<string, string> = { vless: "VLESS", vmess: "VMess", trojan: "Trojan", ss: "Shadowsocks", hysteria2: "Hysteria 2", hy2: "Hysteria 2", tuic: "TUIC", wireguard: "WireGuard", wg: "WireGuard" };
  if (scheme) return names[scheme] ?? scheme;
  if (isWireGuardFile(c)) return "WireGuard";
  return "OpenVPN";
}

/** A wg-quick file, with an [Interface] and a [Peer]. */
export function isWireGuardFile(text: string): boolean {
  return /^\s*\[interface\]/im.test(text) && /^\s*\[peer\]/im.test(text);
}

/** A name from the link's fragment, or a VMess link's own name. */
export function nameFromConfig(config: string): string {
  const c = config.trim();
  if (/^https?:\/\//i.test(c)) {
    try {
      return new URL(c).hostname;
    } catch {
      return "";
    }
  }
  if (/^vmess:\/\//i.test(c) && !c.includes("#")) {
    try {
      const raw = c.slice(8).replace(/-/g, "+").replace(/_/g, "/");
      const json = JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(raw), (ch) => ch.charCodeAt(0))));
      if (typeof json.ps === "string") return json.ps.trim();
    } catch {
      /* not JSON */
    }
  }
  const hash = c.split("#")[1];
  if (!hash || config.includes("\n")) return "";
  try {
    return decodeURIComponent(hash.replace(/\+/g, " ")).trim();
  } catch {
    return hash.trim();
  }
}

/** The link that opens Leonida's sign-in with this panel and user filled in. */
export function signInLink(address: string, username: string): string {
  const q = new URLSearchParams({ panel: address, user: username });
  return `leonida://login?${q}`;
}

export function randomPassword(): string {
  // No look-alikes, so it can be read out loud.
  const chars = "abcdefghjkmnpqrstuvwxyzABCDEFGHJKMNPQRSTUVWXYZ23456789";
  const bytes = crypto.getRandomValues(new Uint8Array(14));
  return Array.from(bytes, (b) => chars[b % chars.length]).join("");
}

export function daysLeft(expire: number | null): number | null {
  if (!expire) return null;
  return Math.ceil((expire * 1000 - Date.now()) / 86_400_000);
}

/**
 * Pasted text or a file, read the way Leonida reads it: an OpenVPN profile is
 * one server, and anything else is every share link found in it.
 */
export function readServers(text: string, fileName?: string): { name: string; config: string }[] {
  const t = text.replace(/^\uFEFF/, "").trim();
  if (!t) return [];
  const base = fileName?.replace(/\.(ovpn|conf|txt)$/i, "") ?? "";
  if (isWireGuardFile(t)) return [{ name: base || "WireGuard", config: t }];
  if (/^\s*remote\s/m.test(t)) return [{ name: base || "OpenVPN", config: t }];
  // Subscription links stand on a line of their own.
  const subs = t.match(/^https?:\/\/\S+$/gim) ?? [];
  const links = [...subs, ...(t.match(/\b(?:vless|vmess|trojan|ss|wireguard|wg):\/\/[^\s"'<>,]+/gi) ?? [])];
  return [...new Set(links)].map((config, i) => ({ config, name: nameFromConfig(config) || `${protocolOf(config)} ${i + 1}` }));
}

const GB = 1024 ** 3;

/** Bytes as people read them: 820 MB, 1.2 GB, 15 GB. */
export function formatBytes(n: number) {
  if (n < 1024 ** 2) return `${Math.round(n / 1024)} KB`;
  if (n < GB) return `${Math.round(n / 1024 ** 2)} MB`;
  const g = n / GB;
  return `${g < 10 ? g.toFixed(1).replace(/\.0$/, "") : Math.round(g)} GB`;
}

/** A limit typed in GB, as bytes; empty for none. */
export function limitFromGb(text: string): number | null | undefined {
  const t = text.trim().replace(",", ".");
  if (!t) return null;
  const n = Number(t);
  return Number.isFinite(n) && n > 0 ? Math.round(n * GB) : undefined;
}

export const limitToGb = (bytes: number | null) => (bytes ? String(+(bytes / GB).toFixed(2)) : "");
