//! What the user chose on the settings page.

use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

/// What goes through the tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Apps that follow the system proxy. With V2Ray, the only one without
    /// admin rights.
    #[default]
    Proxy,
    All,
    /// Only `Settings::apps`.
    Only,
    /// All but `Settings::apps`.
    Except,
}

/// What closing the window does.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnClose {
    /// Stay in the tray, connected or not. Saved settings may still say
    /// "connected", which once meant only while connected.
    #[default]
    #[serde(alias = "connected")]
    Tray,
    Quit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct App {
    /// How xray recognizes it: a program's file name without `.exe`, or a
    /// folder ending in a slash.
    pub id: String,
    pub name: String,
    /// A small PNG, base64.
    pub icon: Option<String>,
}

/// The largest packet in the tunnel. Nothing on a phone sees a cable from here,
/// so larger ones only mean fewer of them, and less battery.
const MTU: u32 = if cfg!(target_os = "android") {
    8000
} else {
    1500
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub apps: Vec<App>,
    /// Name servers for the tunnel.
    pub dns: Vec<Ipv4Addr>,
    pub mtu: u32,
    /// Change `mode`, `apps` and the system proxy while connected, without
    /// connecting again.
    pub live_changes: bool,
    /// Phones: use less when the battery is low, and disconnect and close when
    /// it's nearly empty.
    pub battery_saver: bool,
    /// The server's connections go over two networks, like Wi-Fi and mobile
    /// data, or a computer's Wi-Fi and cable.
    pub both: bool,
    /// Each over the one it should be done first on, rather than in turns.
    pub both_smart: bool,
    /// From connecting until the user disconnects, apps can't use the internet
    /// without the VPN, also while it drops or changes servers.
    pub block_outside: bool,

    // General
    /// Start with the computer, in the tray.
    pub launch: bool,
    /// Connect to the last server on start. The page does this.
    pub auto_connect: bool,
    /// Connect again when the connection drops. The page does this.
    pub reconnect: bool,
    /// After connecting, load something small through the server, and say so
    /// when nothing comes back.
    pub check_server: bool,
    pub on_close: OnClose,
    pub auto_update: bool,
    /// The versions that come out for testing too.
    pub early: bool,
    /// Hours between subscription refreshes, 0 for only on start. The page
    /// does this.
    pub refresh_hours: u32,
    /// What to do with the entries a subscription sends that are only
    /// information, like what's left: "notes" under its name, "servers" in
    /// its list like the rest, or "hidden".
    pub info_entries: String,
    /// What to call Leonida when fetching subscriptions. Empty for the usual.
    pub user_agent: String,
    /// Seconds before a test counts as a timeout.
    pub ping_secs: u64,
    /// Put the fastest servers first after a test. The page and the servers
    /// widget do this, and the saved order stays as it is.
    pub sort_by_ping: bool,
    /// Put the servers likely to work best first instead, as Leonida's own
    /// model sees it (see `rank`).
    pub sort_smart: bool,
    /// Send what sorting saw, without saying who or which servers, to train the
    /// model with (see `lesson`).
    pub train_ai: bool,
    /// Test each server that's connected to, score how safe it looks (see
    /// `safety`) and say so: "low" for attacks, "medium" from 6 out of 10
    /// down, "max" always, or "off".
    pub security: String,
    /// Which addresses go through the server: "" for all of them, "only" those
    /// in `ranges`, or all "except" those.
    pub ranges_mode: String,
    pub ranges: Vec<String>,
    /// Leo-v1.5 was here once, and turned on what uses it.
    pub leo_came: bool,
    /// Phones: `mtu` was raised once to the larger one, see [`Settings::raise_mtu`].
    pub mtu_raised: bool,

    // Proxy
    pub system_proxy: bool,
    /// Addresses the system proxy leaves alone.
    pub bypass: Vec<String>,
    pub socks_port: u16,
    pub http_port: u16,
    pub udp: bool,
    /// Let other devices on the network use the tunnel.
    pub share: bool,
    pub share_port: u16,
    pub share_user: String,
    pub share_password: String,
    /// Paired devices may use the connection.
    pub share_paired: bool,
    /// Filled in at each connect: the paired devices to take, if any.
    #[serde(skip)]
    pub paired: Option<crate::pairing::Share>,

    // Sites
    /// Local network addresses skip the tunnel.
    pub lan_direct: bool,
    /// Sites in this country skip the tunnel: `ir`, `cn`, `ru` or empty.
    pub country: String,
    pub block_ads: bool,
    pub block_quic: bool,
    pub block_bittorrent: bool,
    /// Sites and addresses.
    pub direct: Vec<String>,
    pub tunneled: Vec<String>,
    pub blocked: Vec<String>,

    // V2Ray
    /// Read site names from the traffic.
    pub sniff: bool,
    pub mux: bool,
    pub mux_streams: u32,
    /// What QUIC does with mux: `reject` so browsers go without it, `allow`,
    /// or `skip` to go beside it.
    pub mux_quic: String,
    pub fragment: bool,
    /// `tlshello`, or a range of packets like `1-3`.
    pub fragment_packets: String,
    /// Bytes, like `100-200`.
    pub fragment_length: String,
    /// Milliseconds, like `10-20`.
    pub fragment_delay: String,
    /// Something without meaning goes first, to servers over UDP.
    pub noise: bool,
    /// Bytes, like `10-20`.
    pub noise_length: String,
    /// Milliseconds, like `10-16`.
    pub noise_delay: String,
    /// The browser to look like. Empty for the link's.
    pub fingerprint: String,
    pub domain_strategy: String,
    pub log_level: String,

    // OpenVPN
    /// The profile and its server decide what goes through, not `mode`.
    pub ovpn_routes: bool,
    /// `udp`, `tcp` or empty for what the profile says.
    pub ovpn_protocol: String,
    /// Seconds to connect.
    pub ovpn_timeout: u64,
    /// Use `dns` rather than the server's.
    pub ovpn_dns: bool,
    /// Windows only: with all apps tunneled, only ask name servers inside.
    pub ovpn_only_dns: bool,
    pub ovpn_ipv6: bool,
    /// `1.0`, `1.2`, `1.3` or empty.
    pub ovpn_tls: String,
    pub ovpn_old_ciphers: bool,
    pub ovpn_old_certs: bool,
    /// `no`, `asym`, `yes` or empty.
    pub ovpn_compress: String,
    /// The fast path in the system's kernel.
    pub ovpn_dco: bool,
    // 0 for OpenVPN's own choice.
    pub ovpn_mtu: u32,
    pub ovpn_mss: u32,
    pub ovpn_ping: u32,
    pub ovpn_ping_restart: u32,
    pub ovpn_renew: u32,
    /// `http://host:port` or `socks5://host:port`.
    pub ovpn_proxy: String,
    pub ovpn_verb: u32,
    /// More options, one per line.
    pub ovpn_extra: String,

    // WireGuard
    /// 0 for the profile's, or 1420.
    pub wg_mtu: u32,
    /// Seconds between keepalives. 0 for the profile's.
    pub wg_keepalive: u32,
    /// Use the tunnel's IPv6 address when the profile has one.
    pub wg_ipv6: bool,
    /// Look names up at the profile's DNS servers rather than `dns`.
    pub wg_dns: bool,
}

