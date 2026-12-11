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
import { inflateRawSync } from "node:zlib";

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

/** Pull one file out of a zip archive (stored or deflated). */
function unzipEntry(buf, name) {
  // End of central directory record
  let eocd = buf.length - 22;
  while (eocd >= 0 && buf.readUInt32LE(eocd) !== 0x06054b50) eocd--;
  if (eocd < 0) throw new Error("Not a zip file");
  let p = buf.readUInt32LE(eocd + 16);
  const count = buf.readUInt16LE(eocd + 10);
  for (let i = 0; i < count; i++) {
    const method = buf.readUInt16LE(p + 10);
    const size = buf.readUInt32LE(p + 20);
    const nameLen = buf.readUInt16LE(p + 28);
    const extraLen = buf.readUInt16LE(p + 30);
    const commentLen = buf.readUInt16LE(p + 32);
    const local = buf.readUInt32LE(p + 42);
    const entry = buf.toString("utf8", p + 46, p + 46 + nameLen);
    if (entry === name) {
      const lNameLen = buf.readUInt16LE(local + 26);
      const lExtraLen = buf.readUInt16LE(local + 28);
      const data = buf.subarray(local + 30 + lNameLen + lExtraLen, local + 30 + lNameLen + lExtraLen + size);
      return method === 0 ? data : inflateRawSync(data);
    }
    p += 46 + nameLen + extraLen + commentLen;
  }
  throw new Error(`${name} not found in archive`);
}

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
