<p align="center">
  <img src="docs/hero.png" alt="Leonida on a computer and a phone, connected to a server in Frankfurt">
</p>

<div align="center">

A VPN client for **V2Ray**[^1], **OpenVPN** and **WireGuard**.<br>
Paste a link or drop in a file, pick a server, and slide to connect.

</div>

<p align="center">
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="docs/icons/get-windows.svg" alt="Download for Windows" height="48"></a>
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="docs/icons/get-macos.svg" alt="Download for macOS" height="48"></a>
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="docs/icons/get-linux.svg" alt="Download for Linux" height="48"></a>
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="docs/icons/get-android.svg" alt="Download for Android" height="48"></a>
</p>

<p align="center">
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="https://img.shields.io/github/v/release/Parsa3323/Leonida?style=flat-square&label=version&labelColor=232326&color=3aa876" alt="Newest version"></a>
  <a href="https://github.com/Parsa3323/Leonida/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/Parsa3323/Leonida/release.yml?style=flat-square&label=build&labelColor=232326" alt="Build"></a>
  <a href="https://github.com/Parsa3323/Leonida/releases"><img src="https://img.shields.io/github/downloads/Parsa3323/Leonida/total?style=flat-square&labelColor=232326&color=3aa876" alt="Downloads"></a>
</p>

<p align="center">
  <a href="https://leonidaclient.cv">Website</a> &nbsp;·&nbsp;
  <a href="https://leonidaclient.cv/docs/">Docs</a> &nbsp;·&nbsp;
  <a href="#install">Install</a> &nbsp;·&nbsp;
  <a href="#leonida-panel">Leonida Panel</a> &nbsp;·&nbsp;
  <a href="CHANGELOG.md">Changelog</a>
</p>

## What it does

| Feature | What you get |
|:--|:--|
| **Every&nbsp;common&nbsp;link** | VLESS, VMess, Trojan, Shadowsocks, WireGuard and OpenVPN side by side, and any SSH server you can sign in to |
| **Subscriptions** | Add a URL to get all its servers, with the data and days you have left |
| **The&nbsp;best&nbsp;servers&nbsp;first** | Every server is tested when Leonida opens. Leo-v1.5, a small model on your device, puts the ones likely to work best on top |
| **App&nbsp;by&nbsp;app** | Send all apps through the VPN, only some, or all but some |
| **A&nbsp;kill&nbsp;switch** | With all apps in the tunnel[^2], nothing gets out around it until you disconnect, even while it drops or changes servers |
| **A&nbsp;safety&nbsp;score** | Leonida tests the server you're on, scores it out of 10 and says why. It can find problems, not prove that a server is safe |
| **Paired&nbsp;devices** | Pair your phone and computers once, and on the same Wi-Fi each can connect through another's VPN with one tap |
| **Locked&nbsp;files&nbsp;and&nbsp;logins** | Save servers to a [`.leonida` file](docs/leonida-file.md) that only opens with your password. Logins stay in your system's own password store |

<details>
<summary><b>And more</b></summary>

