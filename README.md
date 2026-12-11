<img src="docs/hero.png" alt="Leonida, connected to a server in Frankfurt">

<p>
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="docs/icons/get-windows.svg" alt="Download for Windows" height="48"></a>
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="docs/icons/get-macos.svg" alt="Download for macOS" height="48"></a>
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="docs/icons/get-linux.svg" alt="Download for Linux" height="48"></a>
</p>

[![Build](https://github.com/Parsa3323/Leonida/actions/workflows/build.yml/badge.svg)](https://github.com/Parsa3323/Leonida/actions/workflows/build.yml)

Leonida is a desktop VPN client for **V2Ray** and **OpenVPN**. Paste a link or drop in an `.ovpn` file, pick a server, and slide to connect.

```
  You                                                  Server
   ○ · · · · · · · · · · ·  slide  · · · · · · · · · · · ○
   ●━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━●
```

## What it does

| | |
|:--:|:--|
| <img src="docs/icons/link.svg" alt="" width="24"> | **Every common link.** VLESS, VMess, Trojan, Shadowsocks and OpenVPN profiles, side by side |
| <img src="docs/icons/list.svg" alt="" width="24"> | **Subscriptions.** Add a URL to get all its servers, with the data and days you have left |
| <img src="docs/icons/gauge.svg" alt="" width="24"> | **Latency at a glance.** Every server is tested when Leonida opens and after each refresh |
| <img src="docs/icons/apps.svg" alt="" width="24"> | **App by app.** Send all apps through a V2Ray tunnel, only some, or all but some |
| <img src="docs/icons/lock.svg" alt="" width="24"> | **Logins kept safe.** OpenVPN passwords live in your system's own password store, only if you say so |
| <img src="docs/icons/shield.svg" alt="" width="24"> | **Careful with profiles.** An OpenVPN profile that tries to run programs or load plugins is blocked |
| <img src="docs/icons/tray.svg" alt="" width="24"> | **Out of the way.** Close the window while connected and Leonida stays in the tray, where its helmet turns green |
| <img src="docs/icons/update.svg" alt="" width="24"> | **Quiet updates.** Leonida, xray and, on Windows, OpenVPN are checked for updates in the background |

## Screens

| Pick a server | Sign in once |
|:--:|:--:|
| <img src="docs/main.png" alt="The list of servers with their latency"> | <img src="docs/login.png" alt="The OpenVPN sign-in window"> |

<sub>Shown with sample servers.</sub>

## Install

Get the latest version from [Releases](https://github.com/Parsa3323/Leonida/releases/latest).

| System | File | Good to know |
|:--|:--|:--|
| Windows | `_x64-setup.exe` | Installs OpenVPN too, if you don't have it |
| macOS | `.dmg` | Intel and Apple silicon. OpenVPN comes from Homebrew on first use |
| Linux | `.deb`, `.rpm`, `.AppImage` | The `.deb` installs OpenVPN. For the others, install it yourself |

The installers aren't signed by Microsoft or Apple yet, so your system may warn you the first time.

## How it connects

| | V2Ray | OpenVPN |
|:--|:--|:--|
| **Runs on** | [xray-core](https://github.com/XTLS/Xray-core), included | [OpenVPN](https://github.com/OpenVPN/openvpn), installed on your system |
| **Covers** | Browsers, all apps, or the ones you choose | Whatever the profile routes, usually everything |
| **Admin prompt** | Only for more than browsers, once per run | Yes, when it connects |
| **Local ports** | HTTP `10809`, SOCKS `10808` | |

## Build it yourself

You need Node 22+, Rust 1.88+ and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```sh
npm install
npm run tauri dev      # run it
npm run tauri build    # build installers
```

<details>
<summary>On Debian or Ubuntu, install these first</summary>

```sh
sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf
```

</details>

<details>
<summary>Where things are</summary>

```
src/                    React interface
  App.tsx               main screen
  Slider.tsx            slide to connect
  LoginDialog.tsx       OpenVPN sign-in
  UpdateButton.tsx      download ring and update button
src-tauri/src/          Rust backend
  lib.rs                app state and commands
  profile.rs            share links and .ovpn files
  subscription.rs       subscriptions
  xray.rs, engine.rs    V2Ray through xray-core
  tunnel.rs             V2Ray for all or some apps
  openvpn.rs            OpenVPN
  credentials.rs        saved logins
  sysproxy.rs           system proxy
  updates.rs            background updates
  tray.rs, theme.rs     tray and icons
scripts/                download the pinned xray and OpenVPN
design/                 icon sources
```

</details>

<details>
<summary>Release a new version</summary>

Push a tag, and [the release workflow](.github/workflows/release.yml) builds every installer, then publishes them together:

```sh
git tag v0.2.0
git push origin v0.2.0
```

The version comes from the tag. Running copies of Leonida find the new release by themselves within 6 hours, which needs this repository to be public.

Once, before the first release, make a signing key:

1. Run `npx tauri signer generate -w leonida.key` outside this folder, and keep the file somewhere safe. Without it, installed copies can't be updated.
2. Put the public key in `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`.
3. Add the private key and its password to the repository's Actions secrets, as `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

</details>

## Credits

Built with [Tauri](https://tauri.app), [xray-core](https://github.com/XTLS/Xray-core) (MPL 2.0) and [OpenVPN](https://github.com/OpenVPN/openvpn) (GPL 2.0, unmodified).
