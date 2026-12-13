//! The panel's data: one owner, their servers, and the users who get them.
//! Everything lives in one SQLite file.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub struct Db(Connection);

#[derive(Serialize)]
pub struct Server {
    pub id: i64,
    pub name: String,
    pub config: String,
    pub users: i64,
}

#[derive(Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub note: String,
    pub enabled: bool,
    /// Unix seconds, or none for no end.
    pub expire: Option<i64>,
    pub servers: Vec<i64>,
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
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    /// Shown in the app as the name of the server list.
    pub name: String,
    /// Where users reach the panel, for sign-in links.
    pub address: String,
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
             INSERT OR IGNORE INTO settings (id, name, address) VALUES (1, 'Leonida Panel', '');",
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
            .query_row("SELECT name, address FROM settings", [], |r| {
                Ok(Settings {
                    name: r.get(0)?,
                    address: r.get(1)?,
                })
            })
            .unwrap_or(Settings {
                name: "Leonida Panel".into(),
                address: String::new(),
            })
    }

    pub fn set_settings(&self, s: &Settings) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE settings SET name = ?1, address = ?2",
            params![s.name, s.address],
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
                    (SELECT COUNT(*) FROM user_servers u WHERE u.server_id = s.id)
             FROM servers s ORDER BY s.name COLLATE NOCASE",
        )?;
        q.query_map([], |r| {
            Ok(Server {
                id: r.get(0)?,
                name: r.get(1)?,
                config: r.get(2)?,
                users: r.get(3)?,
            })
        })?
        .collect()
    }

    pub fn add_server(&self, name: &str, config: &str) -> rusqlite::Result<i64> {
        self.0.execute(
            "INSERT INTO servers (name, config, created) VALUES (?1, ?2, ?3)",
            params![name, config, now()],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn update_server(&self, id: i64, name: &str, config: &str) -> rusqlite::Result<bool> {
        Ok(self.0.execute(
            "UPDATE servers SET name = ?2, config = ?3 WHERE id = ?1",
            params![id, name, config],
        )? > 0)
    }

    pub fn remove_server(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self.0.execute("DELETE FROM servers WHERE id = ?1", [id])? > 0)
    }

    // Users

    pub fn users(&self) -> rusqlite::Result<Vec<User>> {
        let mut q = self.0.prepare(
            "SELECT id, username, note, enabled, expire FROM users ORDER BY username COLLATE NOCASE",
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
        Ok(users)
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
                    "UPDATE users SET username = ?2, note = ?3, enabled = ?4, expire = ?5 WHERE id = ?1",
                    params![id, u.username, u.note, u.enabled, u.expire],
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
                    "INSERT INTO users (username, password, note, enabled, expire, created)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        u.username,
                        hash.unwrap_or(""),
                        u.note,
                        u.enabled,
                        u.expire,
                        now()
                    ],
                )?;
                t.last_insert_rowid()
            }
        };
        for s in &u.servers {
            t.execute(
                "INSERT OR IGNORE INTO user_servers (user_id, server_id)
                 SELECT ?1, id FROM servers WHERE id = ?2",
                params![id, s],
            )?;
        }
        t.commit()?;
        Ok(id)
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

    pub fn servers_of(&self, user: i64) -> rusqlite::Result<Vec<(String, String)>> {
        let mut q = self.0.prepare(
            "SELECT s.name, s.config FROM servers s
             JOIN user_servers u ON u.server_id = s.id
             WHERE u.user_id = ?1 ORDER BY s.name COLLATE NOCASE",
        )?;
        q.query_map([user], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }
}
