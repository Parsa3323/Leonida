import { Channel, invoke } from "@tauri-apps/api/core";

export type Kind = "v2ray" | "openvpn";

export interface Profile {
  id: string;
  name: string;
  kind: Kind;
  protocol: string;
  host: string | null;
  port: number | null;
  subscription_id: string | null;
  /** Its share link, or an OpenVPN profile's text. */
  raw: string;
  /** The panel doesn't let others use it. */
  panel_no_share?: boolean;
  /** The icon a panel's owner chose: "flag:de" or a symbol's name. */
  panel_icon?: string;
  /** Goes through this paired device's connection. */
  paired_device?: string;
  /** Set on a panel's smart server, whose `protocol` is "smart". */
  smart?: { members: Profile[] };
}

export interface Subscription {
  id: string;
  name: string;
  url: string;
  upload: number | null;
  download: number | null;
  total: number | null;
  /** Unix seconds; null or 0 means no expiry. */
  expire: number | null;
  updated_at: number;
  /** The username, when this is an account on a Leonida Panel. */
  panel?: string | null;
  /** A message from who runs its panel. */
  announce?: string;
  /** Where to get help, and the subscription's own page. */
  support?: string;
  page?: string;
  /** How often its panel asks to be refreshed, in hours. */
  every?: number;
  /** Why the panel gives no servers right now, like a used-up data limit. */
  blocked?: string | null;
}

export interface Snapshot {
  profiles: Profile[];
  subscriptions: Subscription[];
}

export type Status =
  | { state: "disconnected" }
  | { state: "connected"; profile_id: string; since: number; warning: string | null; tunnel: boolean; via: string | null };

/** What the tests of a server found. */
export interface SafetyReport {
  /** Out of 10. Null if nothing could be loaded through it. */
  score: number | null;
  /** `fine` is null when it couldn't be told. */
  tests: { name: string; fine: boolean | null }[];
  /** The country it came out in, and the one its name says. */
  exit: string | null;
  said: string | null;
  at: number;
}

export type TunnelMode = "proxy" | "all" | "only" | "except";

export interface AppRule {
  id: string;
  name: string;
  /** A small PNG, base64. */
  icon: string | null;
}

export interface Settings {
  mode: TunnelMode;
  apps: AppRule[];
  dns: string[];
  mtu: number;
  /** Change the app choice and system proxy while connected. */
  live_changes: boolean;
  /** Phones: the connection as a live update on the lock screen and in the status bar. */
  battery_saver: boolean;
  both: boolean;
  both_smart: boolean;
  /** Phones: apps can't use the internet without the VPN, from connecting until disconnecting. */
  block_outside: boolean;
  /** Load something small through the server after connecting, to see that it works. */
  check_server: boolean;

  launch: boolean;
  auto_connect: boolean;
  reconnect: boolean;
  on_close: "tray" | "quit";
  auto_update: boolean;
  /** Get the versions that come out for testing too. */
  early: boolean;
  refresh_hours: number;
  info_entries: "notes" | "servers" | "hidden";
  user_agent: string;
  ping_secs: number;
  sort_by_ping: boolean;
  /** Leonida's own model sorts them instead. */
  sort_smart: boolean;
  /** Send what sorting saw to train the model, without saying who. */
  train_ai: boolean;
  /** Test each server that's connected to, and score how safe it looks. Shown for attacks, from 6 out of 10 down, or always. */
  security: "off" | "low" | "medium" | "max";
  /** Which addresses go through the server: all, "only" those in `ranges`, or all "except" those. */
  ranges_mode: "" | "only" | "except";
  ranges: string[];
  /** Leo-v1.5 was here once, and turned on what uses it. */
  leo_came: boolean;
  mtu_raised: boolean;

  system_proxy: boolean;
  bypass: string[];
  socks_port: number;
  http_port: number;
  udp: boolean;
  share: boolean;
  share_port: number;
  share_user: string;
  share_password: string;
  /** Paired devices may use the connection. */
  share_paired: boolean;

  lan_direct: boolean;
  country: string;
  block_ads: boolean;
  block_quic: boolean;
  block_bittorrent: boolean;
  direct: string[];
  tunneled: string[];
  blocked: string[];

