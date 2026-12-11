#!/usr/bin/env node
// Downloads the official OpenVPN Windows installer that ships inside ours,
// into src-tauri/binaries/openvpn.msi, and checks its SHA-256.
// Only needed for release builds (see src-tauri/tauri.openvpn.conf.json).
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const NAME = "OpenVPN-2.7.9-I002-amd64.msi";
const SHA256 = "d050efadc6cabc4e304eb810dd7fedfc54b859d34730ab9cdcb22d61eb86ab7a";
const URL = `https://swupdate.openvpn.org/community/releases/${NAME}`;

const dest = join(dirname(fileURLToPath(import.meta.url)), "..", "src-tauri", "binaries", "openvpn.msi");
const sha = (buf) => createHash("sha256").update(buf).digest("hex");

if (existsSync(dest) && sha(readFileSync(dest)) === SHA256) process.exit(0);

console.log(`Downloading ${URL}`);
const res = await fetch(URL);
if (!res.ok) throw new Error(`${URL}: HTTP ${res.status}`);
const buf = Buffer.from(await res.arrayBuffer());
if (sha(buf) !== SHA256) throw new Error(`${NAME}: checksum mismatch, got ${sha(buf)}`);
mkdirSync(dirname(dest), { recursive: true });
writeFileSync(dest, buf);
console.log(`${NAME} ready at ${dest}`);
