"""Trains the part of Leo-v1.5 that notices when a server starts acting
differently than it used to. python train.py [steps]

Nobody's connections are collected, so servers are made up here: how far away
they are, how their evenings are, how often they fail or drop, and how fast
they are. Half of them change at some moment, by being slower or quicker to
answer, by failing or dropping more, or by carrying less. What happens to every
server at once, like going from Wi-Fi to mobile data, isn't a change.

What the model is given here has to match `noticed` in src-tauri/src/rank.rs.
"""
import json, math, os, struct, sys, time
import torch
from torch import nn

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = f"{HERE}/out"
DEVICE = "cuda" if torch.cuda.is_available() else "cpu"
PING, TIMEOUT, CONNECTED, FAILED, DROPPED, SPEED = range(6)
EVENTS, EACH = 32, 11
INPUTS = EVENTS * EACH
WIDTH = 96


def servers(n, g):
    """What the model sees of n servers, whether each one changed, and whether
    enough was seen before and after to tell."""
    r = lambda *s: torch.rand(*s, generator=g)
    z = lambda *s: torch.randn(*s, generator=g)
    lat = lambda ms: torch.log1p(ms.clamp(1, 60000)) / 8
    # Times of what was seen, the newest first, in hours ago.
    seen = (3 + r(n, 1) * 30).floor()
    span = torch.exp(r(n, 1) * 5.2 + 1.0)  # from 3 hours to 3 weeks
    ago = (r(n, EVENTS) * span).sort(1).values * (r(n, 1) < 0.9) + r(n, 1) * 6
    here = torch.arange(EVENTS).view(1, -1) < seen
    now = r(n, 1) * 24
    hour = (now - ago) % 24
    evening = torch.exp(-(((hour - 21 + 12) % 24 - 12) ** 2) / 18)

    base = torch.exp(z(n, 1) * 0.75 + 4.6) + 10
    busy = r(n, 1) ** 2
    jitter = 0.03 + 0.3 * r(n, 1) ** 3
    fails = 0.02 + 0.5 * r(n, 1) ** 4
    drops = 0.6 * r(n, 1) ** 4
    fast = torch.exp(z(n, 1) * 1.1 + 3.2)

    changed = r(n, 1) < 0.5
    # Somewhere between the things that were seen.
    place = 2 + (r(n, 1) * (seen - 5).clamp(min=0)).floor()
    since = ago.gather(1, place.long().clamp(max=EVENTS - 1))
    after = changed & (ago < since)
    kind = torch.randint(0, 6, (n, 1), generator=g)
    some = lambda *k: sum((kind == i) for i in k).bool() & after
    times = 1.6 + 3 * r(n, 1)
    base = torch.where(some(0, 4), base * times, base.expand(n, EVENTS))
    base = torch.where(some(1), 8 + (base - 8) / times, base)
    fails = torch.where(some(2, 4), (fails + 0.35 + 0.5 * r(n, 1)).clamp(max=0.97), fails.expand(n, EVENTS))
    drops = torch.where(some(3), (drops + 0.4 + 0.4 * r(n, 1)).clamp(max=0.95), drops.expand(n, EVENTS))
    fast = torch.where(some(5, 4), fast / (3 + 12 * r(n, 1)), fast.expand(n, EVENTS))

    # Another network here moves every server, and so the others too.
    moved = (r(n, 1) < 0.35) & (ago < r(n, 1) * span)
    add = torch.where(moved, 20 + 150 * r(n, 1) ** 2, 0.0)
    line = torch.where(moved, 0.15 + 0.8 * r(n, 1), 1.0)
    out = (r(n, 1) < 0.1) & (ago < 1)  # the internet here is gone for a moment

    ping = (base * (1 + 0.8 * evening * busy) + add) * torch.exp(z(n, EVENTS).abs() * jitter)
    # The middle one of the others, tested at the same moment.
    others = (torch.exp(z(n, 1) * 0.4 + 4.6) + 10) * (1 + 0.25 * evening) * torch.exp(z(n, EVENTS) * 0.08) + add
    alone = (r(n, 1) < 0.25) | (r(n, EVENTS) < 0.05)

    test = r(n, EVENTS) < 0.25 + 0.65 * r(n, 1)
    dice, bad = r(n, EVENTS), (r(n, EVENTS) < fails) | out
    k = torch.where(test, torch.where(bad, TIMEOUT, PING), torch.where(bad, FAILED, CONNECTED))
    k = torch.where(~test & ~bad & (dice < drops), DROPPED, k)
    k = torch.where(~test & ~bad & (dice > 0.72), SPEED, k)
    mbps = fast * line * (1 - 0.6 * evening * busy) * (0.15 + 0.85 * r(n, EVENTS))
    value = torch.where(k == PING, lat(ping), torch.zeros(1))
    value = torch.where(k == CONNECTED, lat(300 + ping * 4 * torch.exp(z(n, EVENTS) * 0.3)), value)
    value = torch.where(k == SPEED, torch.log1p(mbps * 1000) / 14, value)
    beside = (k == PING) & ~alone
    e = torch.cat([
        nn.functional.one_hot(k, 6).float(),
        value.unsqueeze(2),
        (torch.log1p(ago * 60) / 10).unsqueeze(2),
        torch.cos(2 * math.pi * ago / 24).unsqueeze(2),
        torch.where(beside, value - lat(others), 0.0).unsqueeze(2),
        beside.float().unsqueeze(2),
    ], 2) * here.unsqueeze(2)
    n_after = (after & here).sum(1)
    n_before = (~after & here).sum(1)
    clear = ~changed.squeeze(1) | ((n_after >= 3) & (n_before >= 5))
    return e.flatten(1), changed.float().squeeze(1), clear


