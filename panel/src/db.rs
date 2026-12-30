//! The panel's data: one owner, their servers, and the users who get them.
//! Everything lives in one SQLite file.

use crate::flow::{Flow, Ref};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub struct Db(Connection);

#[derive(Serialize)]
pub struct Server {
    pub id: i64,
    pub name: String,
    pub config: String,
    pub users: i64,
    /// Bytes everyone together may use on it, or none for no limit.
    pub data_limit: Option<i64>,
    /// Bytes used on it, as Leonida reported them.
    pub used: i64,
    /// The OpenVPN login Leonida signs in with, so people don't type it.
    /// The passwords never leave the panel for the owner's page.
    pub login_username: String,
    pub has_login_password: bool,
    pub has_key_password: bool,
    /// Leonida may download its updates while connected through it.
    pub updates: bool,
    /// Leonida asks each person for their own OpenVPN username and password.
    pub ask_login: bool,
    /// What Leonida shows beside it: "flag:de", a symbol's name, or empty
    /// for the flag its name suggests.
    pub icon: String,
    /// Where the panel reaches this server's xray API, to count on the server.
    pub api: String,
    /// The inbound's tag there, or empty to find it by the link's port.
    pub inbound: String,
    /// Only one person may have it, like a WireGuard file with one key.
    pub single: bool,
    /// Another panel the server is, like Marzban, with no secrets.
    pub remote: Option<crate::remote::View>,
    /// The panel's own xray runs it: the inbound's id there.
    pub own: Option<i64>,
    /// The panel runs it as a WireGuard or OpenVPN server: its id there.
    pub tunnel: Option<i64>,
    /// People reach it through the panel.
    pub relay: bool,
    /// The panel's ports for it, one for each server address it has.
    pub relay_ports: Vec<u16>,
    /// Settings send every server through the panel.
    pub relay_all: bool,
    /// It follows a flow of other servers.
    pub smart: bool,
    /// A smart server that only works in Leonida, disguised where it can be.
    pub only: bool,
}

/// What's set on a server besides its name and config. A password left out
/// stays as it is; an empty one is removed.
#[derive(Deserialize, Default)]
pub struct ServerExtra {
    #[serde(default)]
    pub data_limit: Option<i64>,
    #[serde(default)]
    pub login_username: String,
    #[serde(default)]
    pub login_password: Option<String>,
    #[serde(default)]
    pub key_password: Option<String>,
    #[serde(default)]
    pub updates: bool,
    #[serde(default)]
    pub ask_login: bool,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub api: String,
    #[serde(default)]
    pub inbound: String,
    #[serde(default)]
    pub single: bool,
    /// People reach it through the panel.
    #[serde(default)]
    pub relay: bool,
}

impl Settings {
    /// The address people's apps reach this machine at: the one written on
    /// the Xray or VPN page, or else the host of the panel's own address.
    pub fn host(&self) -> String {
        if !self.own_host.is_empty() {
            return self.own_host.clone();
        }
        let from_address = self
            .address
            .split_once("://")
            .map_or(self.address.as_str(), |(_, rest)| rest)
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        // Without its port, and an IPv6 address without its brackets.
        let host = match from_address.strip_prefix('[') {
            Some(rest) => rest.split(']').next().unwrap_or(""),
            None => from_address
                .rsplit_once(':')
                .map_or(from_address, |(h, _)| h),
        };
        host.to_string()
    }
}

/// A server as Leonida gets it.
pub struct GivenServer {
    pub id: i64,
    pub name: String,
    pub config: String,
    pub login: Option<(String, String, String)>,
    pub updates: bool,
    pub icon: String,
    /// People reach it through the panel.
    pub relay: bool,
    /// Given to the person itself, not only through a smart server.
    pub direct: bool,
    /// A smart server's flow, or none.
    pub flow: Option<Flow>,
    /// A smart server that only works in Leonida.
    pub only: bool,
}

#[derive(Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub note: String,
    pub enabled: bool,
    /// Unix seconds, or none for no end.
    pub expire: Option<i64>,
    /// The ones given to them, without those in their packs.
    pub servers: Vec<i64>,
    pub packs: Vec<i64>,
    /// Bytes they may use in all, or none for no limit.
    pub data_limit: Option<i64>,
    pub used: i64,
    /// "user", or "admin": Leonida asks them about the panel's critical updates.
    pub role: String,
}

#[derive(Deserialize)]
pub struct UserInput {
    pub username: String,
    /// Left out to keep the current one.
    pub password: Option<String>,
    #[serde(default)]
    pub note: String,
    pub enabled: bool,
    pub expire: Option<i64>,
    #[serde(default)]
    pub servers: Vec<i64>,
    /// Left out to keep the ones they have, as scripts from before packs do.
    #[serde(default)]
    pub packs: Option<Vec<i64>>,
    #[serde(default)]
    pub data_limit: Option<i64>,
    /// Left out to keep the one they have.
    #[serde(default)]
    pub role: Option<String>,
}

/// Servers given to people together. A change to it reaches everyone with it.
#[derive(Serialize)]
pub struct Pack {
    pub id: i64,
    pub name: String,
    pub icon: String,
    pub servers: Vec<i64>,
    /// Who has it.
    pub users: Vec<i64>,
}

#[derive(Deserialize)]
pub struct PackInput {
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub servers: Vec<i64>,
    /// Left out to keep who has it.
    #[serde(default)]
    pub users: Option<Vec<i64>>,
}

