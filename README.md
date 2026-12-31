<img src="docs/hero.png" alt="Leonida, connected to a server in Frankfurt">

<p>
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="docs/icons/get-windows.svg" alt="Download for Windows" height="48"></a>
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="docs/icons/get-macos.svg" alt="Download for macOS" height="48"></a>
  <a href="https://github.com/Parsa3323/Leonida/releases/latest"><img src="docs/icons/get-linux.svg" alt="Download for Linux" height="48"></a>
</p>

[![Build](https://github.com/Parsa3323/Leonida/actions/workflows/build.yml/badge.svg)](https://github.com/Parsa3323/Leonida/actions/workflows/build.yml)

Leonida is a desktop VPN client for **V2Ray**, **OpenVPN** and **WireGuard**. Paste a link or drop in an `.ovpn` or WireGuard file, pick a server, and slide to connect.

```
  You                                                  Server
   ○ · · · · · · · · · · ·  slide  · · · · · · · · · · · ○
   ●━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━●
```

## What it does

<img src="docs/icons/link.svg" alt="" width="20" align="top">&nbsp; **Every common link.** VLESS, VMess, Trojan, Shadowsocks, WireGuard and OpenVPN profiles, side by side, and any SSH server you can sign in to

<img src="docs/icons/list.svg" alt="" width="20" align="top">&nbsp; **Subscriptions.** Add a URL to get all its servers, with the data and days you have left. Lines it sends that are only information show under its name, as servers or not at all, as you choose

<img src="docs/icons/login.svg" alt="" width="20" align="top">&nbsp; **Panel accounts.** Sign in with a username from a Leonida Panel, and get the servers its owner chose for you

<img src="docs/icons/gauge.svg" alt="" width="20" align="top">&nbsp; **Latency at a glance.** Every server is tested when Leonida opens and after each refresh, and the fastest come first

<img src="docs/icons/apps.svg" alt="" width="20" align="top">&nbsp; **App by app.** Send all apps through V2Ray, OpenVPN or WireGuard, only some, or all but some

<img src="docs/icons/apps.svg" alt="" width="20" align="top">&nbsp; **Paired devices.** Pair your phone and computers once with a six-digit code, and on the same Wi-Fi each can connect through another's VPN with one tap, even while its own is on. A device with a green dot at the top shows while you're connected through one or sharing with one, and tapping it disconnects or stops sharing

<img src="docs/icons/lock.svg" alt="" width="20" align="top">&nbsp; **Logins kept safe.** OpenVPN passwords live in your system's own password store, only if you say so

<img src="docs/icons/lock.svg" alt="" width="20" align="top">&nbsp; **Files with a password.** Save the servers you choose to one `.leonida` file that only opens with your password, and add it on any device with Leonida. [How the file works](docs/leonida-file.md)

<img src="docs/icons/shield.svg" alt="" width="20" align="top">&nbsp; **A kill switch.** Turn on Block connections without the VPN, and with all apps in the tunnel, nothing gets out around it from connecting until you disconnect, even while it drops or changes servers

<img src="docs/icons/shield.svg" alt="" width="20" align="top">&nbsp; **Careful with profiles.** An OpenVPN profile that tries to run programs or load plugins is blocked

<img src="docs/icons/shield.svg" alt="" width="20" align="top">&nbsp; **Safe through a sudden shutdown.** If the computer turns off while connected, the internet works again on the next start, and nothing saved is lost

<img src="docs/icons/tray.svg" alt="" width="20" align="top">&nbsp; **Out of the way.** Close the window and Leonida stays in the tray, where its helmet turns green while you're connected

<img src="docs/icons/gauge.svg" alt="" width="20" align="top">&nbsp; **Leo-v1.** Leonida's own small model, which downloads by itself, for two options. Advanced server sorting puts the servers likely to work best first, not just the ones with the lowest ping. Testing the servers then also loads a tiny page from Cloudflare or Google through each, so those that answer and let nothing through go last. It learns from what your device saw, and none of that leaves it unless you turn on Help train Leo-v1, which sends it without names, addresses or anything about you. Smart network mixing has it use two networks at once, like Wi-Fi and mobile data or a cable, and pick one for each connection

<img src="docs/icons/shield.svg" alt="" width="20" align="top">&nbsp; **Advanced security.** After connecting, Leonida tests the server and gives it a score out of 10, with the reasons: whether it's encrypted, shows fake certificates, changes pages, leaks your address, or isn't in the country it says. You choose if it warns only about fake certificates and changed pages, at 6 out of 10 or less, or about any problem, or turn it off. It can't prove that a server is safe, only find problems. It needs Leo-v1, which downloads on its own

<img src="docs/icons/update.svg" alt="" width="20" align="top">&nbsp; **Updates in the background.** Leonida, xray and, on Windows, OpenVPN update in the background, while the VPN is off. Only what changed is downloaded, often a few MB. Critical updates download right away, and install as soon as the VPN is off

## Screens

| Pick a server | Choose what it covers | Sign in once |
|:--:|:--:|:--:|
| <img src="docs/main.png" alt="The list of servers with their latency"> | <img src="docs/settings.png" alt="The settings, with two apps chosen for the tunnel"> | <img src="docs/login.png" alt="The OpenVPN sign-in window"> |

<sub>Shown with sample servers.</sub>

## Install

Get the latest version from [Releases](https://github.com/Parsa3323/Leonida/releases/latest).

| System | File | Good to know |
|:--|:--|:--|
| Windows | `_x64-setup.exe` | Installs OpenVPN too, if you don't have it |
| macOS | `.dmg` | Intel and Apple silicon. OpenVPN is built in |
| Linux | `.deb`, `.rpm`, `.AppImage` | The `.deb` and `.rpm` install OpenVPN. The AppImage installs it the first time you use it |

The installers aren't signed by Microsoft or Apple yet, so your system may warn you the first time.

## How it connects

| | V2Ray | OpenVPN | WireGuard |
|:--|:--|:--|:--|
| **Runs on** | [xray-core](https://github.com/XTLS/Xray-core), included | [OpenVPN](https://github.com/OpenVPN/openvpn), installed on your system | xray-core too, with no driver to install |
| **Covers** | Browsers, all apps, or the ones you choose | The same. On a Mac, all apps or whatever the profile routes | Browsers, all apps, or the ones you choose |
| **Admin prompt** | Only for more than browsers, once per run | Yes, when it connects | Only for more than browsers, once per run |
| **Local ports** | HTTP `10809`, SOCKS `10808`, or free ones if those are taken | | The same as V2Ray |

**SSH** servers and **Proxy Chain** are in the Add menu, and work like the V2Ray ones. SSH takes a password or a private key, and carries no UDP, so apps use TCP through it. A chain goes through up to five of your servers in order. OpenVPN can't be in one, and an SSH server can only be its first.

## Leonida Panel

Hand out servers to people without sending them links. The panel in [`panel`](panel) runs on your own server with Docker, as a ready-made image that updates itself with one click.

**Pick what it does** at setup, and switch any time in Settings:

| Mode | What it's for |
| --- | --- |
| **Host** | The panel runs the servers itself |
| **Middleman** | You add servers from elsewhere, and people reach them through the panel |
| **Both** | Everything |

### People and accounts

- Make an account for each person, choose their servers and when access ends
- They sign in from Leonida with **Add → Panel account**, or with the panel's sign-in link or QR code
- Their list stays up to date, and they see their account and change their password in Leonida
- Data limits for a user, a server or the whole panel. One device per account
- A subscription link per user for other V2Ray apps. In a browser, the same link opens a page with their data, end date and OpenVPN and WireGuard files to download

### Servers from elsewhere

- Add servers from files, share links or subscription links
- Already run Marzban, PasarGuard, Marzneshin, 3x-ui, x-ui, Hiddify or s-ui? Add it with **Add → Another panel**, and each person gets their own account there, turned off, ended and counted with their account here
- **Through the panel**: people connect to the panel and it passes their traffic on, so their apps never reach the server's own address. Works for V2Ray, OpenVPN, WireGuard, subscriptions and other panels
- An icon or country flag for each server, shown in Leonida
- **Packs**: put servers and smart servers together on the **Packs** page and give people the pack. Change it once, and everyone who has it gets the change

### Servers it runs itself

- **Xray**: VLESS, VMess, Trojan, Shadowsocks (2022 too) or Hysteria 2, over raw TCP, WebSocket, gRPC, HTTPUpgrade, XHTTP or mKCP, with TLS or Reality. Start from a preset or set every option, with host settings for a CDN and your own JSON
- With all apps tunneled, site names and IPv6 stay inside the tunnel too. [SECURITY.md](SECURITY.md) says what's covered and what isn't
- Core settings for outbounds, routing and DNS, and logs a click away
- **WireGuard and OpenVPN** servers, with their network, encryption and connection settings
- Each person gets their own key or login, counted and cut off with their account
- More than one VPN server? Run a panel on each and add them to your main panel

### Smart servers

- One server in people's list, called **Leoray** in Leonida, with a flow behind it that decides which server they get. Make one on the panel's **Automation** page
- Draw the flow by dragging blocks in and joining them: Connect, If, Repeat, Wait and Show a message
- An If can ask whether a server answers, its ping, the time, the device or the data left. Leonida measures from the person's own device, so everyone gets what works for them
- Every few minutes, the panel can check whether people's apps reach a server, and make a new one on another port when they can't
- **Leoray in a click**: the panel makes the servers itself, Hysteria 2 and VLESS, and WireGuard where the machine can run it. Leonida uses the first that works, and moves to another when it stops answering
- **Only in Leonida**: turn it on and the servers inside work only in Leonida, disguised in a way only your panel has. Leave it off and other V2Ray apps can use them too
- Versions of Leonida that can't use one tell people to update

<img src="docs/panel-smart.png" alt="The flow editor, with the list of blocks on the left and blocks joined by lines">

### Keeping it up to date

- On Linux, the panel finds its own updates and installs them with a click. Under **Settings → Updates**, choose what a critical one does: **Install automatically**, **Warn** or **Ignore**. A switch downloads them automatically, ready to install
- **Warn** asks the people whose role is **Admin**, in their Leonida, whether to update. The notification stays until someone answers. That's all the role allows: admins can't open or change anything else in the panel
- When no admin is signed in or can be reached, the panel asks you with a browser notification instead. It asks for your permission when you choose Warn. Browsers only allow it on a panel with an `https://` address, or on the same computer
- Questions and answers only go over `https://`. Each question can be answered once, and the panel checks who's answering each time

### For scripts

- An API for bots and scripts, with keys that only read or can also change things

<img src="docs/panel.png" alt="Leonida Panel, with its users, their data used and how long each has left">

Nothing is hosted for you, and Leonida never looks for panels on its own. How to set one up, with HTTPS, is in the [docs](https://leonidaclient.cv/docs/#panel).

## Docs

How to use Leonida and what every setting does: [leonidaclient.cv/docs](https://leonidaclient.cv/docs/).

## Changes

What each version brought is in the [changelog](CHANGELOG.md).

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

Get it as an APK from the latest release. The phone app has its own look on three pages, Connection, Profiles and Settings, picked from a bar at the bottom, with V2Ray, WireGuard and OpenVPN through Android's own VPN. Connection shows the earth, with the server's country filled with its flag, in a ring of lines that lights up as you connect, then the time, the speed each way and the server. The lines show the last minute's speed, also from before you opened Leonida, and the earth and the time turn yellow while the phone saves battery. When a server's name doesn't say its country, the phone finds it from the server's address with a list that comes with Leonida, and once connected, for V2Ray and WireGuard, by asking Cloudflare through the connection where it comes out. Profiles and Settings are made of cards. While connected, a notification says so and names the server, and expanding it shows the time, the speed each way and a Disconnect button, another tells you if the connection ends on its own, and another if it's on but nothing gets through while the screen is on. On Android 16 and later it becomes a live notification while other devices use the connection, over the hotspot or paired. Save battery, which is on at first, goes by the battery's level and how long Android says it will last: when it's low, Leonida updates its notification less often and skips animations, timed refreshes and looking for devices, and when it's nearly empty, it disconnects, closes and says so in a notification. Assistants and Samsung routines can connect and disconnect it, where the phone allows them to. A new release shows as a pill at the top right: tap it to download, then again to open Android's own install screen for the new version. It resizes smoothly to its new words after each tap. The Tunnel settings choose all apps, only some, or all but some, from a list of the phone's apps. Use Wi-Fi and mobile data together, off at first, spreads the connections to a VLESS, VMess or Trojan server over both networks, so pages, videos and downloads that open several get the speed of both. One single connection stays on one network. With Change apps without reconnecting on, there and on a computer, that choice applies right away while connected. With Block connections without the VPN on, which needs all apps in the tunnel, no app reaches the internet around the VPN from connecting until you disconnect: while it connects, changes servers or drops, everything waits, and a notification and the Connection page offer Unblock. Android itself has to do that after a restart, or if it closes Leonida. Android doesn't pass a hotspot's traffic through VPN apps, so Share over the hotspot offers the connection as an HTTP and SOCKS proxy on the hotspot instead, and shows the address to set on the other device. It opens on Leonida's helmet, and shows placeholder shapes while things load. The + in Profiles opens a menu with QR code, which scans a subscription link, share links or a panel's sign-in code with the camera, also offline and without Google Play, or from a picture in the gallery. An `.ovpn` file opened in the file manager can be added with Leonida, and each subscription and Local has its own test button, with a subscription's other options behind ⋮. Pulling the profile list down refreshes subscriptions, tests the servers and looks for a new Leonida, and the page tabs sit in a floating pill at the bottom, which you can also slide a finger along to move between pages. Swiping sideways on an empty part of a page does the same. A subscription's name and buttons stay at the top while you scroll through its servers. A computer running Leonida on the phone's hotspot finds the phone by itself: Profiles shows the phone and the server it's using, and Connect through it sends the computer's traffic through the phone's connection, with a username and password if the phone set one. OpenVPN profiles ask for their login or key password the same way as on a computer, and the phone app carries its own OpenVPN. When the phone changes between Wi-Fi and mobile data, Leonida reaches the server again at once from the new network. The VPN keeps running after you swipe Leonida away from recent apps, and holding Leonida's icon lists your servers with their flags: tapping one connects to it without opening Leonida, apart from OpenVPN servers, which may need a login. While connected, Disconnect comes first. With no servers yet, it offers Add server, Scan QR code and Paste a link. Three home screen widgets show whether Leonida is connected, a small button, a square one with the server and how long, and a wide one, and a quick settings tile does the same. Their button connects to the last server or disconnects right there, without opening Leonida. They can be resized, and the wide one made taller shows the server, the time connected and the protocol. A fourth widget lists your servers with their flags: tap one to pick it, then its button connects to it. Its small button tests the servers. Assistants can use Leonida on Android 16 and later, without opening it: connect, disconnect, say whether it's on, list the servers and pick one by name or country, through Android's app functions. Android lets only the assistants it trusts do that, and they get the servers' names, countries and protocols, never an address or a login. OpenVPN servers still connect from inside Leonida. Gemini uses only apps that Google accepted from Google Play, so not Leonida yet. On Samsung phones, a routine can do it too: under "Open an app or do an app action", Leonida offers Connect, Disconnect and your first servers. Android's backups leave Leonida out, so your servers and logins stay on the phone. Only the circle and the space just around it connect, and tapping anywhere else on a widget opens Leonida. Widgets connect even when Leonida isn't running. Holding the tile opens Leonida. If connecting or disconnecting fails, the slider turns red as it slides back and the screen shakes, with a tick for every swing. On a computer, only the slider turns red. The QR code scanner shows a frame to aim with, and holding a server or subscription blurs the page behind it and opens a menu, where a server has Connect and Share.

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
  lesson.rs             Help train Leo-v1: what's sent for that, once a day
  through.rs            tests servers by loading a page through them
  notice.rs             a panel asking whether to install its critical update
  delta.rs, swap.rs     updates that download only what changed
  usage.rs              data used on panel servers, for their limits
  wireguard.rs          WireGuard files and links, and the handshake test
  ways/                 SSH, proxy chains, and Wi-Fi with mobile data together
  tray.rs, theme.rs     tray and icons
  mobile.rs             Android's VPN, and saved logins on phones
src-tauri/gen/android/  the Android app, with its VPN service in Kotlin
collector/              takes what Help train Leo-v1 sends, on Cloudflare
scripts/                download the pinned xray and OpenVPN, build OpenVPN for Android, and the newest OpenVPN for macOS
design/                 icon sources
```

</details>

<details>
<summary>Release a new version</summary>

Push a tag, and [the release workflow](.github/workflows/release.yml) builds every installer, then publishes them together:

```sh
git tag v0.2.1
git push origin v0.2.1
```

The version comes from the tag. Running copies of Leonida find the new release by themselves within 6 hours.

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

## Contributing

Bug reports, ideas and fixes are welcome. How to help is in the [contributing guide](CONTRIBUTING.md).

## Credits

Built with [Tauri](https://tauri.app), [xray-core](https://github.com/XTLS/Xray-core) (MPL 2.0) and [OpenVPN](https://github.com/OpenVPN/openvpn) (GPL 2.0). On phones and Macs, Leonida builds OpenVPN itself with [a small change](scripts/quicken-openvpn.sh) that makes it connect faster. Windows and Linux use it unmodified.

## Accessibility

What works with a keyboard, a screen reader or less motion, and what doesn't yet, is on the [accessibility page](ACCESSIBILITY.md).

## Privacy

What stays on your device, who Leonida talks to, and what Help train Leo-v1 sends when you turn it on, is in the [privacy policy](PRIVACY.md).

## Security

Found a security problem? Please report it privately, as described in the [security policy](SECURITY.md).

## License

Copyright © 2026 Parsa3323. All rights reserved. You can use the official releases for free, but not copy, change or redistribute Leonida without permission. See [LICENSE](LICENSE). The software it builds on keeps its own licenses.
