export interface Server {
  id: number;
  name: string;
  config: string;
  users: number;
}

export interface User {
  id: number;
  username: string;
  note: string;
  enabled: boolean;
  /** Unix seconds, or null for no end. */
  expire: number | null;
  servers: number[];
}

export interface UserInput {
  username: string;
  password?: string;
  note: string;
  enabled: boolean;
  expire: number | null;
  servers: number[];
}

export interface PanelSettings {
  name: string;
  address: string;
}

export interface Status {
  setup: boolean;
  signed_in: boolean;
  name: string;
}

export class SignedOut extends Error {}

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api${path}`, {
    method,
    headers: body === undefined ? {} : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
    credentials: "same-origin",
  });
  const data = await res.json().catch(() => ({}));
  if (res.status === 401 && !path.startsWith("/login")) throw new SignedOut(data.error ?? "Sign in again");
  if (!res.ok) throw new Error(data.error ?? `The panel answered ${res.status}`);
  return data as T;
}

export const api = {
  status: () => call<Status>("GET", "/status"),
  setup: (code: string, username: string, password: string) => call("POST", "/setup", { code, username, password }),
  login: (username: string, password: string) => call("POST", "/login", { username, password }),
  logout: () => call("POST", "/logout"),
  changePassword: (current: string, password: string) => call("POST", "/password", { current, password }),
  settings: () => call<PanelSettings>("GET", "/settings"),
  saveSettings: (s: PanelSettings) => call<PanelSettings>("PUT", "/settings", s),
  servers: () => call<Server[]>("GET", "/servers"),
  addServer: (name: string, config: string) => call("POST", "/servers", { name, config }),
  updateServer: (id: number, name: string, config: string) => call("PUT", `/servers/${id}`, { name, config }),
  removeServer: (id: number) => call("DELETE", `/servers/${id}`),
  users: () => call<User[]>("GET", "/users"),
  addUser: (u: UserInput) => call<{ id: number }>("POST", "/users", u),
  updateUser: (id: number, u: UserInput) => call("PUT", `/users/${id}`, u),
  removeUser: (id: number) => call("DELETE", `/users/${id}`),
};

/** The kind of server, read from its link or profile. */
export function protocolOf(config: string): string {
  const c = config.trim();
  const scheme = c.match(/^([a-z0-9]+):\/\//i)?.[1]?.toLowerCase();
  const names: Record<string, string> = { vless: "VLESS", vmess: "VMess", trojan: "Trojan", ss: "Shadowsocks" };
  if (scheme) return names[scheme] ?? scheme;
  return "OpenVPN";
}

/** A name from the link's fragment, when it has one. */
export function nameFromConfig(config: string): string {
  const hash = config.trim().split("#")[1];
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