/// Gives someone a pack. The servers in it they had on their own now come
/// from the pack, so taking one out of the pack takes it from them too.
fn give_pack(t: &rusqlite::Transaction, user: i64, pack: i64) -> rusqlite::Result<()> {
    let new = t.execute(
        "INSERT OR IGNORE INTO user_packs (user_id, pack_id)
         SELECT u.id, p.id FROM users u, packs p WHERE u.id = ?1 AND p.id = ?2",
        [user, pack],
    )?;
    if new > 0 {
        t.execute(
            "DELETE FROM user_servers WHERE user_id = ?1 AND server_id IN
               (SELECT server_id FROM pack_servers WHERE pack_id = ?2)",
            [user, pack],
        )?;
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    /// Shown in the app as the name of the server list.
    pub name: String,
    /// Where users reach the panel, for sign-in links.
    pub address: String,
    /// Bytes all users together may use, or none for no limit.
    #[serde(default)]
    pub data_limit: Option<i64>,
    /// Bytes used by everyone, as Leonida reported them.
    #[serde(default, skip_deserializing)]
    pub used: i64,
    /// Who counts data: "client", Leonida reports it, or "server", each
    /// server's xray counts it.
    #[serde(default = "client")]
    pub counting: String,
    /// The address people reach the panel's own xray at: a domain or an IP.
    #[serde(default)]
    pub own_host: String,
    /// Leonida may share a connection to this panel's servers with the
    /// person's paired devices and the network.
    #[serde(default = "yes")]
    pub sharing: bool,
    /// Every server people are given goes through the panel, except those
    /// the panel runs itself.
    #[serde(default)]
    pub relay_all: bool,
    /// What the panel is for: "host", it runs the servers; "middle", it
    /// passes people on to servers from elsewhere; or "both".
    #[serde(default = "both")]
    pub mode: String,
    /// What happens with a critical update of the panel: "install", on its
    /// own; "warn", an admin is asked; or "ignore".
    #[serde(default = "warn")]
    pub critical: String,
    /// Critical updates download on their own, ready to install.
    #[serde(default)]
    pub critical_download: bool,
}

fn warn() -> String {
    "warn".into()
}

fn both() -> String {
    "both".into()
}

fn yes() -> bool {
    true
}

fn client() -> String {
    "client".into()
}

/// A server the panel counts on, and who may use it now.
pub struct Counted {
    pub id: i64,
    pub config: String,
    pub api: String,
    pub inbound: String,
    /// (user id, key) of each person who may use it now.
    pub people: Vec<(i64, String)>,
    /// Run by the panel's own xray, which always counts.
    pub own: bool,
}

/// A new key for a person, in the form VLESS and VMess take.
pub fn new_key() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("no randomness");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex::encode(b);
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

/// What may still be used, checked on every refresh and report.
pub struct Allowance {
    /// Why nothing may be used, if so.
    pub blocked: Option<&'static str>,
    pub limit: Option<i64>,
    pub used: i64,
}

/// An account the panel made on another panel.
pub struct RemoteAccount {
    pub user: i64,
    pub account: crate::remote::Account,
    /// Bytes it had used there when last read.
    pub used: i64,
    /// What it was last set to, to tell when it must change.
    pub state: String,
}

pub enum Table {
    Users,
    Servers,
}

pub enum Who {
    Owner,
    User(i64),
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Db> {
        let c = Connection::open(path)?;
        c.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS owner (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 username TEXT NOT NULL,
                 password TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS settings (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 name TEXT NOT NULL,
                 address TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS servers (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 config TEXT NOT NULL,
                 created INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS users (
                 id INTEGER PRIMARY KEY,
                 username TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 password TEXT NOT NULL,
                 note TEXT NOT NULL DEFAULT '',
                 enabled INTEGER NOT NULL DEFAULT 1,
                 expire INTEGER,
                 created INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS user_servers (
                 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                 server_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                 PRIMARY KEY (user_id, server_id)
             );
             CREATE TABLE IF NOT EXISTS sessions (
                 token TEXT PRIMARY KEY,
                 user_id INTEGER REFERENCES users(id) ON DELETE CASCADE,
                 created INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS remote_accounts (
                 server_id INTEGER NOT NULL,
                 user_id INTEGER NOT NULL,
                 name TEXT NOT NULL,
                 reference TEXT NOT NULL DEFAULT '',
                 sub TEXT NOT NULL DEFAULT '',
                 used INTEGER NOT NULL DEFAULT 0,
                 state TEXT NOT NULL DEFAULT '',
                 PRIMARY KEY (server_id, user_id)
             );
             CREATE TABLE IF NOT EXISTS relay_ports (
                 server_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                 target TEXT NOT NULL,
                 port INTEGER NOT NULL UNIQUE,
                 PRIMARY KEY (server_id, target)
             );
             CREATE TABLE IF NOT EXISTS own_inbounds (
                 id INTEGER PRIMARY KEY,
                 server_id INTEGER NOT NULL UNIQUE REFERENCES servers(id) ON DELETE CASCADE,
                 kind TEXT NOT NULL,
                 port INTEGER NOT NULL UNIQUE,
                 sni TEXT NOT NULL DEFAULT '',
                 private_key TEXT NOT NULL DEFAULT '',
                 public_key TEXT NOT NULL DEFAULT '',
                 short_id TEXT NOT NULL DEFAULT '',
                 path TEXT NOT NULL DEFAULT '',
                 created INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS tunnels (
                 id INTEGER PRIMARY KEY,
                 server_id INTEGER NOT NULL UNIQUE REFERENCES servers(id) ON DELETE CASCADE,
                 kind TEXT NOT NULL,
                 port INTEGER NOT NULL,
                 spec TEXT NOT NULL,
                 secrets TEXT NOT NULL,
                 created INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS tunnel_peers (
                 tunnel_id INTEGER NOT NULL REFERENCES tunnels(id) ON DELETE CASCADE,
                 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                 n INTEGER NOT NULL,
                 secret TEXT NOT NULL,
                 PRIMARY KEY (tunnel_id, user_id),
                 UNIQUE (tunnel_id, n)
             );
             CREATE TABLE IF NOT EXISTS api_keys (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 hash TEXT NOT NULL UNIQUE,
                 hint TEXT NOT NULL,
                 can_write INTEGER NOT NULL,
                 created INTEGER NOT NULL,
                 last_used INTEGER
             );
             CREATE TABLE IF NOT EXISTS smart_members (
                 smart_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                 server_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                 PRIMARY KEY (smart_id, server_id)
             );
             CREATE TABLE IF NOT EXISTS smart_made (
                 smart_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                 node TEXT NOT NULL,
                 server_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                 made INTEGER NOT NULL,
                 PRIMARY KEY (smart_id, node)
             );
             CREATE TABLE IF NOT EXISTS reach (
                 server_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                 ms INTEGER,
                 at INTEGER NOT NULL,
                 PRIMARY KEY (server_id, user_id)
             );
             CREATE TABLE IF NOT EXISTS push (
                 endpoint TEXT PRIMARY KEY,
                 created INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS packs (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 icon TEXT NOT NULL DEFAULT ''
             );
             CREATE TABLE IF NOT EXISTS pack_servers (
                 pack_id INTEGER NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
                 server_id INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                 PRIMARY KEY (pack_id, server_id)
             );
             CREATE TABLE IF NOT EXISTS user_packs (
                 user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                 pack_id INTEGER NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
                 PRIMARY KEY (user_id, pack_id)
             );
             -- Views are made again each time, as an update can change them.
             DROP VIEW IF EXISTS given;
             DROP VIEW IF EXISTS held;
             -- The servers in everyone's list: their own and their packs'.
             CREATE VIEW held AS
                 SELECT user_id, server_id FROM user_servers
                 UNION
                 SELECT u.user_id, p.server_id FROM user_packs u
                 JOIN pack_servers p ON p.pack_id = u.pack_id;
             -- Those in their smart servers too.
             CREATE VIEW given AS
                 SELECT user_id, server_id FROM held
                 UNION
                 SELECT h.user_id, m.server_id FROM held h
                 JOIN smart_members m ON m.smart_id = h.server_id;
             INSERT OR IGNORE INTO settings (id, name, address) VALUES (1, 'Leonida Panel', '');",
        )?;
        // Columns added after the first version.
        for (table, column, kind) in [
            ("users", "data_limit", "INTEGER"),
            ("users", "used", "INTEGER NOT NULL DEFAULT 0"),
            ("servers", "data_limit", "INTEGER"),
            ("servers", "used", "INTEGER NOT NULL DEFAULT 0"),
            ("settings", "data_limit", "INTEGER"),
            ("sessions", "reported", "INTEGER"),
            ("servers", "login_username", "TEXT NOT NULL DEFAULT ''"),
            ("servers", "login_password", "TEXT NOT NULL DEFAULT ''"),
            ("servers", "key_password", "TEXT NOT NULL DEFAULT ''"),
            ("servers", "updates", "INTEGER NOT NULL DEFAULT 0"),
            ("servers", "api", "TEXT NOT NULL DEFAULT ''"),
            ("servers", "inbound", "TEXT NOT NULL DEFAULT ''"),
            ("settings", "counting", "TEXT NOT NULL DEFAULT 'client'"),
            ("users", "key", "TEXT"),
            ("servers", "single", "INTEGER NOT NULL DEFAULT 0"),
            ("servers", "remote", "TEXT NOT NULL DEFAULT ''"),
            ("servers", "ask_login", "INTEGER NOT NULL DEFAULT 0"),
            ("settings", "sharing", "INTEGER NOT NULL DEFAULT 1"),
            ("servers", "icon", "TEXT NOT NULL DEFAULT ''"),
            ("servers", "relay", "INTEGER NOT NULL DEFAULT 0"),
            ("settings", "relay_all", "INTEGER NOT NULL DEFAULT 0"),
            ("settings", "mode", "TEXT NOT NULL DEFAULT 'both'"),
            ("settings", "own_host", "TEXT NOT NULL DEFAULT ''"),
            ("users", "sub", "TEXT"),
            ("servers", "flow", "TEXT NOT NULL DEFAULT ''"),
            ("own_inbounds", "spec", "TEXT NOT NULL DEFAULT ''"),
            ("settings", "own_core", "TEXT NOT NULL DEFAULT ''"),
            ("servers", "only_leonida", "INTEGER NOT NULL DEFAULT 0"),
            ("settings", "disguise", "TEXT NOT NULL DEFAULT ''"),
            ("users", "role", "TEXT NOT NULL DEFAULT 'user'"),
            ("settings", "critical", "TEXT NOT NULL DEFAULT 'warn'"),
            (
                "settings",
                "critical_download",
                "INTEGER NOT NULL DEFAULT 0",
            ),
            ("settings", "critical_last", "TEXT NOT NULL DEFAULT ''"),
            ("settings", "push_key", "TEXT NOT NULL DEFAULT ''"),
        ] {
            let has: bool = c.query_row(
                &format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = ?1"),
                [column],
                |r| r.get::<_, i64>(0).map(|n| n > 0),
            )?;
            if !has {
                c.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"))?;
            }
        }
        // What this panel's disguise is made from, so no two look the same.
        c.execute(
            "UPDATE settings SET disguise = lower(hex(randomblob(16))) WHERE disguise = ''",
            [],
        )?;
        Ok(Db(c))
    }

    pub fn has_owner(&self) -> bool {
        self.0
            .query_row("SELECT 1 FROM owner", [], |_| Ok(()))
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    pub fn set_owner(&self, username: &str, hash: &str) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT INTO owner (id, username, password) VALUES (1, ?1, ?2)
             ON CONFLICT (id) DO UPDATE SET username = ?1, password = ?2",
            params![username, hash],
        )?;
        // Every owner session ends with a new password.
        self.0
            .execute("DELETE FROM sessions WHERE user_id IS NULL", [])?;
        Ok(())
    }

    pub fn remove_owner(&self) -> rusqlite::Result<()> {
        self.0.execute("DELETE FROM owner", [])?;
        self.0
            .execute("DELETE FROM sessions WHERE user_id IS NULL", [])?;
        Ok(())
    }

    pub fn owner(&self) -> Option<(String, String)> {
        self.0
            .query_row("SELECT username, password FROM owner", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
            .ok()
            .flatten()
    }

    pub fn settings(&self) -> Settings {
        self.0
            .query_row(
                "SELECT name, address, data_limit, (SELECT COALESCE(SUM(used), 0) FROM users),
                        counting, own_host, sharing, relay_all, mode, critical, critical_download FROM settings",
                [],
                |r| {
                    Ok(Settings {
                        name: r.get(0)?,
                        address: r.get(1)?,
                        data_limit: r.get(2)?,
                        used: r.get(3)?,
                        counting: r.get(4)?,
                        own_host: r.get(5)?,
                        sharing: r.get(6)?,
                        relay_all: r.get(7)?,
                        mode: r.get(8)?,
                        critical: r.get(9)?,
                        critical_download: r.get(10)?,
                    })
                },
            )
            .unwrap_or(Settings {
                name: "Leonida Panel".into(),
                address: String::new(),
                data_limit: None,
                used: 0,
                counting: client(),
                own_host: String::new(),
                sharing: true,
                relay_all: false,
                mode: both(),
                critical: warn(),
                critical_download: false,
            })
    }

    pub fn set_settings(&self, s: &Settings) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE settings SET name = ?1, address = ?2, data_limit = ?3, counting = ?4, own_host = ?5, sharing = ?6, relay_all = ?7, mode = ?8, critical = ?9, critical_download = ?10",
            params![s.name, s.address, s.data_limit, s.counting, s.own_host, s.sharing, s.relay_all, s.mode, s.critical, s.critical_download],
        )?;
        Ok(())
    }

    // Sessions. Only a hash of each token is kept, so a copy of the
    // database can't be used to sign in.

    pub fn add_session(&self, token_hash: &str, user: Option<i64>) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT INTO sessions (token, user_id, created) VALUES (?1, ?2, ?3)",
            params![token_hash, user, now()],
        )?;
        Ok(())
    }

    pub fn session(&self, token_hash: &str) -> Option<Who> {
        let user: Option<Option<i64>> = self
            .0
            .query_row(
                "SELECT user_id FROM sessions WHERE token = ?1",
                [token_hash],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        user.map(|u| u.map_or(Who::Owner, Who::User))
    }

    pub fn end_session(&self, token_hash: &str) {
        let _ = self
            .0
            .execute("DELETE FROM sessions WHERE token = ?1", [token_hash]);
    }

    // Servers

    pub fn servers(&self) -> rusqlite::Result<Vec<Server>> {
        let mut q = self.0.prepare(
            "SELECT s.id, s.name, s.config,
                    (SELECT COUNT(*) FROM given u WHERE u.server_id = s.id),
                    s.data_limit, s.used, s.login_username, s.login_password != '',
                    s.key_password != '', s.updates, s.api, s.inbound, s.single, s.remote,
                    s.ask_login, s.icon,
                    (SELECT o.id FROM own_inbounds o WHERE o.server_id = s.id),
                    (SELECT t.id FROM tunnels t WHERE t.server_id = s.id), s.relay,
                    (SELECT GROUP_CONCAT(p.port) FROM relay_ports p WHERE p.server_id = s.id),
                    (SELECT relay_all FROM settings), s.flow != '', s.only_leonida
             FROM servers s ORDER BY s.name COLLATE NOCASE",
        )?;
        q.query_map([], |r| {
            let remote: String = r.get(13)?;
            Ok(Server {
                remote: serde_json::from_str::<crate::remote::Conf>(&remote)
                    .ok()
                    .map(|c| c.view()),
                id: r.get(0)?,
                name: r.get(1)?,
                config: r.get(2)?,
                users: r.get(3)?,
                data_limit: r.get(4)?,
                used: r.get(5)?,
                login_username: r.get(6)?,
                has_login_password: r.get(7)?,
                has_key_password: r.get(8)?,
                updates: r.get(9)?,
                api: r.get(10)?,
                inbound: r.get(11)?,
                single: r.get(12)?,
                ask_login: r.get(14)?,
                icon: r.get(15)?,
                own: r.get(16)?,
                tunnel: r.get(17)?,
                relay: r.get(18)?,
                relay_ports: {
                    let ports: Option<String> = r.get(19)?;
                    let mut p: Vec<u16> = ports
                        .unwrap_or_default()
                        .split(',')
                        .filter_map(|p| p.parse().ok())
                        .collect();
                    p.sort_unstable();
                    p
                },
                relay_all: r.get::<_, Option<bool>>(20)?.unwrap_or(false),
                smart: r.get(21)?,
                only: r.get(22)?,
            })
        })?
        .collect()
    }

    pub fn add_server(
        &self,
        name: &str,
        config: &str,
        single: bool,
        remote: Option<&crate::remote::Conf>,
    ) -> rusqlite::Result<i64> {
        let remote = remote.map(|r| serde_json::to_string(r).unwrap_or_default());
        self.0.execute(
            "INSERT INTO servers (name, config, created, single, remote) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![name, config, now(), single, remote.unwrap_or_default()],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn update_server(
        &self,
        id: i64,
        name: &str,
        config: &str,
        x: &ServerExtra,
    ) -> rusqlite::Result<bool> {
        let changed = self.0.execute(
            "UPDATE servers SET name = ?2, config = ?3, data_limit = ?4, login_username = ?5,
                updates = ?6, api = ?7, inbound = ?8, single = ?9, ask_login = ?10, icon = ?11 WHERE id = ?1",
            params![
                id,
                name,
                config,
                x.data_limit,
                x.login_username,
                x.updates,
                x.api,
                x.inbound,
                x.single,
                x.ask_login,
                x.icon
            ],
        )? > 0;
        if let Some(p) = &x.login_password {
            self.0.execute(
                "UPDATE servers SET login_password = ?2 WHERE id = ?1",
                params![id, p],
            )?;
        }
        if let Some(p) = &x.key_password {
            self.0.execute(
                "UPDATE servers SET key_password = ?2 WHERE id = ?1",
                params![id, p],
            )?;
        }
        Ok(changed)
    }

    /// Start counting a server's or user's data from nothing again.
    pub fn reset_usage(&self, table: Table, id: i64) -> rusqlite::Result<bool> {
        let sql = match table {
            Table::Users => "UPDATE users SET used = 0 WHERE id = ?1",
            Table::Servers => "UPDATE servers SET used = 0 WHERE id = ?1",
        };
        Ok(self.0.execute(sql, [id])? > 0)
    }

    pub fn remove_server(&self, id: i64) -> rusqlite::Result<bool> {
        self.0
            .execute("DELETE FROM remote_accounts WHERE server_id = ?1", [id])?;
        self.clear_relay_ports(id)?;
        Ok(self.0.execute("DELETE FROM servers WHERE id = ?1", [id])? > 0)
    }

    // Smart servers

    pub fn add_smart(&self, name: &str, icon: &str, flow: &Flow) -> rusqlite::Result<i64> {
        self.0.execute(
            "INSERT INTO servers (name, config, created, icon, flow) VALUES (?1, '', ?2, ?3, ?4)",
            params![
                name,
                now(),
                icon,
                serde_json::to_string(flow).unwrap_or_default()
            ],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    /// Has a smart server's servers work only in Leonida, or in any app.
    pub fn set_only(&self, id: i64, only: bool) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE servers SET only_leonida = ?2 WHERE id = ?1 AND flow != ''",
            params![id, only],
        )?;
        Ok(())
    }

    /// The servers in smart servers that only work in Leonida.
    pub fn only_members(&self) -> rusqlite::Result<HashSet<i64>> {
        let mut q = self.0.prepare(
            "SELECT m.server_id FROM smart_members m
             JOIN servers s ON s.id = m.smart_id WHERE s.only_leonida = 1",
        )?;
        q.query_map([], |r| r.get(0))?.collect()
    }

    pub fn flow(&self, id: i64) -> Option<Flow> {
        let text: String = self
            .0
            .query_row("SELECT flow FROM servers WHERE id = ?1", [id], |r| r.get(0))
            .ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn flows(&self) -> rusqlite::Result<Vec<(i64, Flow)>> {
        let mut q = self
            .0
            .prepare("SELECT id, flow FROM servers WHERE flow != ''")?;
        let rows: Vec<(i64, String)> = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, f)| Some((id, serde_json::from_str(&f).ok()?)))
            .collect())
    }

    /// The servers a smart server's blocks keep: by block, the server and
    /// when it was made.
    pub fn made(&self, smart: i64) -> rusqlite::Result<HashMap<String, (i64, i64)>> {
        let mut q = self
            .0
            .prepare("SELECT node, server_id, made FROM smart_made WHERE smart_id = ?1")?;
        q.query_map([smart], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
            .collect()
    }

    /// The servers people get with a flow.
    fn members(&self, smart: i64, flow: &Flow) -> rusqlite::Result<Vec<(i64, String)>> {
        let made = self
            .made(smart)?
            .into_iter()
            .map(|(n, (s, _))| (n, s))
            .collect();
        Ok(flow
            .for_apps(&made)
            .nodes
            .iter()
            .flat_map(|n| {
                n.kind.servers().into_iter().filter_map(|r| match r {
                    Ref::Id(s) => Some((s, n.id.clone())),
                    Ref::Made { .. } => None,
                })
            })
            .collect())
    }

    pub fn set_flow(&mut self, id: i64, flow: &Flow) -> rusqlite::Result<()> {
        let members = self.members(id, flow)?;
        let t = self.0.transaction()?;
        t.execute(
            "UPDATE servers SET flow = ?2 WHERE id = ?1",
            params![id, serde_json::to_string(flow).unwrap_or_default()],
        )?;
        t.execute("DELETE FROM smart_members WHERE smart_id = ?1", [id])?;
        for (s, _) in members {
            t.execute(
                "INSERT OR IGNORE INTO smart_members (smart_id, server_id)
                 SELECT ?1, id FROM servers WHERE id = ?2 AND flow = ''",
                params![id, s],
            )?;
        }
        // With a one-person server in it, it's for one person too.
        t.execute(
            "UPDATE servers SET single = EXISTS (SELECT 1 FROM smart_members m
                 JOIN servers s ON s.id = m.server_id WHERE m.smart_id = ?1 AND s.single = 1)
             WHERE id = ?1",
            [id],
        )?;
        t.commit()
    }

    pub fn set_made(&mut self, smart: i64, node: &str, server: i64) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT INTO smart_made (smart_id, node, server_id, made) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (smart_id, node) DO UPDATE SET server_id = ?3, made = ?4",
            params![smart, node, server, now()],
        )?;
        match self.flow(smart) {
            Some(flow) => self.set_flow(smart, &flow),
            None => Ok(()),
        }
    }

    /// A one-person server that this flow would give to more people, and
    /// the block it's in.
    pub fn single_shared(
        &self,
        smart: i64,
        flow: &Flow,
    ) -> rusqlite::Result<Option<(String, String)>> {
        for (server, node) in self.members(smart, flow)? {
            let shared: Option<String> = self
                .0
                .query_row(
                    "SELECT s.name FROM servers s WHERE s.id = ?1 AND s.single = 1 AND
                       (SELECT COUNT(*) FROM (
                          SELECT user_id FROM held WHERE server_id = ?2
                          UNION SELECT user_id FROM given WHERE server_id = ?1)) > 1",
                    params![server, smart],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(name) = shared {
                return Ok(Some((name, node)));
            }
        }
        Ok(None)
    }

    /// Whether someone's app reached a server, the last time it tried.
    pub fn note_reach(&self, server: i64, user: i64, ms: Option<u32>) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO reach (server_id, user_id, ms, at) VALUES (?1, ?2, ?3, ?4)",
            params![server, user, ms, now()],
        )?;
        Ok(())
    }

    /// True when at least `people` couldn't reach a server lately, and more
    /// couldn't than could.
    pub fn unreachable(&self, server: i64, people: u32, minutes: u32) -> rusqlite::Result<bool> {
        self.0.query_row(
            "SELECT COUNT(*) FILTER (WHERE ms IS NULL) >= ?2
                AND COUNT(*) FILTER (WHERE ms IS NULL) > COUNT(ms)
             FROM reach WHERE server_id = ?1 AND at > ?3",
            params![server, people, now() - i64::from(minutes) * 60],
            |r| r.get(0),
        )
    }

    // Other panels

    /// How the panel reaches the other panel a server is, if it is one.
    pub fn server_remote(&self, id: i64) -> Option<crate::remote::Conf> {
        let remote: String = self
            .0
            .query_row("SELECT remote FROM servers WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .ok()
            .flatten()?;
        serde_json::from_str(&remote).ok()
    }

    pub fn set_server_remote(&self, id: i64, conf: &crate::remote::Conf) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE servers SET remote = ?2 WHERE id = ?1",
            params![id, serde_json::to_string(conf).unwrap_or_default()],
        )?;
        Ok(())
    }

    /// Every server that is another panel.
    pub fn remote_servers(&self) -> rusqlite::Result<Vec<(i64, crate::remote::Conf)>> {
        let mut q = self
            .0
            .prepare("SELECT id, remote FROM servers WHERE remote != ''")?;
        let rows: Vec<(i64, String)> = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, c)| Some((id, serde_json::from_str(&c).ok()?)))
            .collect())
    }

    pub fn remote_ids(&self) -> rusqlite::Result<Vec<i64>> {
        let mut q = self
            .0
            .prepare("SELECT id FROM servers WHERE remote != ''")?;
        q.query_map([], |r| r.get(0))?.collect()
    }

    /// The accounts the panel made on another panel.
    pub fn remote_accounts(&self, server: i64) -> rusqlite::Result<Vec<RemoteAccount>> {
        let mut q = self.0.prepare(
            "SELECT user_id, name, reference, sub, used, state FROM remote_accounts
             WHERE server_id = ?1",
        )?;
        q.query_map([server], |r| {
            Ok(RemoteAccount {
                user: r.get(0)?,
                account: crate::remote::Account {
                    name: r.get(1)?,
                    reference: r.get(2)?,
                    sub: r.get(3)?,
                },
                used: r.get(4)?,
                state: r.get(5)?,
            })
        })?
        .collect()
    }

    /// Who should have an account on another panel, and how.
    pub fn remote_wants(&self, server: i64) -> rusqlite::Result<Vec<(i64, crate::remote::Want)>> {
        let left: bool = self.0.query_row(
            "SELECT data_limit IS NULL OR used < data_limit FROM servers WHERE id = ?1",
            [server],
            |r| r.get(0),
        )?;
        let mut q = self.0.prepare(
            "SELECT p.id, p.username, p.enabled, p.expire FROM given u
             JOIN users p ON p.id = u.user_id WHERE u.server_id = ?1",
        )?;
        let rows: Vec<(i64, String, bool, Option<i64>)> = q
            .query_map([server], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let names: HashMap<i64, String> = self
            .remote_accounts(server)?
            .into_iter()
            .map(|a| (a.user, a.account.name))
            .collect();
        let mut out = Vec::new();
        for (id, username, enabled, expire) in rows {
            let active = left
                && enabled
                && expire.is_none_or(|e| e > now())
                && self.allowance(id)?.blocked.is_none();
            out.push((
                id,
                crate::remote::Want {
                    name: names
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| crate::remote::remote_name(id, &username)),
                    active,
                    expire,
                    note: format!("Leonida Panel: {username}"),
                },
            ));
        }
        Ok(out)
    }

    pub fn save_remote_account(
        &self,
        server: i64,
        user: i64,
        a: &crate::remote::Account,
        state: &str,
    ) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT INTO remote_accounts (server_id, user_id, name, reference, sub, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (server_id, user_id) DO UPDATE SET
                 name = ?3, reference = ?4, sub = ?5, state = ?6",
            params![server, user, a.name, a.reference, a.sub, state],
        )?;
        Ok(())
    }

    pub fn drop_remote_account(&self, server: i64, user: i64) -> rusqlite::Result<()> {
        self.0.execute(
            "DELETE FROM remote_accounts WHERE server_id = ?1 AND user_id = ?2",
            params![server, user],
        )?;
        Ok(())
    }

    /// Data other panels counted: (user, server, bytes since last time,
    /// bytes in all there).
    pub fn add_remote_used(&mut self, used: &[(i64, i64, i64, i64)]) -> rusqlite::Result<()> {
        let t = self.0.transaction()?;
        for (user, server, bytes, total) in used {
            t.execute(
                "UPDATE users SET used = used + ?2 WHERE id = ?1",
                params![user, bytes],
            )?;
            t.execute(
                "UPDATE servers SET used = used + ?2 WHERE id = ?1",
                params![server, bytes],
            )?;
            t.execute(
                "UPDATE remote_accounts SET used = ?3 WHERE server_id = ?1 AND user_id = ?2",
                params![server, user, total],
            )?;
        }
        t.commit()
    }

    // Users

    pub fn users(&self) -> rusqlite::Result<Vec<User>> {
        let mut q = self.0.prepare(
            "SELECT id, username, note, enabled, expire, data_limit, used, role FROM users ORDER BY username COLLATE NOCASE",
        )?;
        let mut users: Vec<User> = q
            .query_map([], |r| {
                Ok(User {
                    id: r.get(0)?,
                    username: r.get(1)?,
                    note: r.get(2)?,
                    enabled: r.get(3)?,
                    expire: r.get(4)?,
                    servers: Vec::new(),
                    packs: Vec::new(),
                    data_limit: r.get(5)?,
                    used: r.get(6)?,
                    role: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut q = self
            .0
            .prepare("SELECT user_id, server_id FROM user_servers")?;
        let links: Vec<(i64, i64)> = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (u, s) in links {
            if let Some(user) = users.iter_mut().find(|x| x.id == u) {
                user.servers.push(s);
            }
        }
        for p in self.packs()? {
            for user in users.iter_mut().filter(|u| p.users.contains(&u.id)) {
                user.packs.push(p.id);
            }
        }
        Ok(users)
    }

    // Packs

    pub fn packs(&self) -> rusqlite::Result<Vec<Pack>> {
        let ids = |sql: &str, id: i64| -> rusqlite::Result<Vec<i64>> {
            self.0
                .prepare_cached(sql)?
                .query_map([id], |r| r.get(0))?
                .collect()
        };
        let mut q = self
            .0
            .prepare("SELECT id, name, icon FROM packs ORDER BY name COLLATE NOCASE")?;
        let mut packs: Vec<Pack> = q
            .query_map([], |r| {
                Ok(Pack {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    icon: r.get(2)?,
                    servers: Vec::new(),
                    users: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        for p in &mut packs {
            p.servers = ids(
                "SELECT server_id FROM pack_servers WHERE pack_id = ?1",
                p.id,
            )?;
            p.users = ids("SELECT user_id FROM user_packs WHERE pack_id = ?1", p.id)?;
        }
        Ok(packs)
    }

    /// Adds the pack when `id` is none. Gives none when it's gone.
    pub fn save_pack(&mut self, id: Option<i64>, p: &PackInput) -> rusqlite::Result<Option<i64>> {
        let t = self.0.transaction()?;
        let id = match id {
            Some(id) => {
                let found = t.execute(
                    "UPDATE packs SET name = ?2, icon = ?3 WHERE id = ?1",
                    params![id, p.name, p.icon],
                )?;
                if found == 0 {
                    return Ok(None);
                }
                t.execute("DELETE FROM pack_servers WHERE pack_id = ?1", [id])?;
                id
            }
            None => {
                t.execute(
                    "INSERT INTO packs (name, icon) VALUES (?1, ?2)",
                    params![p.name, p.icon],
                )?;
                t.last_insert_rowid()
            }
        };
        for s in &p.servers {
            t.execute(
                "INSERT OR IGNORE INTO pack_servers (pack_id, server_id)
                 SELECT ?1, id FROM servers WHERE id = ?2",
                [id, *s],
            )?;
        }
        if let Some(users) = &p.users {
            let had: Vec<i64> = t
                .prepare("SELECT user_id FROM user_packs WHERE pack_id = ?1")?
                .query_map([id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for u in had.iter().filter(|u| !users.contains(u)) {
                t.execute(
                    "DELETE FROM user_packs WHERE pack_id = ?1 AND user_id = ?2",
                    [id, *u],
                )?;
            }
            for u in users {
                give_pack(&t, *u, id)?;
            }
        }
        t.commit()?;
        Ok(Some(id))
    }

    pub fn remove_pack(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self.0.execute("DELETE FROM packs WHERE id = ?1", [id])? > 0)
    }

    /// The name of a one-person server among these.
    pub fn single_among(&self, servers: &[i64]) -> rusqlite::Result<Option<String>> {
        let all = self.servers()?;
        let found = all
            .into_iter()
            .find(|s| s.single && servers.contains(&s.id));
        Ok(found.map(|s| s.name))
    }

    /// The servers in the packs someone has, or in these instead.
    pub fn in_packs(&self, user: Option<i64>, packs: Option<&[i64]>) -> rusqlite::Result<Vec<i64>> {
        let theirs = |p: &Pack| match packs {
            Some(ids) => ids.contains(&p.id),
            None => user.is_some_and(|u| p.users.contains(&u)),
        };
        let all = self.packs()?;
        Ok(all
            .into_iter()
            .filter(theirs)
            .flat_map(|p| p.servers)
            .collect())
    }

    /// A one-person server among `servers` that someone other than `user`
    /// already has: (server name, their username).
    pub fn single_taken(
        &self,
        user: Option<i64>,
        servers: &[i64],
    ) -> rusqlite::Result<Option<(String, String)>> {
        // Those inside smart servers count as well.
        let mut all = servers.to_vec();
        let mut q = self
            .0
            .prepare("SELECT server_id FROM smart_members WHERE smart_id = ?1")?;
        for s in servers {
            all.extend(
                q.query_map([s], |r| r.get::<_, i64>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?,
            );
        }
        for s in all {
            let taken: Option<(String, String)> = self
                .0
                .query_row(
                    "SELECT s.name, p.username FROM servers s
                     JOIN given u ON u.server_id = s.id
                     JOIN users p ON p.id = u.user_id
                     WHERE s.id = ?1 AND s.single = 1 AND u.user_id != ?2",
                    params![s, user.unwrap_or(-1)],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if taken.is_some() {
                return Ok(taken);
            }
        }
        Ok(None)
    }

    /// Adds the user when `id` is none. `hash` is none to keep the password.
    pub fn save_user(
        &mut self,
        id: Option<i64>,
        u: &UserInput,
        hash: Option<&str>,
    ) -> rusqlite::Result<i64> {
        let t = self.0.transaction()?;
        let id = match id {
            Some(id) => {
                t.execute(
                    "UPDATE users SET username = ?2, note = ?3, enabled = ?4, expire = ?5, data_limit = ?6 WHERE id = ?1",
                    params![id, u.username, u.note, u.enabled, u.expire, u.data_limit],
                )?;
                if let Some(h) = hash {
                    t.execute(
                        "UPDATE users SET password = ?2 WHERE id = ?1",
                        params![id, h],
                    )?;
                    // A new password signs them out everywhere.
                    t.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
                }
                if !u.enabled {
                    t.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
                }
                t.execute("DELETE FROM user_servers WHERE user_id = ?1", [id])?;
                id
            }
            None => {
                t.execute(
                    "INSERT INTO users (username, password, note, enabled, expire, created, data_limit)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        u.username,
                        hash.unwrap_or(""),
                        u.note,
                        u.enabled,
                        u.expire,
                        now(),
                        u.data_limit
                    ],
                )?;
                t.last_insert_rowid()
            }
        };
        if let Some(role) = &u.role {
            t.execute(
                "UPDATE users SET role = ?2 WHERE id = ?1",
                params![id, role],
            )?;
        }
        for s in &u.servers {
            t.execute(
                "INSERT OR IGNORE INTO user_servers (user_id, server_id)
                 SELECT ?1, id FROM servers WHERE id = ?2",
                params![id, s],
            )?;
        }
        if let Some(packs) = &u.packs {
            let had: Vec<i64> = t
                .prepare("SELECT pack_id FROM user_packs WHERE user_id = ?1")?
                .query_map([id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for p in had.iter().filter(|p| !packs.contains(p)) {
                t.execute(
                    "DELETE FROM user_packs WHERE user_id = ?1 AND pack_id = ?2",
                    [id, *p],
                )?;
            }
            for p in packs {
                give_pack(&t, id, *p)?;
            }
        }
        t.commit()?;
        Ok(id)
    }

    /// One device per account: a new sign-in ends the ones before it.
    pub fn end_other_sessions(&self, user: i64, keep: &str) -> rusqlite::Result<()> {
        self.0.execute(
            "DELETE FROM sessions WHERE user_id = ?1 AND token != ?2",
            params![user, keep],
        )?;
        Ok(())
    }

    /// The password hash of a user, for checking before they change it.
    pub fn user_password(&self, id: i64) -> Option<String> {
        self.0
            .query_row("SELECT password FROM users WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .ok()
            .flatten()
    }

    /// A user's own new password. Their other sessions end; the one that
    /// changed it stays.
    pub fn set_user_password(&self, id: i64, hash: &str, keep: &str) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE users SET password = ?2 WHERE id = ?1",
            params![id, hash],
        )?;
        self.0.execute(
            "DELETE FROM sessions WHERE user_id = ?1 AND token != ?2",
            params![id, keep],
        )?;
        Ok(())
    }

    pub fn remove_user(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self.0.execute("DELETE FROM users WHERE id = ?1", [id])? > 0)
    }

    /// For signing in: id, password hash, enabled, expiry.
    pub fn user_login(&self, username: &str) -> Option<(i64, String, bool, Option<i64>)> {
        self.0
            .query_row(
                "SELECT id, password, enabled, expire FROM users WHERE username = ?1",
                [username],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .ok()
            .flatten()
    }

    /// The user's account, if they may still use it.
    pub fn is_admin(&self, id: i64) -> bool {
        self.0
            .query_row(
                "SELECT role = 'admin' FROM users WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }

    /// Admins who are signed in to Leonida, and may be.
    pub fn admins_in_reach(&self) -> i64 {
        self.0
            .query_row(
                "SELECT COUNT(*) FROM users u WHERE role = 'admin' AND enabled
                 AND (expire IS NULL OR expire > ?1)
                 AND EXISTS (SELECT 1 FROM sessions s WHERE s.user_id = u.id)",
                [now()],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }

    /// The last answer about a critical update, as JSON.
    pub fn critical_last(&self) -> String {
        self.0
            .query_row("SELECT critical_last FROM settings", [], |r| r.get(0))
            .unwrap_or_default()
    }

    pub fn set_critical_last(&self, last: &str) -> rusqlite::Result<()> {
        self.0
            .execute("UPDATE settings SET critical_last = ?1", [last])?;
        Ok(())
    }

    /// The key browsers know this panel's notifications by, kept for good.
    pub fn push_key(&self) -> String {
        self.0
            .query_row("SELECT push_key FROM settings", [], |r| r.get(0))
            .unwrap_or_default()
    }

    pub fn set_push_key(&self, key: &str) -> rusqlite::Result<()> {
        self.0.execute("UPDATE settings SET push_key = ?1", [key])?;
        Ok(())
    }

    /// The browsers that get notifications, the newest twenty.
    pub fn push_endpoints(&self) -> rusqlite::Result<Vec<String>> {
        self.0
            .prepare("SELECT endpoint FROM push ORDER BY created DESC LIMIT 20")?
            .query_map([], |r| r.get(0))?
            .collect()
    }

    pub fn add_push(&self, endpoint: &str) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO push (endpoint, created) VALUES (?1, ?2)",
            params![endpoint, now()],
        )?;
        self.0.execute(
            "DELETE FROM push WHERE endpoint NOT IN (SELECT endpoint FROM push ORDER BY created DESC LIMIT 20)",
            [],
        )?;
        Ok(())
    }

    pub fn remove_push(&self, endpoint: &str) -> rusqlite::Result<()> {
        self.0
            .execute("DELETE FROM push WHERE endpoint = ?1", [endpoint])?;
        Ok(())
    }

    pub fn active_user(&self, id: i64) -> Option<(String, Option<i64>)> {
        let (name, enabled, expire): (String, bool, Option<i64>) = self
            .0
            .query_row(
                "SELECT username, enabled, expire FROM users WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .ok()
            .flatten()?;
        (enabled && expire.is_none_or(|e| e > now())).then_some((name, expire))
    }

    /// The servers a user has that still have data left.
    /// Whether a server is another panel.
    pub fn is_remote(&self, server: i64) -> bool {
        self.0
            .query_row(
                "SELECT remote != '' FROM servers WHERE id = ?1",
                [server],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }

    pub fn servers_of(&self, user: i64) -> rusqlite::Result<Vec<GivenServer>> {
        let mut q = self.0.prepare(
            "SELECT s.id, s.name,
                    CASE WHEN s.remote != '' THEN COALESCE(r.sub, '') ELSE s.config END,
                    s.login_username, s.login_password, s.key_password, s.updates,
                    s.ask_login, s.icon, (SELECT mode FROM settings) != 'host' AND (s.relay != 0 OR ((SELECT relay_all FROM settings) != 0
                        AND s.id NOT IN (SELECT server_id FROM own_inbounds)
                        AND s.id NOT IN (SELECT server_id FROM tunnels))),
                    EXISTS (SELECT 1 FROM held d WHERE d.user_id = u.user_id AND d.server_id = s.id),
                    s.flow, s.only_leonida
             FROM servers s
             JOIN given u ON u.server_id = s.id
             LEFT JOIN remote_accounts r ON r.server_id = s.id AND r.user_id = u.user_id
             WHERE u.user_id = ?1 AND (s.data_limit IS NULL OR s.used < s.data_limit)
               AND (s.remote = '' OR COALESCE(r.sub, '') != '')
             ORDER BY s.name COLLATE NOCASE",
        )?;
        q.query_map([user], |r| {
            let (u, p, k): (String, String, String) = (r.get(3)?, r.get(4)?, r.get(5)?);
            let ask_login: bool = r.get(7)?;
            let mut config: String = r.get(2)?;
            if ask_login {
                // Each person types their own login. Nothing is sent for it,
                // or every refresh would replace the one they saved.
                // OpenVPN asks for a login only when the profile says so. The
                // note also gives the profile a new id in Leonida, so a login
                // saved for it before isn't used.
                if !config
                    .lines()
                    .any(|l| l.trim_start().starts_with("auth-user-pass"))
                {
                    config = format!("{}\nauth-user-pass\n", config.trim_end());
                }
                config = format!(
                    "{}\n# Leonida asks for this server's login\n",
                    config.trim_end()
                );
            }
            Ok(GivenServer {
                id: r.get(0)?,
                name: r.get(1)?,
                config,
                login: (!ask_login && (!u.is_empty() || !p.is_empty() || !k.is_empty()))
                    .then_some((u, p, k)),
                updates: r.get(6)?,
                icon: r.get(8)?,
                relay: r.get(9)?,
                direct: r.get(10)?,
                flow: serde_json::from_str(&r.get::<_, String>(11)?).ok(),
                only: r.get(12)?,
            })
        })?
        .collect()
    }

    /// Turns going through the panel on or off. Off gives its ports back.
    pub fn set_relay(&self, id: i64, on: bool) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE servers SET relay = ?2 WHERE id = ?1",
            params![id, on],
        )?;
        // Settings may still send it through the panel: it keeps its ports.
        if !on && !self.settings().relay_all {
            self.clear_relay_ports(id)?;
        }
        Ok(())
    }

    /// Gives back the ports of servers that no longer go through the panel.
    pub fn clear_unused_relay_ports(&self) -> rusqlite::Result<()> {
        self.0.execute(
            "DELETE FROM relay_ports WHERE server_id IN (SELECT id FROM servers WHERE relay = 0)",
            [],
        )?;
        Ok(())
    }

    /// Gives back a server's ports, so its addresses get new ones.
    pub fn clear_relay_ports(&self, id: i64) -> rusqlite::Result<()> {
        self.0
            .execute("DELETE FROM relay_ports WHERE server_id = ?1", [id])?;
        Ok(())
    }

    /// The panel's port for one of a server's addresses, written "host port".
    pub fn relay_port(&self, server: i64, target: &str) -> Option<u16> {
        self.0
            .query_row(
                "SELECT port FROM relay_ports WHERE server_id = ?1 AND target = ?2",
                params![server, target],
                |r| r.get(0),
            )
            .ok()
    }

    pub fn add_relay_port(&self, server: i64, target: &str, port: u16) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT INTO relay_ports (server_id, target, port) VALUES (?1, ?2, ?3)",
            params![server, target, port],
        )?;
        Ok(())
    }

    /// Every port the relays have, on or not.
    pub fn taken_relay_ports(&self) -> rusqlite::Result<Vec<u16>> {
        let mut q = self.0.prepare("SELECT port FROM relay_ports")?;
        q.query_map([], |r| r.get(0))?.collect()
    }

    /// The servers that go through the panel, with one address of their own,
    /// for each to have its port: id and config.
    pub fn relayed_servers(&self) -> rusqlite::Result<Vec<(i64, String)>> {
        let mut q = self.0.prepare(
            "SELECT id, config FROM servers WHERE remote = ''
               AND (SELECT mode FROM settings) != 'host'
               AND (relay != 0 OR (SELECT relay_all FROM settings) != 0)
               AND id NOT IN (SELECT server_id FROM own_inbounds)
               AND id NOT IN (SELECT server_id FROM tunnels)",
        )?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// The relays to run: each port and the "host port" it goes to.
    pub fn relays(&self) -> rusqlite::Result<Vec<(u16, String)>> {
        let mut q = self.0.prepare(
            "SELECT p.port, p.target FROM relay_ports p
             JOIN servers s ON s.id = p.server_id
             WHERE (SELECT mode FROM settings) != 'host'
               AND (s.relay != 0 OR (SELECT relay_all FROM settings) != 0)",
        )?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// Every server given to a user, used up or not.
    pub fn assigned(&self, user: i64) -> rusqlite::Result<Vec<i64>> {
        let mut q = self
            .0
            .prepare("SELECT server_id FROM given WHERE user_id = ?1")?;
        q.query_map([user], |r| r.get(0))?.collect()
    }

    /// What a user may still use: their own limit and the whole panel's.
    pub fn allowance(&self, user: i64) -> rusqlite::Result<Allowance> {
        let (limit, used): (Option<i64>, i64) = self.0.query_row(
            "SELECT data_limit, used FROM users WHERE id = ?1",
            [user],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let panel = self.settings();
        let blocked = if limit.is_some_and(|l| used >= l) {
            Some("Your data allowance is used up. Ask the panel's owner for more")
        } else if panel.data_limit.is_some_and(|l| panel.used >= l) {
            Some("This panel's data allowance is used up. Ask its owner")
        } else {
            None
        };
        Ok(Allowance {
            blocked,
            limit,
            used,
        })
    }

    /// A person's own key for servers that count, made the first time.
    pub fn user_key(&self, id: i64) -> rusqlite::Result<String> {
        let key: Option<String> =
            self.0
                .query_row("SELECT key FROM users WHERE id = ?1", [id], |r| r.get(0))?;
        if let Some(k) = key {
            return Ok(k);
        }
        let k = new_key();
        self.0
            .execute("UPDATE users SET key = ?2 WHERE id = ?1", params![id, k])?;
        Ok(k)
    }

    /// The servers whose xray the panel talks to, and who may use each now.
    /// When Leonida reports data, no one is let in by the panel.
    pub fn counted(&self) -> rusqlite::Result<Vec<Counted>> {
        let counting = self.settings().counting == "server";
        let mut q = self.0.prepare(
            "SELECT id, config, api, inbound, data_limit IS NULL OR used < data_limit,
                    EXISTS (SELECT 1 FROM own_inbounds o WHERE o.server_id = servers.id)
             FROM servers WHERE api != ''",
        )?;
        let rows: Vec<(i64, String, String, String, bool, bool)> = q
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut q = self.0.prepare(
            "SELECT u.user_id FROM given u JOIN users p ON p.id = u.user_id
             WHERE u.server_id = ?1 AND p.enabled = 1
               AND (p.expire IS NULL OR p.expire > ?2)",
        )?;
        let mut out = Vec::new();
        for (id, config, api, inbound, left, own) in rows {
            if crate::xray::keyed_protocol(&config).is_none() {
                continue;
            }
            let mut people = Vec::new();
            // The panel's own xray always counts: it has no other way in.
            if (counting || own) && left {
                let users: Vec<i64> = q
                    .query_map(params![id, now()], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                for u in users {
                    if self.allowance(u)?.blocked.is_none() {
                        people.push((u, self.user_key(u)?));
                    }
                }
            }
            out.push(Counted {
                id,
                config,
                api,
                inbound,
                people,
                own,
            });
        }
        Ok(out)
    }

    /// Servers whose data their xray counts, so Leonida's reports for them
    /// are left out.
    pub fn counted_ids(&self) -> rusqlite::Result<Vec<i64>> {
        let own = if self.settings().counting == "server" {
            ""
        } else {
            " AND id IN (SELECT server_id FROM own_inbounds)"
        };
        let mut q = self.0.prepare(&format!(
            "SELECT id, config FROM servers WHERE api != ''{own}"
        ))?;
        let rows: Vec<(i64, String)> = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut ids: Vec<i64> = rows
            .into_iter()
            .filter(|(_, c)| crate::xray::keyed_protocol(c).is_some())
            .map(|(id, _)| id)
            .collect();
        // The panel's WireGuard and OpenVPN servers always count.
        let mut q = self.0.prepare("SELECT server_id FROM tunnels")?;
        ids.extend(
            q.query_map([], |r| r.get::<_, i64>(0))?
                .filter_map(|r| r.ok()),
        );
        Ok(ids)
    }

    /// Data the servers counted: (user, server, bytes).
    pub fn add_counted(&mut self, used: &[(i64, i64, i64)]) -> rusqlite::Result<()> {
        let t = self.0.transaction()?;
        for (user, server, bytes) in used {
            t.execute(
                "UPDATE users SET used = used + ?2 WHERE id = ?1",
                params![user, bytes],
            )?;
            t.execute(
                "UPDATE servers SET used = used + ?2 WHERE id = ?1",
                params![server, bytes],
            )?;
        }
        t.commit()
    }

    /// When a session last reported data, or began.
    pub fn last_report(&self, token_hash: &str) -> Option<i64> {
        self.0
            .query_row(
                "SELECT COALESCE(reported, created) FROM sessions WHERE token = ?1",
                [token_hash],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    /// Count data a user's Leonida used on their servers.
    pub fn add_usage(
        &mut self,
        user: i64,
        token_hash: &str,
        used: &[(i64, i64)],
    ) -> rusqlite::Result<()> {
        let t = self.0.transaction()?;
        let total: i64 = used.iter().map(|(_, b)| b).sum();
        t.execute(
            "UPDATE users SET used = used + ?2 WHERE id = ?1",
            params![user, total],
        )?;
        for (server, bytes) in used {
            t.execute(
                "UPDATE servers SET used = used + ?2 WHERE id = ?1",
                params![server, bytes],
            )?;
        }
        t.execute(
            "UPDATE sessions SET reported = ?2 WHERE token = ?1",
            params![token_hash, now()],
        )?;
        t.commit()
    }
}

/// An inbound on the panel's own xray, and the server people get for it.
#[derive(Serialize, Clone)]
pub struct OwnInbound {
    pub id: i64,
    pub server_id: i64,
    pub port: u16,
    /// Everything about it: protocol, transport, security and their settings.
    pub spec: crate::own::Spec,
    /// How its traffic is disguised, when it only works in Leonida.
    pub disguise: Option<serde_json::Value>,
}

/// A key for the panel's API, without the key itself, which isn't kept.
#[derive(Serialize)]
pub struct ApiKey {
    pub id: i64,
    pub name: String,
    /// The key's last four characters, to tell keys apart.
    pub hint: String,
    pub can_write: bool,
    pub created: i64,
    pub last_used: Option<i64>,
}

impl Db {
    // The panel's own xray.

    pub fn own_inbounds(&self) -> rusqlite::Result<Vec<OwnInbound>> {
        let mut q = self.0.prepare(
            "SELECT id, server_id, kind, port, sni, private_key, public_key, short_id, path, spec,
                    CASE WHEN EXISTS (SELECT 1 FROM smart_members m
                        JOIN servers s ON s.id = m.smart_id
                        WHERE m.server_id = own_inbounds.server_id AND s.only_leonida = 1)
                    THEN (SELECT disguise FROM settings) END
             FROM own_inbounds ORDER BY port",
        )?;
        q.query_map([], |r| {
            let spec: String = r.get(9)?;
            let spec = serde_json::from_str(&spec).unwrap_or_else(|_| {
                // Made before inbounds had every setting.
                crate::own::Spec::from_kind(
                    &r.get::<_, String>(2).unwrap_or_default(),
                    r.get::<_, String>(4).unwrap_or_default(),
                    r.get::<_, String>(5).unwrap_or_default(),
                    r.get::<_, String>(6).unwrap_or_default(),
                    r.get::<_, String>(7).unwrap_or_default(),
                    r.get::<_, String>(8).unwrap_or_default(),
                )
            });
            let (id, seed): (i64, Option<String>) = (r.get(0)?, r.get(10)?);
            Ok(OwnInbound {
                id,
                server_id: r.get(1)?,
                port: r.get(3)?,
                disguise: seed.and_then(|s| crate::own::disguise(&spec, &s, id)),
                spec,
            })
        })?
        .collect()
    }

    /// Adds an inbound and its server together.
    pub fn add_own_inbound(
        &mut self,
        name: &str,
        api: &str,
        port: u16,
        spec: &crate::own::Spec,
    ) -> rusqlite::Result<i64> {
        let t = self.0.transaction()?;
        t.execute(
            "INSERT INTO servers (name, config, created, api) VALUES (?1, '', ?2, ?3)",
            params![name, now(), api],
        )?;
        let server = t.last_insert_rowid();
        t.execute(
            "INSERT INTO own_inbounds (server_id, kind, port, spec, created)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                server,
                spec.protocol,
                port,
                serde_json::to_string(spec).unwrap_or_default(),
                now()
            ],
        )?;
        let id = t.last_insert_rowid();
        t.execute(
            "UPDATE servers SET inbound = ?2 WHERE id = ?1",
            params![server, crate::own::tag(id)],
        )?;
        t.commit()?;
        Ok(server)
    }

    /// Changes an inbound's port and settings, and its server's name.
    pub fn update_own_inbound(
        &self,
        id: i64,
        name: &str,
        port: u16,
        spec: &crate::own::Spec,
    ) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE own_inbounds SET kind = ?2, port = ?3, spec = ?4 WHERE id = ?1",
            params![
                id,
                spec.protocol,
                port,
                serde_json::to_string(spec).unwrap_or_default()
            ],
        )?;
        self.0.execute(
            "UPDATE servers SET name = ?2 WHERE id = (SELECT server_id FROM own_inbounds WHERE id = ?1)",
            params![id, name],
        )?;
        Ok(())
    }

    /// The xray settings around the inbounds, as the owner wrote them, or
    /// empty for the panel's own.
    pub fn own_core(&self) -> String {
        self.0
            .query_row("SELECT own_core FROM settings", [], |r| r.get(0))
            .unwrap_or_default()
    }

    pub fn set_own_core(&self, core: &str) -> rusqlite::Result<()> {
        self.0
            .execute("UPDATE settings SET own_core = ?1", params![core])?;
        Ok(())
    }

    /// A server's link and where its xray listens, kept in step with its inbound.
    pub fn set_own_server(
        &self,
        server: i64,
        config: &str,
        api: &str,
        tag: &str,
    ) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE servers SET config = ?2, api = ?3, inbound = ?4 WHERE id = ?1",
            params![server, config, api, tag],
        )?;
        Ok(())
    }

    /// Server names, by id.
    pub fn server_names(&self) -> rusqlite::Result<HashMap<i64, String>> {
        let mut q = self.0.prepare("SELECT id, name FROM servers")?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    pub fn set_own_host(&self, host: &str) -> rusqlite::Result<()> {
        self.0
            .execute("UPDATE settings SET own_host = ?1", params![host])?;
        Ok(())
    }

    // Subscription links for other apps.

    /// A user's subscription token, made the first time it's asked for.
    pub fn user_sub(&self, id: i64, renew: bool) -> rusqlite::Result<Option<String>> {
        let have: Option<Option<String>> = self
            .0
            .query_row("SELECT sub FROM users WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        let Some(have) = have else {
            return Ok(None);
        };
        if let Some(t) = have.filter(|_| !renew) {
            return Ok(Some(t));
        }
        let mut b = [0u8; 18];
        getrandom::fill(&mut b).expect("no randomness");
        let t = hex::encode(b);
        self.0
            .execute("UPDATE users SET sub = ?2 WHERE id = ?1", params![id, t])?;
        Ok(Some(t))
    }

    /// The user a subscription token belongs to.
    pub fn sub_user(&self, token: &str) -> Option<i64> {
        self.0
            .query_row("SELECT id FROM users WHERE sub = ?1", [token], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    // API keys. Only a hash of each key is kept.

    pub fn api_keys(&self) -> rusqlite::Result<Vec<ApiKey>> {
        let mut q = self.0.prepare(
            "SELECT id, name, hint, can_write, created, last_used FROM api_keys ORDER BY created",
        )?;
        q.query_map([], |r| {
            Ok(ApiKey {
                id: r.get(0)?,
                name: r.get(1)?,
                hint: r.get(2)?,
                can_write: r.get(3)?,
                created: r.get(4)?,
                last_used: r.get(5)?,
            })
        })?
        .collect()
    }

    pub fn add_api_key(
        &self,
        name: &str,
        hash: &str,
        hint: &str,
        can_write: bool,
    ) -> rusqlite::Result<i64> {
        self.0.execute(
            "INSERT INTO api_keys (name, hash, hint, can_write, created) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![name, hash, hint, can_write, now()],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn remove_api_key(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self.0.execute("DELETE FROM api_keys WHERE id = ?1", [id])? > 0)
    }

    /// (id, may write) of the key with this hash, noting that it was used.
    pub fn api_key(&self, hash: &str) -> Option<(i64, bool)> {
        let found: Option<(i64, bool)> = self
            .0
            .query_row(
                "SELECT id, can_write FROM api_keys WHERE hash = ?1",
                [hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        if let Some((id, _)) = found {
            let _ = self.0.execute(
                "UPDATE api_keys SET last_used = ?2 WHERE id = ?1",
                params![id, now()],
            );
        }
        found
    }
}

impl Db {
    // The panel's WireGuard and OpenVPN servers.

    pub fn tunnels(&self) -> rusqlite::Result<Vec<crate::tunnels::Tunnel>> {
        let mut q = self.0.prepare(
            "SELECT id, server_id, kind, port, spec, secrets FROM tunnels ORDER BY port",
        )?;
        q.query_map([], |r| {
            let spec: String = r.get(4)?;
            let secrets: String = r.get(5)?;
            Ok(crate::tunnels::Tunnel {
                id: r.get(0)?,
                server_id: r.get(1)?,
                kind: r.get(2)?,
                port: r.get(3)?,
                spec: serde_json::from_str(&spec).unwrap_or_default(),
                secrets: serde_json::from_str(&secrets).unwrap_or_default(),
            })
        })?
        .collect()
    }

    /// The server a tunnel is, if it's one.
    pub fn tunnel_of(&self, server: i64) -> Option<crate::tunnels::Tunnel> {
        self.tunnels()
            .ok()?
            .into_iter()
            .find(|t| t.server_id == server)
    }

    /// Adds a server the panel runs, and its row on the Servers page.
    pub fn add_tunnel(
        &mut self,
        name: &str,
        kind: &str,
        port: u16,
        spec: &crate::tunnels::Spec,
        secrets: &crate::tunnels::Secrets,
    ) -> rusqlite::Result<i64> {
        let t = self.0.transaction()?;
        t.execute(
            "INSERT INTO servers (name, config, created) VALUES (?1, '', ?2)",
            params![name, now()],
        )?;
        let server = t.last_insert_rowid();
        t.execute(
            "INSERT INTO tunnels (server_id, kind, port, spec, secrets, created)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                server,
                kind,
                port,
                serde_json::to_string(spec).unwrap_or_default(),
                serde_json::to_string(secrets).unwrap_or_default(),
                now()
            ],
        )?;
        t.commit()?;
        Ok(server)
    }

    pub fn update_tunnel(
        &self,
        id: i64,
        name: &str,
        port: u16,
        spec: &crate::tunnels::Spec,
    ) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE tunnels SET port = ?2, spec = ?3 WHERE id = ?1",
            params![id, port, serde_json::to_string(spec).unwrap_or_default()],
        )?;
        self.0.execute(
            "UPDATE servers SET name = ?2 WHERE id = (SELECT server_id FROM tunnels WHERE id = ?1)",
            params![id, name],
        )?;
        Ok(())
    }

    /// The profile or link on a tunnel's row, kept in step with it.
    pub fn set_tunnel_server(&self, server: i64, config: &str) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE servers SET config = ?2, api = '', inbound = '', single = 0, ask_login = 0,
                    login_username = '', login_password = '', key_password = ''
             WHERE id = ?1",
            params![server, config],
        )?;
        Ok(())
    }

    /// Who may use a server now, (id, username): it's theirs, their account
    /// is on and not over, and neither they, the server nor the panel are out
    /// of data.
    pub fn people_on(&self, server: i64) -> rusqlite::Result<Vec<(i64, String)>> {
        let left: bool = self
            .0
            .query_row(
                "SELECT data_limit IS NULL OR used < data_limit FROM servers WHERE id = ?1",
                [server],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false);
        if !left {
            return Ok(Vec::new());
        }
        let mut q = self.0.prepare(
            "SELECT p.id, p.username FROM given u JOIN users p ON p.id = u.user_id
             WHERE u.server_id = ?1 AND p.enabled = 1
               AND (p.expire IS NULL OR p.expire > ?2)
             ORDER BY p.id",
        )?;
        let people: Vec<(i64, String)> = q
            .query_map(params![server, now()], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut out = Vec::new();
        for (id, name) in people {
            if self.allowance(id)?.blocked.is_none() {
                out.push((id, name));
            }
        }
        Ok(out)
    }

    /// A person's place on a tunnel, made the first time: the lowest free
    /// address number and a new secret.
    pub fn peer(
        &self,
        tunnel: i64,
        user: i64,
        kind: &str,
    ) -> rusqlite::Result<crate::tunnels::Peer> {
        let have: Option<(u32, String)> = self
            .0
            .query_row(
                "SELECT n, secret FROM tunnel_peers WHERE tunnel_id = ?1 AND user_id = ?2",
                params![tunnel, user],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((n, secret)) = have {
            return Ok(crate::tunnels::Peer { n, secret });
        }
        let n: u32 = self.0.query_row(
            "SELECT COALESCE(MIN(n + 1), 1) FROM (SELECT 0 AS n UNION SELECT n FROM tunnel_peers WHERE tunnel_id = ?1) a
             WHERE NOT EXISTS (SELECT 1 FROM tunnel_peers b WHERE b.tunnel_id = ?1 AND b.n = a.n + 1)",
            [tunnel],
            |r| r.get(0),
        )?;
        let secret = crate::tunnels::new_secret(kind);
        self.0.execute(
            "INSERT INTO tunnel_peers (tunnel_id, user_id, n, secret) VALUES (?1, ?2, ?3, ?4)",
            params![tunnel, user, n, secret],
        )?;
        Ok(crate::tunnels::Peer { n, secret })
    }

    /// The highest address number anyone has on a tunnel.
    pub fn highest_peer(&self, tunnel: i64) -> rusqlite::Result<u32> {
        self.0.query_row(
            "SELECT COALESCE(MAX(n), 0) FROM tunnel_peers WHERE tunnel_id = ?1",
            [tunnel],
            |r| r.get(0),
        )
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn usernames(&self) -> rusqlite::Result<Vec<String>> {
        let mut q = self.0.prepare("SELECT username FROM users")?;
        q.query_map([], |r| r.get(0))?.collect()
    }

    /// When a user's access ends, in Unix seconds, or none for no end.
    pub fn user_expire(&self, user: i64) -> rusqlite::Result<Option<i64>> {
        self.0
            .query_row("SELECT expire FROM users WHERE id = ?1", [user], |r| {
                r.get(0)
            })
    }

    /// A user's name.
    pub fn username(&self, user: i64) -> rusqlite::Result<String> {
        self.0
            .query_row("SELECT username FROM users WHERE id = ?1", [user], |r| {
                r.get(0)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(servers: &[i64], users: Option<Vec<i64>>) -> PackInput {
        PackInput {
            name: "Basic".into(),
            icon: String::new(),
            servers: servers.to_vec(),
            users,
        }
    }

    fn ids(db: &Db, user: i64) -> Vec<i64> {
        let mut v: Vec<i64> = db
            .servers_of(user)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect();
        v.sort();
        v
    }

    #[test]
    fn packs_give_their_servers() {
        let mut db = Db::open(Path::new(":memory:")).unwrap();
        // 1 and 2 are plain, 3 is a smart server with 2 in it.
        db.0.execute_batch(
            "INSERT INTO servers (id, name, config, created) VALUES
               (1, 'A', 'x', 0), (2, 'B', 'x', 0), (3, 'Auto', '', 0);
             UPDATE servers SET flow = '{}' WHERE id = 3;
             INSERT INTO smart_members VALUES (3, 2);",
        )
        .unwrap();
        let mut user = UserInput {
            username: "sam".into(),
            password: None,
            note: String::new(),
            enabled: true,
            expire: None,
            servers: vec![1],
            packs: None,
            data_limit: None,
            role: None,
        };
        let sam = db.save_user(None, &user, Some("h")).unwrap();
        assert_eq!(ids(&db, sam), [1]);

        // A smart server brings what's in it, and 1 now comes from the pack.
        let p = db.save_pack(None, &pack(&[1, 3], Some(vec![sam])));
        let p = p.unwrap().unwrap();
        assert_eq!(ids(&db, sam), [1, 2, 3]);
        assert!(db.users().unwrap()[0].servers.is_empty());

        // Saving someone without naming packs keeps theirs.
        user.servers = vec![];
        db.save_user(Some(sam), &user, None).unwrap();
        assert_eq!(db.users().unwrap()[0].packs, [p]);

        // A change reaches them, and who has it stays when left out.
        db.save_pack(Some(p), &pack(&[2], None)).unwrap();
        assert_eq!(ids(&db, sam), [2]);
        // On another panel, someone gets an account through a pack too.
        assert_eq!(db.remote_wants(2).unwrap()[0].0, sam);

        user.packs = Some(vec![]);
        db.save_user(Some(sam), &user, None).unwrap();
        assert!(ids(&db, sam).is_empty());
        assert!(db.remote_wants(2).unwrap().is_empty());
        assert!(db.save_pack(Some(99), &pack(&[1], None)).unwrap().is_none());
    }
}
