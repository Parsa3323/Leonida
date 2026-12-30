//! Notifications in the owner's browsers, also while the panel isn't open in
//! them. The panel asks the browser's maker to wake the panel's worker there.
//! That request has nothing in it: the worker then asks the panel itself what
//! to show, with the owner's own sign-in, so nobody in between learns or
//! changes anything.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};

use crate::db::{Db, now};

/// Where browsers take these requests. Anything else isn't a browser's.
const HOSTS: [&str; 4] = [
    "fcm.googleapis.com",
    "push.services.mozilla.com",
    "notify.windows.com",
    "push.apple.com",
];

pub fn allowed(endpoint: &str) -> bool {
    endpoint.len() < 2048
        && reqwest::Url::parse(endpoint).is_ok_and(|u| {
            u.scheme() == "https"
                && u.port().is_none()
                && u.username().is_empty()
                && u.host_str().is_some_and(|h| {
                    HOSTS
                        .iter()
                        .any(|k| h == *k || h.strip_suffix(k).is_some_and(|r| r.ends_with('.')))
                })
        })
}

/// This panel's own key, made the first time it's needed.
pub fn key(db: &Db) -> Result<EcdsaKeyPair, String> {
    let rng = SystemRandom::new();
    let read = |text: &str| {
        let bytes = B64.decode(text).ok()?;
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &bytes, &rng).ok()
    };
    if let Some(k) = read(&db.push_key()) {
        return Ok(k);
    }
    let made = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
        .map_err(|_| "Couldn't make a key")?;
    let text = B64.encode(made.as_ref());
    db.set_push_key(&text).map_err(|e| e.to_string())?;
    read(&text).ok_or_else(|| "Couldn't make a key".into())
}

pub fn public(key: &EcdsaKeyPair) -> String {
    B64.encode(key.public_key().as_ref())
}

/// Says to the browser's maker which panel this is (RFC 8292).
fn token(key: &EcdsaKeyPair, endpoint: &str, at: i64) -> Option<String> {
    let audience = reqwest::Url::parse(endpoint).ok()?.origin();
    let part = |v: serde_json::Value| B64.encode(v.to_string());
    let body = format!(
        "{}.{}",
        part(serde_json::json!({ "typ": "JWT", "alg": "ES256" })),
        part(serde_json::json!({
            "aud": audience.ascii_serialization(),
            "exp": at + 12 * 3600,
            "sub": "https://leonidaclient.cv",
        }))
    );
    let sig = key.sign(&SystemRandom::new(), body.as_bytes()).ok()?;
    Some(format!("{body}.{}", B64.encode(sig.as_ref())))
}

pub enum Sent {
    Yes,
    /// The browser no longer wants them.
    Gone,
    No(String),
}

pub async fn send(key: &EcdsaKeyPair, endpoint: &str) -> Sent {
    let Some(t) = token(key, endpoint, now()).filter(|_| allowed(endpoint)) else {
        return Sent::Gone;
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build();
    let sent = match client {
        Ok(c) => {
            c.post(endpoint)
                .header("authorization", format!("vapid t={t}, k={}", public(key)))
                // A browser that's closed gets it when it opens, for a week.
                .header("ttl", "604800")
                .header("urgency", "high")
                .header("topic", "critical")
                .header("content-length", "0")
                .send()
                .await
        }
        Err(e) => Err(e),
    };
    match sent {
        Ok(r) if r.status().is_success() => Sent::Yes,
        Ok(r) if matches!(r.status().as_u16(), 404 | 410) => Sent::Gone,
        Ok(r) => Sent::No(format!("The browser's maker answered {}", r.status())),
        Err(_) => Sent::No("Couldn't reach the browser's maker".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_browsers() {
        for ok in [
            "https://fcm.googleapis.com/fcm/send/abc",
            "https://updates.push.services.mozilla.com/wpush/v2/x",
            "https://wns2-par02p.notify.windows.com/w/?token=x",
            "https://web.push.apple.com/x",
        ] {
            assert!(allowed(ok), "{ok}");
        }
        for bad in [
            "http://fcm.googleapis.com/x",
            "https://fcm.googleapis.com.evil.com/x",
            "https://evilfcm.googleapis.com.x/",
            "https://notpush.apple.com/x",
            "https://fcm.googleapis.com:8443/x",
            "https://fcm.googleapis.com@127.0.0.1/x",
            "https://127.0.0.1/x",
            "https://localhost/x",
            "file:///etc/passwd",
            "",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn signs_who_it_is() {
        use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
        let rng = SystemRandom::new();
        let made = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, made.as_ref(), &rng)
            .unwrap();
        let t = token(&key, "https://web.push.apple.com/abc", 1000).unwrap();
        let (body, sig) = t.rsplit_once('.').unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key.public_key().as_ref())
            .verify(body.as_bytes(), &B64.decode(sig).unwrap())
            .unwrap();
        let claims = B64.decode(body.split_once('.').unwrap().1).unwrap();
        let claims: serde_json::Value = serde_json::from_slice(&claims).unwrap();
        assert_eq!(claims["aud"], "https://web.push.apple.com");
        assert_eq!(claims["exp"], 1000 + 12 * 3600);
        assert_eq!(B64.decode(public(&key)).unwrap().len(), 65);
    }
}
