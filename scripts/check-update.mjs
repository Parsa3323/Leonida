// The last look at a release before anyone can get it: would every copy of
// Leonida out there accept this update? Stops the release if not.
//
// Usage: node check-update.mjs new-version folder old-version…
// The folder has each version's files, and their latest.json, in a folder
// named after the version.
import { createHash, createPublicKey, verify } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";

const [version, dir, ...olds] = process.argv.slice(2);
const conf = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")).plugins.updater;
const wrong = [];
const check = (ok, what) => (console.log(`${ok ? "ok   " : "WRONG"} ${what}`), ok || wrong.push(what));

/** a comes before b, as the updater sees it. */
const before = (a, b) => {
  const parts = (v) => [...v.split("-")[0].split(".").map(Number), Number(v.match(/-dev\.(\d+)$/)?.[1] ?? Infinity)];
  const [x, y] = [parts(a), parts(b)];
  const i = x.findIndex((n, i) => n !== y[i]);
  return i >= 0 && x[i] < y[i];
};
const lines = (b64) => Buffer.from(b64, "base64").toString().split("\n");
/** Leonida's key, as minisign writes it: 2 bytes, 8 of an id, then the key. */
const key = Buffer.from(lines(conf.pubkey)[1], "base64");
const ours = createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]), format: "der", type: "spki" });
const signed = (bytes, signature) => {
  const s = Buffer.from(lines(signature)[1], "base64");
  if (!s.subarray(2, 10).equals(key.subarray(2, 10))) return false;
  const text = s.subarray(0, 2).toString() === "ED" ? createHash("blake2b512").update(bytes).digest() : bytes;
  return verify(null, text, ours, s.subarray(10));
};

const here = path.join(dir, version);
const latest = JSON.parse(readFileSync(path.join(here, "latest.json"), "utf8"));
const base = `https://github.com/${process.env.GITHUB_REPOSITORY ?? "Parsa3323/Leonida"}/releases/download/v${version}/`;
/** The file a link in latest.json leads to, if it's in this release. */
const linked = (url) => {
  const file = path.join(here, url.slice(base.length));
  return url.startsWith(base) && existsSync(file) ? readFileSync(file) : null;
};

check(latest.version === version, `latest.json is for ${version}`);
for (const old of olds) check(before(old, version), `${old} sees ${version} as newer`);
for (const system of ["windows-x86_64", "linux-x86_64", "darwin-x86_64", "darwin-aarch64"]) {
  const p = latest.platforms[system];
  const file = p && linked(p.url);
  check(file, `${system} has its file`);
  if (file) check(signed(file, p.signature), `${system} is signed with Leonida's key`);
}
for (const [system, all] of Object.entries(latest.deltas ?? {}))
  for (const [old, d] of Object.entries(all)) {
    const file = linked(d.url);
    check(file && signed(file, d.signature), `the small update from ${old} on ${system} is there and signed`);
  }

// Android only puts an app over another with the same key and no lower number.
const apk = (v) => readdirSync(path.join(dir, v)).map((n) => path.join(dir, v, n)).find((n) => n.endsWith(".apk"));
const tools = path.join(process.env.ANDROID_HOME ?? "", "build-tools");
if (check(apk(version), "the Android app is there") && existsSync(tools)) {
  const newest = path.join(tools, readdirSync(tools).sort((a, b) => a.localeCompare(b, "en", { numeric: true })).pop());
  const run = (tool, ...args) => execFileSync(path.join(newest, tool), args, { maxBuffer: 1 << 26 }).toString();
  const about = (file) => ({
    code: Number(run("aapt", "dump", "badging", file).match(/versionCode='(\d+)'/)[1]),
    name: run("aapt", "dump", "badging", file).match(/versionName='([^']*)'/)[1],
    key: run("apksigner", "verify", "--print-certs", file).match(/SHA-256 digest: (\w+)/)[1],
  });
  const now = about(apk(version));
  check(now.name === version, `the Android app is ${version}`);
  for (const old of olds.filter(apk)) {
    const was = about(apk(old));
    check(was.key === now.key, `Android: ${old} has the same key`);
    check(was.code <= now.code, `Android: ${old} has no higher number`);
  }
}
if (wrong.length) {
  console.log(`::error::This update wouldn't work: ${wrong.join("; ")}`);
  process.exit(1);
}
