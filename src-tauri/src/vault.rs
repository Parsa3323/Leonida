//! `.leonida` files: profiles behind a password, to keep or to take to
//! another device. `docs/leonida-file.md` describes the format, so keep both
//! the same.
//!
//! The key comes from the password with Argon2id, and XChaCha20-Poly1305 both
//! hides the contents and notices any change, to the header too. Nothing here
//! writes a password, a key or contents to a log.

use crate::credentials::{self, Credentials};
use crate::profile::{self, Kind, Profile};
use crate::{AppState, id_gen};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use base64::{Engine, engine::general_purpose::STANDARD};
use chacha20poly1305::aead::{AeadInPlace, KeyInit};
use chacha20poly1305::{Tag, XChaCha20Poly1305};
use serde::{Deserialize, Serialize};
#[cfg(any(desktop, test))]
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use zeroize::{Zeroize, Zeroizing};

const MAGIC: &[u8; 8] = b"LEONIDA\0";
/// Of the header and how it's encrypted.
const VERSION: u8 = 1;
const ARGON2ID: u8 = 1;
const XCHACHA20_POLY1305: u8 = 1;
const HEADER: usize = 64;
const TAG: usize = 16;

/// RFC 9106's second choice, for devices without 2 GB to spare.
const COST: Cost = Cost {
    memory: 64 * 1024,
    passes: 3,
    lanes: 4,
};

/// Of the contents.
const FORMAT: u32 = 1;
const MOST_BYTES: usize = 8 * 1024 * 1024;
const MOST_PROFILES: usize = 5000;
const MOST_RAW: usize = 1024 * 1024;
const MOST_NAME: usize = 200;
pub const SHORTEST: usize = 8;

const WRONG: &str = "Wrong password, or the file was changed or damaged";
const NOT_ONE: &str = "This isn't a Leonida file, or part of it is missing";
const NEWER: &str = "A newer Leonida made this file. Update Leonida to open it";

/// What Argon2id is told to use.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Cost {
    /// KiB.
    memory: u32,
    passes: u32,
    lanes: u32,
}

impl Cost {
    /// A file mustn't pick so little that guessing is cheap, or so much that
    /// opening it brings the device down.
    fn is_sane(self) -> bool {
        (19 * 1024..=256 * 1024).contains(&self.memory)
            && (1..=10).contains(&self.passes)
            && (1..=8).contains(&self.lanes)
    }
}

#[derive(Serialize, Deserialize)]
struct Contents {
    format: u32,
    profiles: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    name: String,
    kind: Kind,
    /// The share link, or an OpenVPN profile's text.
    config: String,
    /// The flag or symbol it's shown with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    /// An OpenVPN profile's saved login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    login: Option<Credentials>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.config.zeroize();
        if let Some(l) = &mut self.login {
            l.username.zeroize();
            l.password.zeroize();
            l.key_password.zeroize();
        }
    }
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| format!("This device gave no random numbers: {e}"))?;
    Ok(bytes)
}

fn key(password: &str, salt: &[u8], cost: Cost) -> Result<Zeroizing<[u8; 32]>, String> {
    let failed = |e: argon2::Error| format!("The password couldn't be used: {e}");
    let params = Params::new(cost.memory, cost.passes, cost.lanes, Some(32)).map_err(failed)?;
    let mut key = Zeroizing::new([0; 32]);
    let mut memory = vec![Block::default(); params.block_count()];
    let made = Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(password.as_bytes(), salt, &mut key[..], &mut memory);
    for block in &mut memory {
        block.zeroize();
    }
    made.map_err(failed)?;
    Ok(key)
}

fn seal(contents: &[u8], password: &str) -> Result<Vec<u8>, String> {
    let salt: [u8; 16] = random()?;
    let nonce: [u8; 24] = random()?;
    let mut file = Vec::with_capacity(HEADER + contents.len() + TAG);
    file.extend(MAGIC);
    file.extend([VERSION, ARGON2ID, XCHACHA20_POLY1305, 0]);
    for n in [COST.memory, COST.passes, COST.lanes] {
        file.extend(n.to_le_bytes());
    }
    file.extend(salt);
    file.extend(nonce);
    debug_assert_eq!(file.len(), HEADER);
    let header = file.clone();
    file.extend(contents);
    let key = key(password, &salt, COST)?;
    let tag = XChaCha20Poly1305::new(key.as_slice().into())
        .encrypt_in_place_detached(&nonce.into(), &header, &mut file[HEADER..])
        .map_err(|_| "The file couldn't be encrypted")?;
    file.extend(tag);
    Ok(file)
}

