// Makes src-tauri/data/countries.bin: which country each IPv4 address belongs
// to, so the phone can tell where a server is without asking anyone. The
// result is committed. The list is geo-whois-asn-country, which is CC0:
//
//   https://cdn.jsdelivr.net/npm/@ip-location-db/geo-whois-asn-country/geo-whois-asn-country-ipv4.csv
//   node scripts/countries.mjs geo-whois-asn-country-ipv4.csv
//
// The file is one entry after another, in order: how far it starts after the
// one before, 7 bits a byte, lowest first, then the country's two letters as
// one number under 676, plus 1, in two bytes. 0 is nobody's.
import fs from "node:fs";

const num = (ip) => ip.split(".").reduce((a, b) => a * 256 + +b, 0);
const runs = [];
const add = (start, code) => {
  if (runs.length ? runs[runs.length - 1][1] !== code : code) runs.push([start, code]);
};
let next = 0;
for (const line of fs.readFileSync(process.argv[2], "utf8").split("\n")) {
  const [a, b, c] = line.trim().split(",");
  if (!/^[A-Z]{2}$/.test(c ?? "")) continue;
  if (num(a) > next) add(next, 0);
  add(num(a), (c.charCodeAt(0) - 65) * 26 + c.charCodeAt(1) - 64);
  next = num(b) + 1;
}
if (next < 2 ** 32) add(next, 0);
const out = [];
let at = 0;
for (const [start, code] of runs) {
  let gap = start - at;
  at = start;
  while (gap > 127) {
    out.push((gap % 128) | 128);
    gap = Math.floor(gap / 128);
  }
  out.push(gap, code & 255, code >> 8);
}
fs.mkdirSync("src-tauri/data", { recursive: true });
fs.writeFileSync("src-tauri/data/countries.bin", Buffer.from(out));
console.log(`${runs.length} entries, ${out.length >> 10} KB`);
