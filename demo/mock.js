// Stands in for Leonida's desktop side, so the real interface runs in a page.
// Nothing here connects anywhere.
(() => {
  if (!localStorage.getItem("last")) localStorage.setItem("last", "a");
  const P = (id, name, protocol, port, host, sub) => ({ id, name, kind: protocol === "openvpn" ? "openvpn" : "v2ray", protocol, host, port, subscription_id: sub });
  const profiles = [
    P("o", "Office", "openvpn", 1194, "vpn.example.com", null),
    P("a", "🇩🇪 Frankfurt", "vless", 443, "fra.example.net", "s1"),
    P("b", "🇳🇱 Amsterdam", "vless", 443, "ams.example.net", "s1"),
    P("c", "🇬🇧 London", "vmess", 443, "lon.example.net", "s1"),
    P("d", "🇫🇷 Paris", "trojan", 443, "par.example.net", "s1"),
    P("e", "🇫🇮 Helsinki", "vless", 8443, "hel.example.net", "s1"),
    P("f", "🇺🇸 New York", "ss", 8388, "nyc.example.net", "s1"),
    P("g", "🇯🇵 Tokyo", "vless", 443, "tyo.example.net", "s1"),
  ];
  const ms = { o: 24, a: 31, b: 38, c: 46, d: 43, e: 57, f: 112, g: 238 };
  const now = (Date.now() / 1000) | 0;
  const state = { profiles, subscriptions: [{ id: "s1", name: "Example", url: "https://sub.example.net/x", upload: 2.1e9, download: 29.4e9, total: 100 * 1073741824, expire: now + 86400 * 21 + 500, updated_at: Date.now() }] };
  let settings = { mode: "proxy", apps: [{ id: "Discord", name: "Discord", icon: null }, { id: "steam", name: "Steam", icon: null }], dns: ["1.1.1.1", "8.8.8.8"], mtu: 1500, launch: false, auto_connect: false, reconnect: false, on_close: "tray", auto_update: true, refresh_hours: 0, user_agent: "", ping_secs: 3, system_proxy: true, socks_port: 10808, http_port: 10809, udp: true, share: false, share_port: 10810, share_user: "", share_password: "", share_paired: true, lan_direct: true, country: "", block_ads: false, block_quic: false, block_bittorrent: false, direct: [], tunneled: [], blocked: [], sniff: true, mux: false, mux_streams: 8, fragment: false, fragment_packets: "tlshello", fragment_length: "100-200", fragment_delay: "10-20", fingerprint: "", domain_strategy: "AsIs", log_level: "warning", ovpn_routes: false, ovpn_protocol: "", ovpn_timeout: 60, ovpn_dns: false, ovpn_block_dns: false, ovpn_ipv6: true, ovpn_tls: "", ovpn_old_ciphers: false, ovpn_old_certs: false, ovpn_compress: "", ovpn_dco: true, ovpn_mtu: 0, ovpn_mss: 0, ovpn_ping: 0, ovpn_ping_restart: 0, ovpn_renew: 0, ovpn_proxy: "", ovpn_verb: 3, ovpn_extra: "", wg_mtu: 0, wg_keepalive: 0, wg_ipv6: true, wg_dns: true, bypass: ["localhost", "127.*", "10.*", "172.16.*", "192.168.*"] };
  const defaults = { ...settings, apps: [] };
  let status = { state: "disconnected" };
  const wait = (t) => new Promise((r) => setTimeout(r, t));
  let n = 0;
  const callbacks = {};
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback(f) { const i = ++n; callbacks[i] = f; return i; },
    unregisterCallback() {},
    async invoke(cmd, args) {
      switch (cmd) {
        case "get_state": return state;
        case "refresh_subscription": await wait(900); state.subscriptions[0].updated_at = Date.now(); return state;
        case "status": return status;
        case "get_pairing": return { name: "Your computer", devices: [{ id: "ph", name: "Galaxy S25", added: Math.floor(Date.now() / 1000) - 86400 * 3 }] };
        case "open_pairing": case "pairing_status": await wait(200); if (cmd === "open_pairing") return "482913"; return { code: "482913", paired: null };
        case "close_pairing": return null;
        case "find_devices": return [{ id: "ph", name: "Galaxy S25", address: "192.168.1.23", server: "Frankfurt", port: 10813, pairing: null, paired: true }];
        case "pair_device": case "through_device": case "rename_device": case "forget_device": throw "This is a preview";
        case "get_settings": return settings;
        case "default_settings": return defaults;
        case "set_settings": settings = args.settings; return null;
        case "list_apps": return [["msedge", "Microsoft Edge"], ["Code", "Visual Studio Code"], ["steam", "Steam"], ["Discord", "Discord"], ["obs64", "OBS Studio"]].map(([id, name]) => ({ id, name, icon: null }));
        case "update_state": return { progress: null, ready: false };
        case "connect": {
          await wait(1400);
          status = { state: "connected", profile_id: args.id, since: Date.now(), warning: null, tunnel: settings.mode !== "proxy" };
          return status;
        }
        case "disconnect": await wait(300); status = { state: "disconnected" }; return status;
        case "ping_all": {
          const ch = args.onPing;
          const id = ch.id ?? +String(ch).replace("__CHANNEL__:", "");
          const list = profiles.filter((p) => !args.subscription || p.subscription_id === args.subscription);
          await Promise.all(list.map(async (p, k) => {
            await wait(300 + ms[p.id] * 4 + Math.random() * 300);
            callbacks[id]?.({ index: k, message: { id: p.id, ms: Math.round(ms[p.id] * (0.9 + Math.random() * 0.2)) } });
          }));
          return null;
        }
        case "import_text": case "add_subscription": case "panel_login": await wait(600); throw "This is a preview. Get Leonida to add your own servers";
        case "remove_profile": case "remove_subscription": throw "This is a preview";
        default: return null;
      }
    },
  };
})();