fn unseal(file: &[u8], password: &str) -> Result<Zeroizing<Vec<u8>>, String> {
    if file.len() > MOST_BYTES {
        return Err("This file is too big to be a Leonida file".into());
    }
    if file.len() < HEADER + TAG || !file.starts_with(MAGIC) {
        return Err(NOT_ONE.into());
    }
    let (header, rest) = file.split_at(HEADER);
    if header[8..12] != [VERSION, ARGON2ID, XCHACHA20_POLY1305, 0] {
        return Err(NEWER.into());
    }
    let number = |at: usize| u32::from_le_bytes([0, 1, 2, 3].map(|i| header[at + i]));
    let cost = Cost {
        memory: number(12),
        passes: number(16),
        lanes: number(20),
    };
    if !cost.is_sane() {
        return Err(WRONG.into());
    }
    let key = key(password, &header[24..40], cost)?;
    let (text, tag) = rest.split_at(rest.len() - TAG);
    let mut text = Zeroizing::new(text.to_vec());
    XChaCha20Poly1305::new(key.as_slice().into())
        .decrypt_in_place_detached(
            header[40..64].into(),
            header,
            text.as_mut_slice(),
            Tag::from_slice(tag),
        )
        .map_err(|_| WRONG)?;
    Ok(text)
}

/// The profiles in a file's contents, each checked like one that's pasted.
fn read(text: &[u8]) -> Result<Vec<(Profile, Option<Credentials>)>, String> {
    #[derive(Deserialize)]
    struct Format {
        format: u32,
    }
    // Without what's in there, as serde's own words could quote it.
    let broken = |_| "What's in this file can't be read".to_string();
    if serde_json::from_slice::<Format>(text)
        .map_err(broken)?
        .format
        != FORMAT
    {
        return Err(NEWER.into());
    }
    let contents: Contents = serde_json::from_slice(text).map_err(broken)?;
    if contents.profiles.len() > MOST_PROFILES {
        return Err("There are too many servers in this file".into());
    }
    let mut next = id_gen("p");
    let mut all = Vec::new();
    for mut e in contents.profiles {
        if e.config.len() > MOST_RAW {
            return Err("One of the servers in this file is too big".into());
        }
        let name: String = e.name.chars().filter(|c| !c.is_control()).collect();
        let name: String = name.trim().chars().take(MOST_NAME).collect();
        let mut p = profile::parse(&e.config, next())
            .map_err(|_| format!("Leonida can't use a server in this file, \"{name}\""))?;
        if p.kind != e.kind {
            return Err(format!(
                "A server in this file isn't what it says, \"{name}\""
            ));
        }
        if p.kind == Kind::Openvpn {
            crate::openvpn::check_safe(&p.raw)?;
        }
        if !name.is_empty() {
            p.name = name;
        }
        p.panel_icon = e.icon.take().filter(|i| i.len() <= 64);
        let login = e.login.take().filter(|_| p.kind == Kind::Openvpn);
        all.push((p, login));
    }
    if all.is_empty() {
        return Err("There are no servers in this file".into());
    }
    Ok(all)
}

/// What only works on this device or for this account stays here, as with
/// Share.
fn may_leave(p: &Profile) -> bool {
    p.smart.is_none() && p.paired_device.is_none() && !p.panel_no_share && p.protocol != "newer"
}

