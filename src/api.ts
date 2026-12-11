import { invoke } from "@tauri-apps/api/core";

export type Kind = "v2ray" | "openvpn";

export interface Profile {
  id: string;
  name: string;
  kind: Kind;
  protocol: string;
  server: string | null;
}

export type Status =
  | { state: "disconnected" }
  | { state: "connected"; profile_id: string; since: number };

export const api = {
  listProfiles: () => invoke<Profile[]>("list_profiles"),
  importProfile: (input: string) => invoke<Profile>("import_profile", { input }),
  removeProfile: (id: string) => invoke<void>("remove_profile", { id }),
  connect: (id: string) => invoke<Status>("connect", { id }),
  disconnect: () => invoke<Status>("disconnect"),
  status: () => invoke<Status>("status"),
};