impl Settings {
    /// What happens with servers is kept, for the options that go by it.
    pub fn remembers(&self) -> bool {
        self.intelligent() || self.checks_safety()
    }

    /// Phones used 1500 before, which took about twice the processor's work.
    /// Once, as it may be picked again.
    pub fn raise_mtu(&mut self) {
        if !self.mtu_raised && self.mtu == 1500 {
            self.mtu = MTU;
        }
        self.mtu_raised = true;
    }

    pub fn checks_safety(&self) -> bool {
        self.security != "off"
    }

    pub fn intelligent(&self) -> bool {
        self.sort_by_ping && self.sort_smart
    }

    /// `block_outside` counts. Not while some apps are meant to go without the
    /// tunnel, which on a computer is so unless it takes them all.
    pub fn blocks_outside(&self) -> bool {
        self.block_outside
            && !matches!(self.mode, Mode::Only | Mode::Except)
            && (cfg!(mobile) || (self.mode == Mode::All && !self.ovpn_routes))
            && !crate::ranges::chosen(self)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: Mode::default(),
            apps: Vec::new(),
            dns: vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)],
            mtu: MTU,
            live_changes: false,
            battery_saver: true,
            both: false,
            both_smart: false,
            block_outside: false,
            launch: false,
            auto_connect: false,
            reconnect: false,
            check_server: true,
            on_close: OnClose::default(),
            auto_update: true,
            early: false,
            refresh_hours: 0,
            info_entries: "notes".into(),
            user_agent: String::new(),
            ping_secs: 3,
            sort_by_ping: true,
            sort_smart: false,
            train_ai: true,
            security: "low".into(),
            ranges_mode: String::new(),
            ranges: Vec::new(),
            leo_came: false,
            mtu_raised: false,
            system_proxy: true,
            bypass: ["localhost", "127.*", "10.*", "172.16.*", "192.168.*"]
                .map(String::from)
                .to_vec(),
            socks_port: 10808,
            http_port: 10809,
            udp: true,
            share: false,
            share_port: 10810,
            share_user: String::new(),
            share_password: String::new(),
            share_paired: true,
            paired: None,
            lan_direct: true,
            country: String::new(),
            block_ads: false,
            block_quic: false,
            block_bittorrent: false,
            direct: Vec::new(),
            tunneled: Vec::new(),
            blocked: Vec::new(),
            sniff: true,
            mux: false,
            mux_streams: 8,
            mux_quic: "reject".into(),
            fragment: false,
            fragment_packets: "tlshello".into(),
            fragment_length: "100-200".into(),
            fragment_delay: "10-20".into(),
            noise: false,
            noise_length: "10-20".into(),
            noise_delay: "10-16".into(),
            fingerprint: String::new(),
            domain_strategy: "AsIs".into(),
            log_level: "warning".into(),
            ovpn_routes: false,
            ovpn_protocol: String::new(),
            ovpn_timeout: 60,
            ovpn_dns: false,
            ovpn_only_dns: true,
            ovpn_ipv6: true,
            ovpn_tls: String::new(),
            ovpn_old_ciphers: false,
            ovpn_old_certs: false,
            ovpn_compress: String::new(),
            ovpn_dco: true,
            wg_mtu: 0,
            wg_keepalive: 0,
            wg_ipv6: true,
            wg_dns: true,
            ovpn_mtu: 0,
            ovpn_mss: 0,
            ovpn_ping: 0,
            ovpn_ping_restart: 0,
            ovpn_renew: 0,
            ovpn_proxy: String::new(),
            ovpn_verb: 3,
            ovpn_extra: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_packet_is_raised_only_once() {
        let mut old: Settings = serde_json::from_str(r#"{"mtu":1500}"#).unwrap();
        old.raise_mtu();
        assert_eq!(old.mtu, MTU);
        old.mtu = 1500;
        old.raise_mtu();
        assert_eq!(old.mtu, 1500);
        let mut own: Settings = serde_json::from_str(r#"{"mtu":1400}"#).unwrap();
        own.raise_mtu();
        assert_eq!(own.mtu, 1400);
    }

    #[test]
    fn closing_keeps_it_in_the_tray() {
        let old: OnClose = serde_json::from_str(r#""connected""#).unwrap();
        assert_eq!(old, OnClose::Tray);
        assert_eq!(Settings::default().on_close, OnClose::Tray);
    }

    #[test]
    fn blocks_only_with_every_app_in_the_tunnel() {
        let with = |mode| Settings {
            block_outside: true,
            mode,
            ..Settings::default()
        };
        assert!(with(Mode::All).blocks_outside() && !with(Mode::Proxy).blocks_outside());
        assert!(!with(Mode::Only).blocks_outside() && !with(Mode::Except).blocks_outside());
        assert!(!Settings::default().blocks_outside());
    }

    #[test]
    fn keeps_what_an_older_leonida_saved() {
        let s: Settings =
            serde_json::from_str(r#"{"mode":"except","apps":[],"dns":["9.9.9.9"]}"#).unwrap();
        assert_eq!(s.mode, Mode::Except);
        assert_eq!(s.dns, [Ipv4Addr::new(9, 9, 9, 9)]);
        assert_eq!((s.socks_port, s.auto_update), (10808, true));
    }
}