- **Two networks together**, like Wi-Fi and mobile data or a cable, with Leo-v1.5 picking one for each connection
- **Panel accounts**: sign in with a username from a [Leonida Panel](#leonida-panel) and get the servers its owner chose for you
- **Updates in the background**, while the VPN is off, with only what changed downloaded. Critical ones download right away
- **Careful with profiles**: an OpenVPN profile that tries to run programs or load plugins is blocked
- **Safe through a sudden shutdown**: the internet works again on the next start, and nothing saved is lost
- **In the tray**: close the window and Leonida stays there, with a helmet that's green while you're connected
- **Leo-v1.5 learns without knowing you**: once a day, Help train AI sends how your servers did, without names, addresses or anything about you. It's part of Advanced server sorting, and stops when you turn that off

</details>

<p align="center">
  <img src="docs/screens.png" alt="On a computer, the settings with two apps chosen for the tunnel. On a phone, the list of servers with their latency">
  <br><sub>Shown with sample servers</sub>
</p>

## Install

Get the file for your system from the [latest release](https://github.com/Parsa3323/Leonida/releases/latest).

| System | File | Good to know |
|:--|:--|:--|
| **Windows** | `_x64-setup.exe` | Installs OpenVPN too, if you don't have it |
| **macOS** | `.dmg` | Intel and Apple silicon. OpenVPN is built in |
| **Linux** | `.deb`, `.rpm`, `.AppImage` | The `.deb` and `.rpm` install OpenVPN. The AppImage installs it the first time you use it |
| **Android** | `-android.apk` | Android 7 or newer. OpenVPN is built in |

> [!NOTE]
> The installers aren't signed by Microsoft or Apple yet, so your system may warn you the first time.

## How it connects

| Protocol | V2Ray | OpenVPN | WireGuard |
|:--|:--|:--|:--|
| **Runs on** | [xray-core](https://github.com/XTLS/Xray-core), included | [OpenVPN](https://github.com/OpenVPN/openvpn), installed on your system | xray-core too, with no driver to install |
| **Covers** | Browsers, all apps, or the ones you choose | The same. On a Mac, all apps or whatever the profile routes | Browsers, all apps, or the ones you choose |
| **Admin prompt** | Only for more than browsers, once per run | Yes, when it connects | Only for more than browsers, once per run |
| **Local ports** | On computers, HTTP `10809` and SOCKS `10808`, or free ones if those are taken | None | The same as V2Ray |

Servers from Marzban, 3x-ui, PasarGuard, Remnawave and similar panels keep what their panel sets, like mux, fragments and noise, as links or as whole Xray configs.

**SSH** servers and **Proxy Chain** are in the Add menu and work like the V2Ray ones. SSH carries no UDP[^3]. A chain goes through up to five of your servers in order, without OpenVPN, and an SSH server can only be its first.

With all apps tunneled, site names and IPv6 stay inside the tunnel too. [SECURITY.md](SECURITY.md) says what's covered and what isn't.

## On your phone

- V2Ray, WireGuard and OpenVPN through Android's own VPN, with all apps, only some, or all but some
- Widgets, a quick settings tile and the menu on Leonida's icon connect without opening the app
- Add servers by scanning a QR code, from a picture, or by opening an `.ovpn` file
- LeoShare: hold two phones with Leonida back to back, and a server goes from one to the other over NFC
- Share the connection over your hotspot. A computer with Leonida finds the phone by itself
- Use Wi-Fi and mobile data together, for the speed of both
- Block connections without the VPN, and save battery when it's low

The [docs](https://leonidaclient.cv/docs/android/) have the rest.

## Leonida Panel

Hand out servers to people without sending them links. The [panel](panel) runs on your own server with Docker and updates itself with one click.

| Mode | What it's for |
|:--|:--|
| **Host** | The panel runs the servers itself, and makes each person their own key or login on them |
| **Middleman** | You add servers you already have, or another panel like Marzban, and people reach them through this one |
| **Both** | Everything, with its own servers and the ones you add side by side in people's lists |

### People

- An account for each person, with their servers, a data limit and an end date
- They sign in from Leonida with a username, a link or a QR code, and their list stays up to date
- A subscription link for people who use other V2Ray apps

### Servers

- **From elsewhere**: files, share links, subscriptions, or a panel you already run, like Marzban, PasarGuard, Marzneshin, 3x-ui, x-ui, Hiddify or s-ui
- **Its own**: VLESS, VMess, Trojan, Shadowsocks and Hysteria 2 with TLS or Reality[^4], WireGuard and OpenVPN
- **Through the panel**: it passes people's traffic on, so their apps never see the server's own address
- **Packs**: put servers together, give people the pack, and change it for everyone at once

### Smart servers

- One server in people's list, called **Leoray** in Leonida, with a flow you draw that decides which server they get
- It can ask whether a server answers, its ping, the time, the device or the data left
- The panel can check whether people reach a server, and make a new one when they can't
- **Only in Leonida** keeps the servers inside from working in other apps

<p align="center">
  <img src="docs/panel-smart.png" alt="The flow editor, with the list of blocks on the left and blocks joined by lines">
</p>

### Upkeep

- Choose what a critical update does: install itself, ask first, or nothing
- An API for bots and scripts, with keys that only read or can also change things

Nothing is hosted for you. How to set one up, with HTTPS, is in the [docs](https://leonidaclient.cv/docs/panel/).

## Build it yourself

You need Node 22+, Rust 1.88+ and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```sh
npm install
npm run tauri dev      # run it
npm run tauri build    # build installers
```

<details>
<summary>Android</summary>

You also need Java 17, the Android SDK and NDK, and Rust's Android targets (`rustup target add aarch64-linux-android x86_64-linux-android`). Set `JAVA_HOME`, `ANDROID_HOME` and `NDK_HOME`, then:

```sh
npm run android dev                        # run it on a phone plugged in with USB debugging on
npm run android build -- --apk --target aarch64
```

</details>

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
  Settings.tsx          settings
  LoginDialog.tsx       OpenVPN sign-in
  UpdateButton.tsx      download ring and update button
  CriticalUpdate.tsx    bar for an update that can't wait
  PanelAsks.tsx         bar for a panel's question about its critical update
src-tauri/src/          Rust backend
  lib.rs                app state and commands
  profile.rs            share links and .ovpn files
  subscription.rs       subscriptions
  xray.rs, engine.rs    V2Ray through xray-core
  live.rs               app and system proxy changes while connected
  relay.rs              swaps the tunnel under OpenVPN (Android)
  tunnel.rs             the tunnel for all or some apps
  barrier/, guard.rs    the kill switch on computers
  openvpn.rs            OpenVPN
  credentials.rs        saved logins
  vault.rs              .leonida files, behind a password
  sysproxy.rs           system proxy
  updates.rs            background updates
  critical.rs           which updates can't wait, and what they block
  rank.rs               Advanced server sorting: what this device saw, and the model
  lesson.rs             Help train AI: what's sent for that, once a day
  through.rs            tests servers by loading a page through them
  notice.rs             a panel asking whether to install its critical update
  delta.rs, swap.rs     updates that download only what changed
  usage.rs              data used on panel servers, for their limits
  wireguard.rs          WireGuard files and links, and the handshake test
  ways/                 SSH, proxy chains, and Wi-Fi with mobile data together
  tray.rs, theme.rs     tray and icons
  mobile.rs             Android's VPN, and saved logins on phones
src-tauri/gen/android/  the Android app, with its VPN service in Kotlin
collector/              takes what Help train AI sends, on Cloudflare
scripts/                download the pinned xray and OpenVPN, build OpenVPN for Android, and the newest OpenVPN for macOS
design/                 icon sources
```

</details>

<details>
<summary>Release a new version</summary>

Push a tag, and [the release workflow](.github/workflows/release.yml) builds every installer, then publishes them together. Every version is an early release first:

```sh
git tag v0.2.1-dev.1
git push origin v0.2.1-dev.1
```

GitHub shows that one as a pre-release, and only people who turned on **Early releases** in Settings get it. Once it works, the same code comes out for everyone as `v0.2.1`. The workflow refuses it when there was no early release, or when the code changed since. Put the version from the tag in `package.json`, `tauri.conf.json` and `Cargo.toml` too. An early release takes its text from the "Unreleased" part of `CHANGELOG.md`.

Before anything comes out, [the updater test](.github/workflows/updater.yml) checks every file and signature, installs the version people have now on Windows and Linux, and waits until it has updated itself to the new one. If that fails, nothing is published.

Running copies of Leonida find the new release by themselves within 6 hours.

To make a release critical, start its part of `CHANGELOG.md` with a line that begins with `**Critical update.**`, followed by why. Every older Leonida, from 0.8.2 on, then downloads it within an hour, connected or not and also with **Update automatically** off, and installs it as soon as the VPN is off. Releases after it stay critical for copies that are older than it.

The words at the start pick the level. Someone who skipped several critical releases gets the strictest of them:

| Start the line with | Until it's installed |
| --- | --- |
| `**Critical update.**` | Everything works. It installs once the VPN is off |
| `**Critical update, no connecting.**` | Leonida can't connect. A connection that's on stays until the update is downloaded |
| `**Critical update, quarantine.**` | Leonida disconnects at once and uses the internet only to update |

To make a build of the panel critical, add the line `Panel-Critical: yes` to the message of a commit that changes `panel/`. Panels older than that build then do what their owner chose, also when a later build is the newest.

With the last two, people who can reach GitHub only through the VPN may have to get the update another way, so keep them for real emergencies.

Releases also get small updates, with only what changed since each of the last three. `scripts/deltas.mjs` makes them with the tool in `delta`, signs them with the updater key and lists them in `latest.json`. Leonida puts the new version together from the installed files and checks that it's exactly the released one, or else downloads the whole one. The `.deb` and `.rpm` always download whole.

Updates are signed. The public key is in `src-tauri/tauri.conf.json`, and the private key and its password are in the Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Keep a copy of that key somewhere safe: without it, installed copies can't be updated.

The Android app is signed with its own key, a keystore with the alias `leonida`. It goes in the Actions secrets `ANDROID_KEYSTORE`, as base64 (`base64 -w0 leonida-android.jks`), and `ANDROID_KEYSTORE_PASSWORD`. Without them a release has no Android app. Phones only accept an update signed with the same key as the copy they have, so keep this one safe too.

</details>

## More

| Page | What it has |
|:--|:--|
| [Docs](https://leonidaclient.cv/docs/) | How to use Leonida and Leonida Panel, from the first install to what every single setting in them does |
| [Changelog](CHANGELOG.md) | What each version brought, newest first |
| [Contributing](CONTRIBUTING.md) | Bug reports, ideas and fixes are welcome |
| [Privacy](PRIVACY.md) | What stays on your device, and who Leonida talks to |
| [Security](SECURITY.md) | What's covered, and how to report a problem privately |
| [Accessibility](ACCESSIBILITY.md) | What works with a keyboard, a screen reader or less motion |

Built with [Tauri](https://tauri.app), [xray-core](https://github.com/XTLS/Xray-core) (MPL 2.0) and [OpenVPN](https://github.com/OpenVPN/openvpn) (GPL 2.0). On phones and Macs, Leonida builds OpenVPN itself with [a small change](scripts/quicken-openvpn.sh) that makes it connect faster. Windows and Linux use it unmodified.

## License

Copyright © 2026 Parsa3323. All rights reserved. You can use the official releases for free, but not copy, change or redistribute Leonida without permission. See [LICENSE](LICENSE). The software it builds on keeps its own licenses.

[^1]: V2Ray is a family of ways to connect, like VLESS and VMess, made to look like ordinary web traffic.
[^2]: The tunnel is the encrypted path between your device and the VPN server.
[^3]: UDP is a fast way to send data that many calls and games use.
[^4]: Reality makes a server look like a well-known website to anyone checking it.
