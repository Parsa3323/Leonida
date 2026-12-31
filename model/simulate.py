"""Simulated networks to train Leonida's server model on.

Nobody's connections are collected, so there's no real data to learn from.
This makes up households, internet providers and servers instead, with what
makes a low ping misleading in practice:

- a provider that blocks or slows a protocol, all day or in the evening, while
  the server still answers a ping
- servers behind a CDN, whose ping is only the way to the CDN's edge
- servers that are full in the evening, or slow at any time
- Hysteria 2 servers, which don't answer a TCP ping though they work
- outages that last from minutes to days, and connections that drop
- servers that answer a ping and let nothing through at all, as when the
  config is wrong or an account ran out

Most have what Leonida's test finds out too: whether a page loads through the
server, right after its ping.

The features here and in src-tauri/src/rank.rs have to stay the same.
"""
import math
import torch

EVENTS, KINDS = 16, 6
PING, TIMEOUT, CONNECTED, FAILED, DROPPED, SPEED = range(KINDS)
PER_EVENT = KINDS + 3
PROTOCOLS = 8  # vless, vmess, trojan, shadowsocks, hysteria2, wireguard, openvpn, other
CONTEXT = PROTOCOLS + 11
INPUTS = EVENTS * PER_EVENT + CONTEXT
HY2, WG, OVPN = 4, 5, 6
STEP = 0.5  # hours
GRID = 336  # a week


def lat(ms):
    return torch.log1p(ms) / 8


def spd(mbps):
    return torch.log1p(mbps * 1000) / 14