def rule(x):
    """Without a model: the last 4 pings against those before, and failures."""
    e = x.view(-1, EVENTS, EACH)
    p, bad, any_ = e[..., PING], e[..., TIMEOUT] + e[..., FAILED] + e[..., DROPPED], (e[..., :6].sum(2) > 0).float()
    new = (p.cumsum(1) <= 4).float() * p
    old = p - new
    mean = lambda w: (e[..., 6] * w).sum(1) / w.sum(1).clamp(min=1)
    first = (torch.arange(EVENTS) < 5).float()
    rate = lambda w: (bad * w).sum(1) / (any_ * w).sum(1).clamp(min=1)
    return (mean(new) - mean(old)).abs() * (old.sum(1) > 0) * 4 + (rate(first) - rate(1 - first)).clamp(min=0)


@torch.no_grad()
def scores(f, seed, n=400_000):
    """What it says of servers that stayed the same, and of those that changed."""
    g, same, new = torch.Generator(DEVICE).manual_seed(seed), [], []
    for _ in range(n // 20_000):
        x, y, clear = servers(20_000, g)
        s = f(x)
        same.append(s[y == 0]), new.append(s[(y == 1) & clear])
    return torch.cat(same), torch.cat(new)


def found(f, seed, false, limit_seed=5):
    """How many changes it finds, when it's wrong about this share of the rest."""
    limit = scores(f, limit_seed)[0].sort().values
    limit = limit[int(len(limit) * (1 - false))]
    same, new = scores(f, seed)
    return limit.item(), (same > limit).float().mean().item(), (new > limit).float().mean().item()


def main():
    steps = int(sys.argv[1]) if len(sys.argv) > 1 else 12000
    os.makedirs(OUT, exist_ok=True)
    torch.set_default_device(DEVICE)
    torch.manual_seed(1)
    g = torch.Generator(DEVICE).manual_seed(7)
    m = nn.Sequential(nn.Linear(INPUTS, WIDTH), nn.ReLU(), nn.Linear(WIDTH, WIDTH), nn.ReLU(), nn.Linear(WIDTH, 1))
    opt = torch.optim.AdamW(m.parameters(), lr=2e-3, weight_decay=1e-3)
    print("Leo-v1.5, noticing changes, on", DEVICE, flush=True)
    began, mean = time.time(), 0.0
    for i in range(steps):
        for p in opt.param_groups:
            p["lr"] = 2e-3 * min(1, (i + 1) / 200) * (0.5 + 0.5 * math.cos(math.pi * i / steps)) + 1e-6
        x, y, clear = servers(4096, g)
        loss = (nn.functional.binary_cross_entropy_with_logits(m(x).squeeze(1), y, reduction="none") * clear).sum() / clear.sum()
        opt.zero_grad(set_to_none=True)
        loss.backward()
        opt.step()
        mean = mean * 0.98 + loss.item() * 0.02 if i else loss.item()
        if i % (steps // 50) == 0 or i == steps - 1:
            print(f"{100 * (i + 1) // steps:3}%  mistakes {mean:.4f}  {time.time() - began:.0f}s", flush=True)
    # A byte for each weight, like the sorting part.
    layers = []
    with torch.no_grad():
        for l in m[::2]:
            scale = l.weight.abs().amax(1).clamp_min(1e-9) / 127
            small = (l.weight / scale[:, None]).round().clamp(-127, 127)
            l.weight.data = small * scale[:, None]
            layers.append((small, scale, l.bias))
    model = lambda x: m(x).squeeze(1)
    r = {}
    for false in (0.01, 0.002):
        limit, wrong, right = found(model, 99, false)
        r[f"model {false}"] = dict(wrong=round(wrong, 4), found=round(right, 4))
        _, wrong, right = found(rule, 99, false)
        r[f"rule {false}"] = dict(wrong=round(wrong, 4), found=round(right, 4))
    # Above 0 it has changed: wrong about 1 in 500 that stayed the same.
    with torch.no_grad():
        layers[-1][2].sub_(limit)
    out = b"LEOR2" + struct.pack("<I", len(layers))
    for small, scale, bias in layers:
        out += struct.pack("<II", small.shape[1], small.shape[0])
        out += scale.cpu().numpy().astype("<f4").tobytes() + bias.detach().cpu().numpy().astype("<f4").tobytes()
        out += small.T.contiguous().cpu().numpy().astype("i1").tobytes()
    open(f"{HERE}/change.part", "wb").write(out)
    json.dump(r, open(f"{OUT}/result.json", "w"), indent=1)
    x, y, clear = servers(200, torch.Generator(DEVICE).manual_seed(3))
    with torch.no_grad():
        json.dump(dict(x=x.tolist(), says=model(x).tolist()), open(f"{OUT}/cases.json", "w"))
    print(json.dumps(r, indent=1), len(out), "bytes", flush=True)


if __name__ == "__main__":
    main()