  sniff: boolean;
  mux: boolean;
  mux_streams: number;
  mux_quic: "reject" | "allow" | "skip";
  fragment: boolean;
  fragment_packets: string;
  fragment_length: string;
  fragment_delay: string;
  noise: boolean;
  noise_length: string;
  noise_delay: string;
  fingerprint: string;
  domain_strategy: string;
  log_level: string;

  ovpn_routes: boolean;
  ovpn_protocol: string;
  ovpn_timeout: number;
  ovpn_dns: boolean;
  ovpn_only_dns: boolean;
  ovpn_ipv6: boolean;
  ovpn_tls: string;
  ovpn_old_ciphers: boolean;
  ovpn_old_certs: boolean;
  ovpn_compress: string;
  ovpn_dco: boolean;
  ovpn_mtu: number;
  ovpn_mss: number;
  ovpn_ping: number;
  ovpn_ping_restart: number;
  ovpn_renew: number;
  ovpn_proxy: string;
  ovpn_verb: number;
  ovpn_extra: string;
  wg_mtu: number;
  wg_keepalive: number;
  wg_ipv6: boolean;
  wg_dns: boolean;
}

export interface Credentials {
  username: string;
  password: string;
  key_password: string;
}

/** `connect` rejects with this when the profile needs a login first. */
export interface LoginRequest {
  login: boolean;
  key: boolean;
  username: string;
  message: string | null;
}

export const isLoginRequest = (e: unknown): e is LoginRequest =>
  typeof e === "object" && e !== null && "login" in e && "key" in e;

export interface UpdateState {
  /** 0 to 1 over all running downloads, null when there are none. */
  progress: number | null;
  ready: boolean;
  /** Phones: a newer Leonida, found but not downloaded. */
  version?: string | null;
  /** Phones: the download waits until it's tapped again. */
  paused?: boolean;
  /** Phones: the download stopped on an error, and goes on from there when tapped. */
  failed?: boolean;
  /** An update that can't wait: it downloads and installs by itself. */
  critical?: { version: string; stage: CriticalStage; level: CriticalLevel } | null;
}

/** "block": no connecting until it's installed. "quarantine": no internet at all but for the update. */
export type CriticalLevel = "install" | "block" | "quarantine";
export type CriticalStage = "looking" | "downloading" | "retrying" | "waiting" | "installing" | "allow" | "tap" | "failed";

export interface Ping {
  id: string;
  ms: number | null;
}


/** Leo-v1.5, which downloads on its own. */
export interface ModelState {
  name: string;
  /** One that works is here, maybe an older one. */
  here: boolean;
  /** This version's own is here. */
  newest: boolean;
  percent: number;
  waits: "mobile" | "vpn" | "internet" | null;
  error: string | null;
}