def world(W, S, g, events=None):
    """W households with S servers each. Gives features, how good each server
    really is now (0 to 1), and what the last ping said (inf for none)."""
    r = lambda *s: torch.rand(*s, generator=g)
    n = lambda *s: torch.randn(*s, generator=g)
    now_h, now_day = r(W, 1, 1) * 24, torch.randint(0, 7, (W, 1, 1), generator=g)
    ago = torch.arange(GRID).view(1, 1, GRID) * STEP  # hours before now
    hour = (now_h - ago) % 24
    evening = torch.exp(-(((hour - 21 + 12) % 24 - 12) ** 2) / 18)

    # The household: its line, how bad its evenings are, and what's blocked.
    line = torch.exp(n(W, 1) * 0.9 + 3.6)
    crowded = r(W, 1, 1) * 0.6
    home = 5 + 25 * r(W, 1) ** 2
    block = (r(W, PROTOCOLS) < 0.16).float() * (0.4 + 0.6 * r(W, PROTOCOLS))
    only_evening = (r(W, PROTOCOLS) < 0.4).float()
    throttle = (r(W, PROTOCOLS) < 0.15).float() * r(W, PROTOCOLS) * 0.9
    began = torch.where(r(W, PROTOCOLS) < 0.5, r(W, PROTOCOLS) * 168, torch.full((W, PROTOCOLS), 1e9))

    favourite = r(W, PROTOCOLS) ** 3
    proto = torch.multinomial(favourite + 0.02, S, replacement=True, generator=g)
    take = lambda t: t.gather(1, proto)
    rtt = home + torch.exp(n(W, S) * 0.75 + 4.3)
    cdn = (r(W, S) < 0.22) & (proto < 3)
    edge = home + 5 + 25 * r(W, S)
    cap = torch.exp(n(W, S) * 1.1 + 3.6)
    busy = r(W, S, 1) ** 1.5
    jitter = 0.03 + 0.25 * r(W, S) ** 3
    dropping = (r(W, S) ** 5) * 0.6
    flaky = (r(W, S) < 0.2).float() * r(W, S) * 0.5
    answers = torch.where(proto == HY2, (r(W, S) < 0.35).float(), torch.ones(W, S))

    # Answers, and never lets anything through. Some have many of those.
    useless = (r(W, S) < 0.7 * r(W, 1) ** 2).float()

    # Down for a while, now and then. From long ago to now.
    fails = 0.0005 + 0.05 * r(W, S) ** 6
    heals = 0.01 + 0.4 * r(W, S)
    s = r(W, S) < fails / (fails + heals)
    down = torch.empty(W, S, GRID, dtype=torch.bool)
    dice = r(W, S, GRID)
    for i in range(GRID - 1, -1, -1):
        s = torch.where(s, dice[:, :, i] > heals, dice[:, :, i] < fails)
        down[:, :, i] = s
    down = down.float()

    ev = 1 - take(only_evening).unsqueeze(2) * (1 - evening)
    blocked = take(block).unsqueeze(2) * ev * (ago < take(began).unsqueeze(2))
    load = (0.15 + 0.85 * evening) * busy
    path = rtt.unsqueeze(2) * (1 + 0.8 * load**2 + 0.5 * crowded * evening)
    ping_ms = torch.where(cdn.unsqueeze(2), edge.unsqueeze(2) * (1 + 0.3 * crowded * evening), path)
    speed = torch.minimum(cap.unsqueeze(2) * (1 - 0.92 * load), line.unsqueeze(2) * (1 - 0.6 * crowded * evening))
    speed = speed * (1 - take(throttle).unsqueeze(2) * ev) / (1 + (path / 400) ** 2)
    works = (1 - down) * (1 - blocked) * (1 - flaky.unsqueeze(2)) * (1 - useless.unsqueeze(2))
    fast = (torch.log1p(speed) / math.log(101)).clamp(max=1)
    near = 1 / (1 + (path / 180) ** 1.4)
    good = works * (1 - 0.5 * dropping.unsqueeze(2)) * (0.65 * fast + 0.35 * near)

    # What Leonida saw: tests of every server, and connections to some.
    T, C = 10, 12
    many = (r(W, 1) ** 1.5 * T).ceil()
    at = (r(W, T) ** 2.5) * 160
    at[:, 0] *= (r(W) < 0.35).float() + 0.0  # often tested just now
    seen = torch.arange(T).view(1, T) < many
    where = lambda x, a: x.gather(2, (a / STEP).long().clamp(0, GRID - 1))
    a = at.unsqueeze(1).expand(W, S, T)
    ok = (1 - where(down, a)) * answers.unsqueeze(2)
    ok = ok * torch.where((proto == WG).unsqueeze(2), 1 - where(blocked, a), torch.ones(1))
    ok = r(W, S, T) < ok * 0.985
    ms = where(ping_ms, a) * torch.exp(n(W, S, T).abs() * jitter.unsqueeze(2))
    kinds = [torch.where(ok, PING, TIMEOUT)]
    values = [torch.where(ok, lat(ms), 0.0)]
    times, valid = [a], [seen.unsqueeze(1).expand(W, S, T)]

    # A page through those that answered, or that never answer a ping anyway.
    # WireGuard's ping is a real handshake, and OpenVPN takes too long.
    loads = (r(W, 1, 1) < 0.8) & (ok | (proto == HY2).unsqueeze(2)) & ((proto != OVPN) & (proto != WG)).unsqueeze(2)
    passed = r(W, S, T) < where(works, a) * 0.98
    slow = 300 + where(path, a) * 4 * torch.exp(n(W, S, T) * 0.3)
    # Ahead of the pings, as it's newer when both were just now.
    kinds.insert(0, torch.where(passed, CONNECTED, FAILED))
    values.insert(0, torch.where(passed, lat(slow), 0.0))
    times.insert(0, (a - 0.002).clamp(min=0))
    valid.insert(0, valid[0] & loads)

    first = torch.where(ok[:, :, 0], ms[:, :, 0], 1e9)
    tries = (r(W, 1) ** 1.5 * (C + 1)).floor()
    taste = torch.log1p(first.clamp(max=5000)) + n(W, S) * 1.2
    pick = torch.multinomial(torch.softmax(-1.5 * taste, 1) + 1e-4, C, replacement=True, generator=g)
    when = (r(W, C) ** 2) * 160
    a = when.unsqueeze(1).expand(W, S, C)
    mine = (pick.unsqueeze(1) == torch.arange(S).view(1, S, 1)) & (torch.arange(C) < tries).unsqueeze(1)
    came = r(W, S, C) < where(works, a)
    fell = r(W, S, C) < dropping.unsqueeze(2)
    loaded = r(W, S, C) < 0.7  # not every connection carries enough to tell
    seen_speed = where(speed, a) * (0.25 + 0.75 * r(W, S, C))
    took = 300 + where(path, a) * 4 * torch.exp(n(W, S, C) * 0.3)
    kinds += [torch.where(came, CONNECTED, FAILED), torch.full((W, S, C), SPEED), torch.full((W, S, C), DROPPED)]
    values += [torch.where(came, lat(took), 0.0), spd(seen_speed), torch.zeros(W, S, C)]
    times += [a, (a - 0.1).clamp(min=0), (a - 0.3).clamp(min=0)]
    valid += [mine, mine & came & loaded, mine & came & fell]

    kind, value, time = torch.cat(kinds, 2), torch.cat(values, 2), torch.cat(times, 2)
    valid = torch.cat(valid, 2)
    if events is not None:  # what happened, for export.py
        events.update(kind=kind, value=value, time=time, valid=valid, proto=proto, hour=now_h, day=now_day)
    order = torch.where(valid, time, 1e9).argsort(stable=True, dim=2)[:, :, :EVENTS]
    kind, value, time, valid = (x.gather(2, order) for x in (kind, value, time, valid))
    e = torch.cat([
        torch.nn.functional.one_hot(kind, KINDS).float(),
        value.unsqueeze(3),
        (torch.log1p(time * 60) / 10).unsqueeze(3),
        torch.cos(2 * math.pi * time / 24).unsqueeze(3),
    ], 3) * valid.unsqueeze(3)

    # The newest test of each server, and how the others did in theirs.
    last = torch.where(ok[:, :, :], ms, 1e9)
    newest = torch.where(seen, at, 1e9).argmin(1).view(W, 1, 1).expand(W, S, 1)
    last = last.gather(2, newest).squeeze(2)
    any_ = seen.any(1, keepdim=True)
    good_ping = (last < 1e8) & any_
    lp = torch.where(good_ping, lat(last), 0.0)
    inf = torch.where(good_ping, lp, 9.0)
    count = good_ping.sum(1, keepdim=True)
    srt = inf.sort(1).values
    med = torch.where(count > 0, srt.gather(1, ((count - 1) // 2).clamp(min=0)), 0.0)
    low = torch.where(count > 0, srt[:, :1], 0.0)
    full = lambda x: x.expand(W, S).unsqueeze(2)
    ctx = torch.cat([
        torch.nn.functional.one_hot(proto, PROTOCOLS).float(),
        full(torch.sin(2 * math.pi * now_h[:, :, 0] / 24)),
        full(torch.cos(2 * math.pi * now_h[:, :, 0] / 24)),
        full((now_day[:, :, 0] >= 5).float()),
        valid.float().mean(2, keepdim=True),
        good_ping.float().unsqueeze(2),
        lp.unsqueeze(2),
        full(med),
        full(low),
        torch.where(good_ping, lp - low, 0.0).unsqueeze(2),
        full(torch.where(any_, 1 - count / S, 0.0)),
        full(any_.float()),
    ], 2)
    x = torch.cat([e.flatten(2), ctx], 2)
    return x, good[:, :, 0], torch.where(good_ping, last, torch.tensor(float("inf")))
