#!/usr/bin/env node
// Downloads xray-core for Android into the Android project's native
// libraries, as libxray.so: Android only lets an app run programs that it
// unpacks there. Its lists of countries and sites go along as libgeoip.so
// and libgeosite.so.
//
//   node scripts/fetch-xray-android.mjs
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { unzipEntry } from "./zip.mjs";

const VERSION = "v26.11.9";
const ABIS = { "arm64-v8a": "Xray-android-arm64-v8a.zip", x86_64: "Xray-android-amd64.zip" };

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const libs = join(root, "src-tauri", "gen", "android", "app", "src", "main", "jniLibs");

for (const [abi, asset] of Object.entries(ABIS)) {
  const dir = join(libs, abi);
  const stamp = join(dir, "xray.version");
  if (existsSync(stamp) && readFileSync(stamp, "utf8") === VERSION) continue;
  const url = `https://github.com/XTLS/Xray-core/releases/download/${VERSION}/${asset}`;
  console.log(`Downloading ${url}`);
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  const zip = Buffer.from(await res.arrayBuffer());
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "libxray.so"), unzipEntry(zip, "xray"));
  writeFileSync(join(dir, "libgeoip.so"), unzipEntry(zip, "geoip.dat"));
  writeFileSync(join(dir, "libgeosite.so"), unzipEntry(zip, "geosite.dat"));
  writeFileSync(stamp, VERSION);
}
