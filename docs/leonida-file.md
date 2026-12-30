# The .leonida file

A `.leonida` file holds servers behind a password. **Export** in Leonida makes one, and adding it as a file opens it. This describes version 1, so other programs can read and write it. The code is in [vault.rs](../src-tauri/src/vault.rs).

## Layout

Numbers are little-endian. The header is 64 bytes and isn't encrypted.

| Bytes | What |
| --- | --- |
| 0 to 7 | `LEONIDA` and a zero byte |
| 8 | Version of the file: 1 |
| 9 | How the key is made: 1 is Argon2id, version 0x13 |
| 10 | How the contents are encrypted: 1 is XChaCha20-Poly1305 |
| 11 | 0 |
| 12 to 15 | Argon2id's memory, in KiB |
| 16 to 19 | Argon2id's passes |
| 20 to 23 | Argon2id's lanes |
| 24 to 39 | Salt |
| 40 to 63 | Nonce |
| 64 to the last 16 | The encrypted contents |
| The last 16 | Poly1305 tag |

The salt and the nonce are new random bytes from the system for every file.

## Key and encryption

The key is 32 bytes of Argon2id over the password, as the UTF-8 bytes that were typed, with the header's salt and numbers. Leonida writes 64 MiB, 3 passes and 4 lanes, the second choice of [RFC 9106](https://www.rfc-editor.org/rfc/rfc9106#section-4). It opens files with 19 to 256 MiB, 1 to 10 passes and 1 to 8 lanes, so a file can't make guessing cheap or use up a device's memory.

All 64 bytes of the header are the additional data of XChaCha20-Poly1305, so a change to them is noticed like one to the contents. A wrong password, a changed file and a damaged one give the same answer, as they can't be told apart.

## Contents

UTF-8 JSON:

```json
{
  "format": 1,
  "profiles": [
    { "name": "Germany", "kind": "v2ray", "config": "vless://...", "icon": "flag:de" },
    { "name": "Work", "kind": "openvpn", "config": "client\nremote ...", "login": { "username": "", "password": "", "key_password": "" } }
  ]
}
```

- `kind` is `openvpn` for an OpenVPN profile and `v2ray` for everything else: V2Ray, WireGuard, SSH and proxy chains
- `config` is the share link, or an OpenVPN profile's whole text. A chain's link has the links of its servers in it, first to last, so it doesn't need the others
- `icon` and `login` can be missing. Logins are only in a file when that was chosen

Fields a reader doesn't know are ignored. A change that older versions can't ignore gets a new `format`.

## When opening one

Leonida refuses files over 8 MiB, more than 5,000 servers, a server over 1 MiB, and anything that isn't a valid server. OpenVPN profiles with options that run programs are refused too. Either every server in a file is fine or none is added. Every server gets a new id, and ones you already have are skipped.

## What it doesn't hide

That it's a Leonida file, and about how much is in it. The password is all that protects the rest: nobody can recover it, and a short or common one can be guessed.
