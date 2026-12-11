# Leonida

A cross-platform desktop VPN client for **V2Ray** (vmess, vless, trojan, shadowsocks) and **OpenVPN**, for Windows, macOS and Linux.

Built with [Tauri 2](https://tauri.app) (Rust backend) and React + TypeScript (Vite).

> **Status: scaffold.** You can import profiles and the UI tracks connect/disconnect state, but no tunnel is started yet. The next step is running xray-core and OpenVPN from the Rust side (`src-tauri/src/lib.rs`, see the `connect` command).

## Layout

```
src/                 React UI
  App.tsx            two-panel main screen: connection info and slider / profiles
  Slider.tsx         slide-to-connect control
  api.ts             typed wrappers around the Tauri commands
src-tauri/           Rust backend
  src/lib.rs         app state and Tauri commands
  src/profile.rs     profile model and share-link / .ovpn import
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
npm run tauri dev      # run the app with hot reload
npm run tauri build    # build installers for the current OS
```

Rust tests: `cd src-tauri && cargo test`.

## CI

`.github/workflows/build.yml` runs on every push to `main` and on pull requests. It lints and tests, then builds installers on Linux (`.deb`, `.rpm`, `.AppImage`), Windows (`.msi`, `.exe`) and macOS (universal `.dmg`) and uploads them as workflow artifacts. Builds are unsigned.
