//! OpenVPN logins, saved in the system's password store (Credential Manager
//! on Windows, Keychain on macOS, Secret Service on Linux).

use keyring::Entry;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Credentials {
    pub username: String,
    pub password: String,
    pub key_password: String,
}

fn entry(profile_id: &str) -> Option<Entry> {
    Entry::new("Leonida", &format!("openvpn:{profile_id}")).ok()
}

pub fn load(profile_id: &str) -> Option<Credentials> {
    let json = entry(profile_id)?.get_password().ok()?;
    serde_json::from_str(&json).ok()
}

pub fn save(profile_id: &str, c: &Credentials) -> Result<(), String> {
    let json = serde_json::to_string(c).map_err(|e| e.to_string())?;
    entry(profile_id)
        .ok_or("No password store")?
        .set_password(&json)
        .map_err(|e| e.to_string())
}

pub fn forget(profile_id: &str) {
    if let Some(e) = entry(profile_id) {
        let _ = e.delete_credential();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uses this computer's real password store: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn saves_and_forgets() {
        let c = Credentials {
            username: "sam".into(),
            ..Default::default()
        };
        save("leonida-test", &c).unwrap();
        assert_eq!(load("leonida-test").unwrap().username, "sam");
        forget("leonida-test");
        assert!(load("leonida-test").is_none());
    }
}