/** Whether a panel should install its critical update. */
export interface PanelQuestion {
  /** The account it is for. */
  sub: string;
  id: string;
  version: string;
  panel: string;
}

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (settings: Settings) => invoke<void>("set_settings", { settings }),
  /** Put the app choice and system proxy into effect now. False when that needs connecting again. */
  applyLive: () => invoke<boolean>("apply_live"),
  defaultSettings: () => invoke<Settings>("default_settings"),
  openLogs: () => invoke<void>("open_logs"),
  /** A page or chat a subscription's panel gave. */
  openPage: (url: string) => invoke<void>("open_page_of", { url }),
  listApps: () => invoke<AppRule[]>("list_apps"),
  getState: () => invoke<Snapshot>("get_state"),
  importText: (input: string, name?: string) => invoke<Profile[]>("import_text", { input, name: name ?? null }),
  removeProfile: (id: string) => invoke<void>("remove_profile", { id }),
  addSubscription: (url: string) => invoke<Snapshot>("add_subscription", { url }),
  refreshSubscription: (id: string) => invoke<Snapshot>("refresh_subscription", { id }),
  panelLogin: (address: string, username: string, password: string, id?: string) =>
    invoke<Snapshot>("panel_login", { address, username, password, id: id ?? null }),
  panelPassword: (id: string, current: string, password: string) => invoke<void>("panel_password", { id, current, password }),
  takeLink: () => invoke<string | null>("take_link"),
  removeSubscription: (id: string) => invoke<Snapshot>("remove_subscription", { id }),
  /** Resolves once every server has answered or timed out. */
  /** Every profile, or one subscription's. */
  pingAll: (onPing: (p: Ping) => void, subscription: string | null = null) =>
    invoke<void>("ping_all", { onPing: new Channel<Ping>(onPing), subscription }),
  connect: (id: string, credentials: Credentials | null = null, save = false) =>
    invoke<Status>("connect", { id, credentials, save }),
  forgetLogin: (id: string) => invoke<void>("forget_login", { id }),
  ready: () => invoke<void>("ready"),
  updateState: () => invoke<UpdateState>("update_state"),
  /** Phones: look for a new Leonida now. The pill at the top shows what it finds. */
  checkUpdate: () => invoke<void>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  downloadUpdate: () => invoke<void>("download_update"),
  pauseUpdate: () => invoke<void>("pause_update"),
  /** Bring the window back from the tray. */
  showWindow: () => invoke<void>("show_window"),
  /** Phones: the hotspot's address, when it's on. */
  /** Phones: the battery in words while Leonida saves it, or "". */
  saving: () => invoke<string>("saving"),
  /** Phones: bytes carried so far, each way. */
  traffic: () => invoke<{ down: number; up: number } | null>("traffic"),
  /** Phones: the same over the last two minutes, oldest first. `ago` is in ms. */
  trail: () => invoke<{ ago: number; down: number; up: number }[]>("trail"),
  /** Everything is blocked now, as the VPN isn't on. */
  held: () => invoke<boolean>("held"),
  hotspotAddress: () => invoke<string | null>("hotspot_address"),
  /** Phones: what a QR code says, once the camera sees one, and the way to stop looking. */
  scanQr: () => invoke<string>("scan_qr"),
  /** Phones: a QR code from a picture picked in the gallery. */
  scanImage: () => invoke<string>("scan_image"),
  stopScan: () => invoke<void>("stop_scan"),
  /** Phones: the file opened with Leonida from another app, once. */
  openedFile: () => invoke<{ name: string; text: string; data?: string }>("opened_file"),
  /** Saves servers to Downloads, behind a password. Returns where. */
  exportProfiles: (ids: string[], password: string, logins: boolean) => invoke<string>("export_profiles", { ids, password, logins }),
  /** Adds the servers of such a file, given as base64. `known` were here already. */
  importFile: (data: string, password: string) => invoke<{ added: Profile[]; known: number }>("import_file", { data, password }),
  /** Phones: the server picked here, for the widgets and the tile, and the one picked in a widget. */
  pickServer: (id: string) => invoke<void>("pick_server", { id }),
  pickedServer: () => invoke<string | null>("picked_server"),
  /** Phones: the shortcut Leonida was opened with from its icon, once. */
  /** Phones: these servers' countries, by profile, for those that can be told. */
  findCountries: (ids: string[]) => invoke<Record<string, string>>("find_countries", { ids }),
  /** Tests the server in use. `said` is the country its name tells. */
  checkSafety: (said: string | null) => invoke<SafetyReport>("check_safety", { said }),
  safetyReports: () => invoke<Record<string, SafetyReport>>("safety_reports"),
  /** Phones: the country the connection comes out in. */
  exitCountry: () => invoke<string | null>("exit_country"),
  /** Questions from panels about their critical updates, after looking again. */
  panelAsks: () => invoke<PanelQuestion[]>("panel_asks"),
  panelAnswer: (sub: string, id: string, update: boolean) => invoke<void>("panel_answer", { sub, id, update }),
  /** A chain of these servers, first to last. */
  addChain: (ids: string[], name: string) => invoke<Profile>("add_chain", { ids, name }),
  /** How good each server is likely to be, 0 to 100. Empty unless Advanced server sorting is on and its model is here. */
  rankServers: () => invoke<Record<string, number>>("rank_servers"),
  /** Those a computer could use together. */
  networks: () => invoke<string[]>("networks"),
  /** The picked model. "model" tells when it changes. It's downloaded on its own. */
  modelState: () => invoke<ModelState | null>("model_state"),
  /** Tries again now. */
  getModel: () => invoke<void>("get_model"),
  takeShortcut: () => invoke<string | null>("take_shortcut"),
  /** Phones: LeoShare over NFC. Returns how NFC is. */
  leoShare: (what: "state" | "offer" | "stop" | "settings" | "fast" | "calm", name = "", text = "") => invoke<"none" | "off" | "on">("leo_share", { what, name, text }),
  /** Whether other devices on the same network can be reached. Newer phones ask the person first. */
  nearDevices: (what: "ask" | "state" | "settings") => invoke<"on" | "off">("near_devices", { what }),
  /** Phones: a picture of the page as it is now, as base64. It never leaves the page. */
  leoShot: () =>
    new Promise<string>((done, failed) => {
      const w = window as unknown as { leoShot?: (data: string) => void };
      const late = window.setTimeout(() => failed(new Error("No picture")), 900);
      w.leoShot = (data) => {
        clearTimeout(late);
        delete w.leoShot;
        if (data) done(data);
        else failed(new Error("No picture"));
      };
      invoke("leo_share", { what: "shot", name: "", text: "" }).catch(failed);
    }),
  /** Computers: a phone on this network sharing Leonida's connection. */
  findPhone: () => invoke<NearbyPhone | null>("find_phone"),
  getPairing: () => invoke<PairingView>("get_pairing"),
  /** Shows a code for another device to type. */
  openPairing: () => invoke<string>("open_pairing"),
  pairingStatus: () => invoke<{ code: string | null; paired: string | null }>("pairing_status"),
  closePairing: () => invoke<void>("close_pairing"),
  pairDevice: (address: string, port: number, code: string) => invoke<PairingView>("pair_device", { address, port, code }),
  forgetDevice: (id: string) => invoke<PairingView>("forget_device", { id }),
  renameDevice: (name: string) => invoke<PairingView>("rename_device", { name }),
  /** Leonida on other devices on this network: paired ones, and ones showing a code. */
  findDevices: (pairedOnly: boolean) => invoke<NearbyDevice[]>("find_devices", { pairedOnly }),
  /** Paired devices using this one's connection now. */
  devicesUsing: () => invoke<{ id: string; name: string }[]>("devices_using"),
  /** Stops sharing with a paired device until Leonida restarts; takes effect on the next connect. */
  stopSharingWith: (id: string) => invoke<void>("stop_sharing_with", { id }),
  /** A profile through a paired device's connection, to connect to. */
  throughDevice: (d: NearbyDevice) => invoke<Profile>("through_device", { id: d.id, address: d.address, port: d.port, server: d.server ?? "" }),
  /** `hold`: another connection follows, so what's blocked stays blocked. */
  disconnect: (hold = false) => invoke<Status>("disconnect", { hold }),
  status: () => invoke<Status>("status"),
};

export function formatBytes(n: number) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return `${n >= 100 || i === 0 ? Math.round(n) : n.toFixed(1)} ${units[i]}`;
}

/** Remaining data in bytes, or null when the subscription doesn't report a cap. */
export function dataLeft(s: Subscription) {
  if (!s.total) return null;
  return Math.max(0, s.total - (s.upload ?? 0) - (s.download ?? 0));
}

/** Whole days until expiry, or null when there is none. */
export function daysLeft(s: Subscription, now = Date.now()) {
  if (!s.expire) return null;
  return Math.max(0, Math.ceil((s.expire * 1000 - now) / 86_400_000));
}

/** Leonida on a phone, sharing its connection over the hotspot. */
export interface PairingView {
  /** This device's name. */
  name: string;
  devices: { id: string; name: string; added: number }[];
}

export interface NearbyDevice {
  id: string;
  name: string;
  address: string;
  /** The server it's connected to, while it shares. */
  server: string | null;
  /** Where its connection is shared, while it shares. */
  port: number | null;
  /** It's showing a code, and pairing on this port. */
  pairing: number | null;
  paired: boolean;
}

export interface NearbyPhone {
  address: string;
  port: number;
  device: string;
  server: string;
  auth: boolean;
}
