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
}

export interface Snapshot {
  profiles: Profile[];
  subscriptions: Subscription[];
}

export type Status =
  | { state: "disconnected" }
  | { state: "connected"; profile_id: string; since: number; warning: string | null; tunnel: boolean };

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
}

export interface Ping {
  id: string;
  ms: number | null;
}

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (settings: Settings) => invoke<void>("set_settings", { settings }),
  listApps: () => invoke<AppRule[]>("list_apps"),
  getState: () => invoke<Snapshot>("get_state"),
  importText: (input: string) => invoke<Profile[]>("import_text", { input }),
  removeProfile: (id: string) => invoke<void>("remove_profile", { id }),
  addSubscription: (url: string) => invoke<Snapshot>("add_subscription", { url }),
  refreshSubscription: (id: string) => invoke<Snapshot>("refresh_subscription", { id }),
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
  installUpdate: () => invoke<void>("install_update"),
  disconnect: () => invoke<Status>("disconnect"),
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
