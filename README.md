# Leonida

A cross-platform desktop VPN client for **V2Ray** (vmess, vless, trojan, shadowsocks) and **OpenVPN**, for Windows, macOS and Linux.

Built with [Tauri 2](https://tauri.app) (Rust backend) and React + TypeScript (Vite).

> **Status: early.** You can add subscriptions (with data and days left), import files or share links, and test latency to every server. Profiles are saved between runs. V2Ray profiles connect through a bundled xray-core and set the system proxy (HTTP 127.0.0.1:10809, SOCKS 127.0.0.1:10808). OpenVPN profiles run through the OpenVPN installed on the system, started with an admin prompt. The next step is running xray-core and OpenVPN from the Rust side (`src-tauri/src/lib.rs`, see the `connect` command).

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
scripts/fetch-xray.mjs  downloads the pinned xray-core build into src-tauri/binaries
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
```

Rust tests: `cd src-tauri && cargo test`.

## CI

`.github/workflows/build.yml` runs on every push to `main` and on pull requests. It lints and tests, then builds installers on Linux (`.deb`, `.rpm`, `.AppImage`), Windows (`.msi`, `.exe`) and macOS (universal `.dmg`) and uploads them as workflow artifacts. Builds are unsigned.
