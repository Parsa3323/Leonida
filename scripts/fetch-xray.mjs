#!/usr/bin/env node
// Downloads the xray-core binary Tauri bundles as a sidecar, into
// src-tauri/binaries/xray-<target-triple>[.exe].
//
//   node scripts/fetch-xray.mjs                 # for this machine
//   node scripts/fetch-xray.mjs --target universal-apple-darwin
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { unzipEntry } from "./zip.mjs";

const VERSION = "v26.11.9";
const ASSETS = {
  "x86_64-pc-windows-msvc": "Xray-windows-64.zip",
  "aarch64-pc-windows-msvc": "Xray-windows-arm64-v8a.zip",
  "x86_64-apple-darwin": "Xray-macos-64.zip",
  "aarch64-apple-darwin": "Xray-macos-arm64-v8a.zip",
  "x86_64-unknown-linux-gnu": "Xray-linux-64.zip",
  "aarch64-unknown-linux-gnu": "Xray-linux-arm64-v8a.zip",
};

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const outDir = join(root, "src-tauri", "binaries");
const argIdx = process.argv.indexOf("--target");
const target =
  argIdx > 0
    ? process.argv[argIdx + 1]
    : execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (.+)$/m)[1].trim();

async function fetchBinary(triple) {
  const asset = ASSETS[triple];
  if (!asset) throw new Error(`No xray build known for ${triple}`);
  const url = `https://github.com/XTLS/Xray-core/releases/download/${VERSION}/${asset}`;
  console.log(`Downloading ${url}`);
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  const zip = Buffer.from(await res.arrayBuffer());
  return unzipEntry(zip, triple.includes("windows") ? "xray.exe" : "xray");
}

const ext = target.includes("windows") ? ".exe" : "";
const dest = join(outDir, `xray-${target}${ext}`);
const stamp = `${dest}.version`;
if (existsSync(dest) && existsSync(stamp) && readFileSync(stamp, "utf8") === VERSION) {
  process.exit(0);
}
mkdirSync(outDir, { recursive: true });

if (target === "universal-apple-darwin") {
  const parts = [];
  for (const t of ["x86_64-apple-darwin", "aarch64-apple-darwin"]) {
    const p = join(outDir, `xray-${t}`);
    writeFileSync(p, await fetchBinary(t));
    parts.push(p);
  }
  execFileSync("lipo", ["-create", "-output", dest, ...parts]);
} else {
  writeFileSync(dest, await fetchBinary(target));
}
if (!ext) chmodSync(dest, 0o755);
writeFileSync(stamp, VERSION);
console.log(`xray ${VERSION} ready at ${dest}`);
