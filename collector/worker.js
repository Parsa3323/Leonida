// Takes what people who turned on "Help train Leo-v1" send, once a day each,
// and keeps it for training. Only what is checked here is kept: nothing says
// who sent it, which servers it's about, or the time of day it came.
//
// Runs on Cloudflare's free plan. There is no way to read anything from
// outside: that takes the owner's Cloudflare account.

const LARGEST = 64_000;
const SERVERS = 60;
const EVENTS = 64;
const PICKS = 40;
const DAYS = 90;

const whole = (n, most) => Number.isInteger(n) && n >= 0 && n <= most;
const only = (o, keys) =>
  o !== null && typeof o === "object" && !Array.isArray(o) && Object.keys(o).sort().join() === keys;

/** What of it is kept, or null when it isn't what Leonida sends. */
export function clean(b) {
  if (!only(b, "hour,phone,picks,servers,v,weekend") || b.v !== 1) return null;
  if (!whole(b.hour, 23) || typeof b.phone !== "boolean" || typeof b.weekend !== "boolean") return null;
  if (!Array.isArray(b.servers) || !b.servers.length || b.servers.length > SERVERS) return null;
  const servers = [];
  for (const s of b.servers) {
    // Its protocol, what Leo-v1 gave it or -1, and what was seen: minutes ago,
    // what, and its value in thousandths.
    if (!only(s, "e,p,r") || !whole(s.p, 7) || !whole(s.r + 1, 1001)) return null;
    if (!Array.isArray(s.e) || !s.e.length || s.e.length > EVENTS) return null;
    for (const e of s.e)
      if (!Array.isArray(e) || e.length !== 3 || !whole(e[0], 2880) || !whole(e[1], 7) || !whole(e[2], 3000))
        return null;
    servers.push([s.p, s.r, s.e]);
  }
  // Servers that were used: which of these, minutes ago, its place in the list
  // and how many there were, minutes on, megabytes or -1, and how it ended.
  if (!Array.isArray(b.picks) || b.picks.length > PICKS) return null;
  for (const p of b.picks) {
    if (!Array.isArray(p) || p.length !== 7) return null;
    const [at, ago, place, of, on, mb, end] = p;
    const fine =
      whole(at, servers.length - 1) && whole(ago, 2880) && whole(place, 99_999) && whole(of, 99_999) &&
      whole(on, 99_999) && whole(mb + 1, 10_000_000) && whole(end, 3);
    if (!fine) return null;
  }
  return { hour: b.hour, weekend: b.weekend, phone: b.phone, servers, picks: b.picks };
}

const say = (status) => new Response(null, { status });

export default {
  async fetch(request, env) {
    if (request.method !== "POST" || new URL(request.url).pathname !== "/v1") return say(404);
    // Against one computer filling it. Cloudflare counts this itself, for a minute.
    // Many people can share one address, as it comes through their VPN.
    const from = request.headers.get("cf-connecting-ip") ?? "";
    if (env.LIMIT && !(await env.LIMIT.limit({ key: from })).success) return say(429);
    if (Number(request.headers.get("content-length") ?? LARGEST + 1) > LARGEST) return say(413);
    let kept;
    try {
      const text = await request.text();
      if (text.length > LARGEST) return say(413);
      kept = clean(JSON.parse(text));
    } catch {
      return say(400);
    }
    if (!kept) return say(400);
    try {
      await env.DB.prepare("INSERT INTO batches (day, data) VALUES (?, ?)")
        .bind(new Date().toISOString().slice(0, 10), JSON.stringify(kept))
        .run();
    } catch {
      // The free plan's room for today is used up.
      return say(503);
    }
    return say(204);
  },

  // Once a day, what's old goes.
  async scheduled(_event, env) {
    const before = new Date(Date.now() - DAYS * 86_400_000).toISOString().slice(0, 10);
    await env.DB.prepare("DELETE FROM batches WHERE day < ?").bind(before).run();
  },
};
