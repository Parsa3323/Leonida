// Point latest.json at plain download links. The ones tauri-action writes go
// through GitHub's API, which refuses an address after 60 requests an hour.
// Usage: node plain-update-links.mjs assets.json latest.json https://github.com/…/download/v1.2.3/
import { readFileSync, writeFileSync } from "node:fs";

const [assetsFile, file, base] = process.argv.slice(2);
const names = new Map(JSON.parse(readFileSync(assetsFile, "utf8")).map((a) => [String(a.id), a.name]));
const latest = JSON.parse(readFileSync(file, "utf8"));
for (const p of Object.values(latest.platforms)) {
  if (!p.url.startsWith("https://api.github.com/")) continue;
  const name = names.get(p.url.split("/").pop());
  if (!name) throw new Error(`No asset for ${p.url}`);
  p.url = base + name;
}
writeFileSync(file, JSON.stringify(latest, null, 2));
