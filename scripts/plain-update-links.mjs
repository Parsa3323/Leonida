// Finish latest.json, the file Leonida's updater reads.
//
// Its links become plain download links: the ones tauri-action writes go
// through GitHub's API, which refuses an address after 60 requests an hour.
//
// It also gets the critical versions, so every older Leonida updates right
// away. A version is critical when the first line of its part of CHANGELOG.md
// starts with **Critical update**, **Critical update, no connecting** or
// **Critical update, quarantine**.
// Usage: node plain-update-links.mjs assets.json latest.json https://github.com/…/download/v1.2.3/ CHANGELOG.md
import { readFileSync, writeFileSync } from "node:fs";

const [assetsFile, file, base, changelog] = process.argv.slice(2);
const names = new Map(JSON.parse(readFileSync(assetsFile, "utf8")).map((a) => [String(a.id), a.name]));
const latest = JSON.parse(readFileSync(file, "utf8"));
for (const p of Object.values(latest.platforms)) {
  if (!p.url.startsWith("https://api.github.com/")) continue;
  const name = names.get(p.url.split("/").pop());
  if (!name) throw new Error(`No asset for ${p.url}`);
  p.url = base + name;
}
const levels = { "": "install", "no connecting": "block", quarantine: "quarantine" };
const critical = {};
for (const [, version, words] of readFileSync(changelog, "utf8").matchAll(/^## (\d+\.\d+\.\d+)\s+\*\*Critical update\b,?([^*]*)\*\*/gim)) {
  const level = levels[words.replace(/\.$/, "").trim().toLowerCase()];
  // Better no release than one that's less critical than it was meant to be.
  if (!level) throw new Error(`${version} has a level nobody knows: ${words.trim()}`);
  critical[version] = level;
}
if (Object.keys(critical).length) latest.critical = critical;
writeFileSync(file, JSON.stringify(latest, null, 2));
