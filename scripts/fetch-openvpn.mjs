#!/usr/bin/env node
// Downloads the official OpenVPN Windows installer that ships inside ours,
// into src-tauri/binaries/openvpn.msi. openvpn.net is blocked in some
// countries, so it falls back to the same file in the Chocolatey package.
// Either way the SHA-256 has to match.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { unzipEntry } from "./zip.mjs";

const NAME = "OpenVPN-2.7.9-I002-amd64.msi";
const SHA256 = "d050efadc6cabc4e304eb810dd7fedfc54b859d34730ab9cdcb22d61eb86ab7a";
const SOURCES = [
  { url: `https://swupdate.openvpn.org/community/releases/${NAME}` },
  { url: "https://community.chocolatey.org/api/v2/package/openvpn/2.7.9.2", entry: `tools/${NAME}` },
];

// Other systems get OpenVPN from their package manager.
if (process.platform !== "win32") process.exit(0);

const dest = join(dirname(fileURLToPath(import.meta.url)), "..", "src-tauri", "binaries", "openvpn.msi");
const sha = (buf) => createHash("sha256").update(buf).digest("hex");

if (existsSync(dest) && sha(readFileSync(dest)) === SHA256) process.exit(0);

for (const { url, entry } of SOURCES) {
  try {
    console.log(`Downloading ${url}`);
    const res = await fetch(url, { signal: AbortSignal.timeout(120_000) });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    let buf = Buffer.from(await res.arrayBuffer());
    if (entry) buf = unzipEntry(buf, entry);
    if (sha(buf) !== SHA256) throw new Error(`checksum mismatch, got ${sha(buf)}`);
    mkdirSync(dirname(dest), { recursive: true });
    writeFileSync(dest, buf);
    console.log(`${NAME} ready at ${dest}`);
    process.exit(0);
  } catch (e) {
    console.warn(`  ${e.message}${e.cause ? `: ${e.cause.message || e.cause.code}` : ""}`);
  }
}
throw new Error(`Couldn't download ${NAME}`);
