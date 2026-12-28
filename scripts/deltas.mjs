// Make small updates: for each system, only what changed since each of the
// last few releases. The delta folder has the tool that makes them, and the
// app puts the new version together from what's installed.
//
// Usage: node deltas.mjs new-version folder https://github.com/…/download/v1.2.3/ latest.json old-version…
// The folder has each release's files in a folder named after its version.
// The deltas and their signatures go to folder/out, and latest.json lists
// them. Signs with TAURI_SIGNING_PRIVATE_KEY.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import path from "node:path";

const [version, dir, base, latestFile, ...olds] = process.argv.slice(2);
const out = path.join(dir, "out");
mkdirSync(out, { recursive: true });
const run = (cmd, args, options = {}) => execFileSync(cmd, args, { stdio: ["ignore", "pipe", "inherit"], ...options }).toString();
const tool = path.resolve("delta/target/release", process.platform === "win32" ? "leonida-delta.exe" : "leonida-delta");

const file = (v, end) => {
  const name = readdirSync(path.join(dir, v)).find((n) => n.endsWith(end));
  if (!name) throw new Error(`${v} has no ${end}`);
  return path.join(dir, v, name);
};
/** The files the Windows installer installs. */
const windows = (v) => {
  const to = path.join(dir, v, "windows");
  if (!existsSync(to)) {
    run("7z", ["x", "-y", `-o${to}`, file(v, "-setup.exe")]);
    // The installer's own, and the uninstaller, which it makes on the PC.
    for (const n of ["$PLUGINSDIR", "uninstall.exe"]) rmSync(path.join(to, n), { recursive: true, force: true });
    if (!existsSync(path.join(to, "leonida.exe"))) throw new Error(`${v}'s installer didn't unpack`);
  }
  return to;
};
/** The same files as one tar, always packed the same way. */
const pack = (v) => {
  const tar = path.resolve(dir, v, "windows.tar");
  if (!existsSync(tar)) run("tar", ["--force-local", "--format=ustar", "--sort=name", "--owner=0", "--group=0", "--numeric-owner", "--mode=644", "--mtime=@0", "-cf", tar, ...readdirSync(windows(v)).sort()], { cwd: windows(v) });
  return tar;
};
const macTar = (v) => {
  const tar = path.join(dir, v, "macos.tar");
  if (!existsSync(tar)) writeFileSync(tar, gunzipSync(readFileSync(file(v, ".app.tar.gz"))));
  return tar;
};
const mac = (v) => {
  const to = path.join(dir, v, "macos");
  if (!existsSync(to)) {
    mkdirSync(to);
    run("tar", ["--force-local", "-xf", path.resolve(macTar(v))], { cwd: to });
  }
  return path.join(to, readdirSync(to).find((n) => n.endsWith(".app")));
};

const systems = {
  windows: (old) => ["files", windows(old), pack(version)],
  macos: (old) => ["files", mac(old), macTar(version)],
  linux: (old) => ["file", file(old, ".AppImage"), file(version, ".AppImage")],
  android: (old) => ["zip", file(old, ".apk"), file(version, ".apk")],
};

const deltas = {};
for (const [system, from] of Object.entries(systems)) {
  for (const old of olds) {
    const name = `Leonida_${old}_to_${version}_${system}.delta`;
    const to = path.join(out, name);
    try {
      console.log(name, run(tool, [...from(old), to]).trim());
      run(process.execPath, ["node_modules/@tauri-apps/cli/tauri.js", "signer", "sign", to]);
      (deltas[system] ??= {})[old] = {
        url: base + name,
        signature: readFileSync(`${to}.sig`, "utf8").trim(),
        size: statSync(to).size,
      };
    } catch (e) {
      // That one then downloads the whole new version.
      console.log(`::warning::No small update from ${old} on ${system}: ${e.message}`);
      rmSync(to, { force: true });
    }
    rmSync(`${to}.sig`, { force: true });
  }
}
const latest = JSON.parse(readFileSync(latestFile, "utf8"));
latest.deltas = deltas;
writeFileSync(latestFile, JSON.stringify(latest, null, 2));
