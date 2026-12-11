# Leonida

A cross-platform desktop VPN client for **V2Ray** (vmess, vless, trojan, shadowsocks) and **OpenVPN**, for Windows, macOS and Linux.

Built with [Tauri 2](https://tauri.app) (Rust backend) and React + TypeScript (Vite).

> **Status: early.** You can add subscriptions (with data and days left), import files or share links, and test latency to every server. Profiles are saved between runs. V2Ray profiles connect through a bundled xray-core and set the system proxy (HTTP 127.0.0.1:10809, SOCKS 127.0.0.1:10808). OpenVPN profiles run through the OpenVPN installed on the system, started with an admin prompt. The Windows installer includes the official, unmodified OpenVPN installer (GPLv2, [source](https://github.com/OpenVPN/openvpn)) and runs it when OpenVPN is missing; the `.deb` depends on it, the `.rpm` recommends it, and on macOS it's installed through Homebrew on first connect. Profiles that try to run scripts or load plugins are blocked.

## Layout

```
src/                 React UI
  App.tsx            two-panel main screen: connection info and slider / profiles
  Slider.tsx         slide-to-connect control
  TitleBar.tsx       custom title bar per OS
  api.ts             typed wrappers around the Tauri commands
src-tauri/           Rust backend
  src/lib.rs         app state and Tauri commands
  src/profile.rs     profile model and share-link / .ovpn import
  src/subscription.rs  subscription fetch and usage header parsing
  src/xray.rs        share link -> xray-core config
  src/engine.rs      runs xray-core
  src/sysproxy.rs    system proxy on Windows, macOS, Linux (GNOME/KDE)
  src/openvpn.rs     installs and runs OpenVPN
  tauri.openvpn.conf.json  bundles OpenVPN into the Windows installer
scripts/fetch-xray.mjs  downloads the pinned xray-core build into src-tauri/binaries
scripts/fetch-openvpn.mjs  downloads the pinned OpenVPN installer for Windows
.github/workflows/   CI: lint, test, and build installers for all three OSes
```

## Development

Prerequisites: Node 22+, Rust (stable, 1.88+), and the [Tauri system dependencies](https://tauri.app/start/prerequisites/) for your OS. On Debian/Ubuntu:

```sh
sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf
```

Then:

```sh
npm install
npm run tauri dev      # downloads xray-core on first run, then starts the app
npm run tauri build    # build installers for the current OS

# Windows installer with OpenVPN included:
node scripts/fetch-openvpn.mjs
npm run tauri build -- --config src-tauri/tauri.openvpn.conf.json
```

Rust tests: `cd src-tauri && cargo test`.

## CI

`.github/workflows/build.yml` runs on every push to `main` and on pull requests. It lints and tests, then builds installers on Linux (`.deb`, `.rpm`, `.AppImage`), Windows (`.msi`, `.exe`) and macOS (universal `.dmg`) and uploads them as workflow artifacts. Builds are unsigned.
