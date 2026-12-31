// node --test collector/test.mjs
import { DatabaseSync } from "node:sqlite";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";
import worker, { clean } from "./worker.js";

const good = () => ({ v: 1, hour: 21, weekend: false, phone: true, servers: [{ p: 0, r: 912, e: [[130, 0, 571], [129, 7, 0]] }], picks: [[0, 12, 3, 80, 45, 120, 0]] });
function env(allowed = true) {
  const db = new DatabaseSync(":memory:");
  db.exec(readFileSync(new URL("schema.sql", import.meta.url), "utf8"));
  const prepare = (sql) => ({ bind: (...v) => ({ run: async () => db.prepare(sql).run(...v) }) });
  return { db, DB: { prepare }, LIMIT: { limit: async () => ({ success: allowed }) } };
}
const send = (e, body, path = "/v1", method = "POST") => {
  const text = method === "POST" ? (typeof body === "string" ? body : JSON.stringify(body)) : undefined;
  const headers = { "cf-connecting-ip": "203.0.113.7", "user-agent": "secret-agent" };
  if (text) headers["content-length"] = String(text.length);
  return worker.fetch(new Request("https://x.example" + path, { method, body: text, headers }), e).then((r) => r.status);
};

test("keeps what Leonida sends, and nothing about who sent it", async () => {
  const e = env();
  assert.equal(await send(e, good()), 204);
  const rows = e.db.prepare("SELECT * FROM batches").all();
  assert.equal(rows.length, 1);
  assert.deepEqual(Object.keys(rows[0]), ["day", "data"]);
  assert.match(rows[0].day, /^\d{4}-\d\d-\d\d$/);
  assert.doesNotMatch(JSON.stringify(rows), /203\.0|secret-agent/);
});

test("takes nothing else", async () => {
  const e = env();
  const but = (f) => { const b = good(); f(b); return b; };
  for (const bad of [
    "", "[]", "null", "{",
    but((b) => (b.name = "x")),
    but((b) => (b.v = 2)),
    but((b) => (b.hour = "21")),
    but((b) => (b.servers = [])),
    but((b) => delete b.picks),
    but((b) => (b.picks[0][0] = 1)),
    but((b) => (b.picks[0][6] = "a.example")),
    but((b) => (b.picks[0].push(1))),
    but((b) => (b.servers[0].r = -2)),
    but((b) => (b.servers[0].host = "a.example")),
    but((b) => (b.servers[0].e[0] = [1, 0, "a.example"])),
    but((b) => (b.servers[0].e[0] = [1, 0, 1.5])),
    but((b) => (b.servers = Array(61).fill(b.servers[0]))),
  ]) assert.ok([400, 413].includes(await send(e, bad)), JSON.stringify(bad));
  assert.equal(await send(e, " ".repeat(70_000)), 413);
  assert.equal(await send(e, null, "/v1", "GET"), 404);
  assert.equal(await send(e, good(), "/"), 404);
  assert.equal(await send(env(false), good()), 429);
  assert.equal(e.db.prepare("SELECT count(*) n FROM batches").get().n, 0);
  assert.ok(clean(good()));
});

test("says so when it's full, and drops what's old", async () => {
  const e = env();
  e.db.exec("INSERT INTO batches VALUES ('2020-01-01', '{}')");
  await send(e, good());
  await worker.scheduled(null, e);
  assert.equal(e.db.prepare("SELECT count(*) n FROM batches").get().n, 1);
  e.db.exec("DROP TABLE batches");
  assert.equal(await send(e, good()), 503);
});