/// Puts the file there whole or not at all, under a name nothing has yet.
#[cfg(any(desktop, test))]
fn write_new(dir: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let mut tail = [0u8; 8];
    getrandom::fill(&mut tail).map_err(std::io::Error::other)?;
    let part = dir.join(format!(".leonida-{:016x}.part", u64::from_le_bytes(tail)));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let written = (|| {
        let mut f = open.open(&part)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        for n in 1..1000 {
            let name = match n {
                1 => "Leonida servers.leonida".to_string(),
                n => format!("Leonida servers ({n}).leonida"),
            };
            let to = dir.join(name);
            // Linking fails where there's a file already, and renaming
            // wouldn't. Some drives can't link.
            match std::fs::hard_link(&part, &to) {
                Ok(()) => return Ok(to),
                Err(_) if to.exists() => {}
                Err(_) => return std::fs::rename(&part, &to).map(|()| to),
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    })();
    let _ = std::fs::remove_file(&part);
    written
}

/// Saves these servers to Downloads, in one file with a password. Returns
/// where.
#[tauri::command]
pub async fn export_profiles(
    ids: Vec<String>,
    password: String,
    logins: bool,
    app: AppHandle,
) -> Result<String, String> {
    let password = Zeroizing::new(password);
    if password.chars().count() < SHORTEST {
        return Err(format!(
            "Use at least {SHORTEST} characters for the password"
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let chosen: Vec<Profile> = {
            let state = app.state::<AppState>();
            let d = state.data.lock().unwrap();
            let all = d.profiles.iter();
            all.filter(|p| ids.contains(&p.id) && may_leave(p))
                .cloned()
                .collect()
        };
        if chosen.is_empty() {
            return Err("Choose at least one server".into());
        }
        let file = seal(&written(&chosen, logins, credentials::load)?, &password)?;
        if file.len() > MOST_BYTES {
            return Err("That's too much for one file. Choose fewer servers".into());
        }
        #[cfg(mobile)]
        return crate::mobile::save_file("Leonida servers.leonida", &STANDARD.encode(&file));
        #[cfg(desktop)]
        {
            let dir = app.path().download_dir().map_err(|e| e.to_string())?;
            write_new(&dir, &file)
                .map(|p| p.display().to_string())
                .map_err(|e| format!("The file couldn't be saved: {e}"))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn written(
    profiles: &[Profile],
    logins: bool,
    load: impl Fn(&str) -> Option<Credentials>,
) -> Result<Zeroizing<Vec<u8>>, String> {
    let entry = |p: &Profile| Entry {
        name: p.name.clone(),
        kind: p.kind,
        config: p.raw.clone(),
        icon: p.panel_icon.clone(),
        login: (logins && p.kind == Kind::Openvpn)
            .then(|| load(&p.id))
            .flatten(),
    };
    let contents = Contents {
        format: FORMAT,
        profiles: profiles.iter().map(entry).collect(),
    };
    serde_json::to_vec(&contents)
        .map(Zeroizing::new)
        .map_err(|_| "These servers can't be saved".into())
}

#[derive(Serialize)]
pub struct Imported {
    added: Vec<Profile>,
    /// How many were here already.
    known: usize,
}

/// Adds the servers of a `.leonida` file, given as base64.
#[tauri::command]
pub async fn import_file(
    data: String,
    password: String,
    app: AppHandle,
) -> Result<Imported, String> {
    let password = Zeroizing::new(password);
    if data.len() > MOST_BYTES / 3 * 4 + 4 {
        return Err("This file is too big to be a Leonida file".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let file = STANDARD.decode(data).map_err(|_| NOT_ONE)?;
        let all = read(&unseal(&file, &password)?)?;
        let state = app.state::<AppState>();
        let total = all.len();
        let mut added = Vec::new();
        {
            let mut d = state.data.lock().unwrap();
            for (p, login) in all {
                let same =
                    |o: &Profile| o.subscription_id.is_none() && o.raw == p.raw && o.name == p.name;
                if d.profiles.iter().any(same) {
                    continue;
                }
                d.profiles.push(p.clone());
                added.push((p, login));
            }
        }
        state.save();
        // The password store can be slow, so not while everything waits.
        for (p, login) in &added {
            if let Some(l) = login {
                let _ = credentials::save(&p.id, l);
            }
        }
        Ok(Imported {
            known: total - added.len(),
            added: added.into_iter().map(|(p, _)| p).collect(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

    fn samples() -> Vec<Profile> {
        let vless = "vless://9f7b1f3e-0000-4000-8000-000000000001@a.example.com:443?security=tls#A";
        let ssh = "ssh://sam:pass@s.example.com:22#S";
        let wg = format!(
            "[Interface]\nPrivateKey = {KEY}\nAddress = 10.0.0.2/32\n[Peer]\nPublicKey = {KEY}\nEndpoint = w.example.com:51820\nAllowedIPs = 0.0.0.0/0\n"
        );
        let ovpn =
            "client\ndev tun\nremote o.example.com 1194 udp\nauth-user-pass\n<ca>\nx\n</ca>\n";
        let trojan = "trojan://p@b.example.com:443#B";
        let chain = crate::ways::chain::to_link(&[ssh.into(), trojan.into()]);
        let mut next = id_gen("t");
        let mut all: Vec<_> = [vless, ssh, &wg, ovpn, &chain]
            .iter()
            .map(|c| profile::parse(c, next()).unwrap())
            .collect();
        for (p, name) in all
            .iter_mut()
            .zip(["Één 🇩🇪", "Box", "Home", "Work", "Two hops"])
        {
            p.name = name.into();
        }
        all[0].panel_icon = Some("flag:de".into());
        all
    }

    #[test]
    fn every_kind_comes_back() {
        let all = samples();
        let login = |id: &str| {
            Some(Credentials {
                username: id.into(),
                ..Default::default()
            })
        };
        let file = seal(&written(&all, true, login).unwrap(), "correct horse").unwrap();
        // Nothing readable is in it.
        for word in [&b"example.com"[..], b"PrivateKey", b"Home", b"correct"] {
            assert!(!file.windows(word.len()).any(|w| w == word));
        }
        let back = read(&unseal(&file, "correct horse").unwrap()).unwrap();
        assert_eq!(back.len(), 5);
        for (a, (b, login)) in all.iter().zip(&back) {
            assert_eq!((&a.name, &a.raw, a.kind), (&b.name, &b.raw, b.kind));
            assert_eq!(
                (&a.protocol, &a.host, a.port),
                (&b.protocol, &b.host, b.port)
            );
            assert_eq!(a.panel_icon, b.panel_icon);
            assert_ne!(a.id, b.id);
            let user = login.as_ref().map(|l| l.username.clone());
            assert_eq!(user, (a.kind == Kind::Openvpn).then(|| a.id.clone()));
        }
        let without = written(&all, false, login).unwrap();
        assert!(read(&without).unwrap().iter().all(|(_, l)| l.is_none()));
    }

    #[test]
    fn refuses_what_isnt_right() {
        let text = written(&samples(), false, |_| None).unwrap();
        let file = seal(&text, "correct horse").unwrap();
        assert_eq!(unseal(&file, "correct hors").unwrap_err(), WRONG);
        // A change anywhere, one in each part, and in the costs only ones
        // that are still sane.
        for at in [
            12,
            16,
            20,
            24,
            39,
            40,
            63,
            HEADER,
            file.len() / 2,
            file.len() - 1,
        ] {
            let mut bad = file.clone();
            bad[at] ^= 1;
            assert_eq!(unseal(&bad, "correct horse").unwrap_err(), WRONG, "{at}");
        }
        for (at, why) in [
            (0, NOT_ONE),
            (8, NEWER),
            (9, NEWER),
            (10, NEWER),
            (11, NEWER),
        ] {
            let mut bad = file.clone();
            bad[at] ^= 2;
            assert_eq!(unseal(&bad, "correct horse").unwrap_err(), why, "{at}");
        }
        // Too much memory for a phone.
        let mut bad = file.clone();
        bad[15] = 0xff;
        assert_eq!(unseal(&bad, "correct horse").unwrap_err(), WRONG);
        assert_eq!(
            unseal(&file[..file.len() - 1], "correct horse").unwrap_err(),
            WRONG
        );
        for n in [0, 7, HEADER, HEADER + TAG - 1] {
            assert_eq!(unseal(&file[..n], "correct horse").unwrap_err(), NOT_ONE);
        }
        assert!(unseal(&vec![0; MOST_BYTES + 1], "correct horse").is_err());
    }

    #[test]
    fn never_the_same_twice() {
        let (a, b) = (
            seal(b"{}", "correct horse").unwrap(),
            seal(b"{}", "correct horse").unwrap(),
        );
        assert_ne!(a[24..64], b[24..64]);
        assert_ne!(a[HEADER..], b[HEADER..]);
        assert!(COST.is_sane());
    }

    #[test]
    fn checks_the_contents() {
        let with =
            |profiles: &str| read(format!("{{\"format\":1,\"profiles\":{profiles}}}").as_bytes());
        assert!(with("[]").is_err());
        assert!(
            with("[{\"name\":\"x\",\"kind\":\"v2ray\",\"config\":\"secret-thing\"}]")
                .is_err_and(|e| !e.contains("secret-thing"))
        );
        // One that would run a program as admin.
        let bad = "client\\nremote a.example.com 1194\\nup /bin/sh\\n";
        assert!(
            with(&format!(
                "[{{\"name\":\"x\",\"kind\":\"openvpn\",\"config\":\"{bad}\"}}]"
            ))
            .is_err()
        );
        assert_eq!(read(b"{\"format\":2,\"servers\":[]}").err().unwrap(), NEWER);
        assert!(read(b"not json").is_err());
    }

    #[test]
    fn saves_whole_and_beside_others() {
        let dir = std::env::temp_dir().join(format!("leonida-vault-{}", std::process::id()));
        let a = write_new(&dir, b"one").unwrap();
        let b = write_new(&dir, b"two").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read(&a).unwrap(), b"one");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
        // Nothing half done is left.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
