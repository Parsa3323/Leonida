"""Trains Leonida's server model. python train.py <name> <width> <layers> <steps>"""
import json, math, os, sys, time
import torch
from torch import nn
from simulate import INPUTS, world

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "out")


# The graphics card when PyTorch can use one, which is many times faster.
DEVICE = "cuda" if torch.cuda.is_available() else "cpu"


def net(width, layers):
    parts, size = [], INPUTS
    for _ in range(layers):
        parts += [nn.Linear(size, width), nn.ReLU()]
        size = width
    return nn.Sequential(*parts, nn.Linear(size, 1))


def last(x):
    """Those that let nothing through when it was last tried go last, as
    `useless` in src-tauri/src/rank.rs has it."""
    e = x[:, :, :144].view(*x.shape[:2], 16, 9)
    # The newest of connected, failed and speed. Within a day.
    tried = (e[..., 2] + e[..., 3] + e[..., 5]) > 0
    newest = tried & (tried.cumsum(2) == 1)
    return ((e[..., 3] * newest * (e[..., 7] < 0.7273)).sum(2) > 0).float()


def rules(x):
    """Ping with a rule of thumb: what failed lately goes last."""
    e = x[:, :, :144].view(*x.shape[:2], 16, 9)
    recent = (e[..., 7] < 0.75).float()
    bad = ((e[..., 3] + e[..., 4] * 0.5 + e[..., 1]) * recent).sum(2)
    fine = (e[..., 2] * recent).sum(2)
    ctx = x[:, :, 144:]
    return -(ctx[..., 13] + (1 - ctx[..., 12]) * 0.9 + 0.35 * bad - 0.1 * fine)


@torch.no_grad()
def compare(model, worlds=6000, servers=12, seed=999):
    g = torch.Generator(DEVICE).manual_seed(seed)
    got = {k: [] for k in ("best possible", "random", "ping", "rules", "model", "model and last")}
    for _ in range(worlds // 500):
        x, good, ping = world(500, servers, g)
        pick = lambda s: good.gather(1, s.argmax(1, keepdim=True)).squeeze(1)
        got["best possible"].append(good.max(1).values)
        got["random"].append(good[:, 0])
        got["ping"].append(pick(-ping.nan_to_num(posinf=1e9)))
        got["rules"].append(pick(rules(x)))
        says = model(x).squeeze(2)
        got["model"].append(pick(says))
        got["model and last"].append(pick(says - 10 * last(x)))
    out = {k: torch.cat(v) for k, v in got.items()}
    return {k: {"quality": round(v.mean().item(), 4), "dead": round((v < 0.05).float().mean().item(), 4)} for k, v in out.items()}


def main():
    name, width, layers, steps = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
    torch.set_num_threads(int(os.environ.get("THREADS", "10")))
    torch.set_default_device(DEVICE)
    torch.manual_seed(1)
    g = torch.Generator(DEVICE).manual_seed(int(os.environ.get("SEED", "7")))
    m = net(width, layers)
    params = sum(p.numel() for p in m.parameters())
    print(name, "on", DEVICE, f"{params / 1e6:.2f}M numbers, {params * 4 / 1e6:.1f} MB", flush=True)
    opt = torch.optim.AdamW(m.parameters(), lr=1e-3, weight_decay=1e-4)
    top = 1e-3 if width < 1000 else 3e-4
    started, seen = time.time(), 0.0
    for i in range(steps):
        lr = top * min(1, (i + 1) / 200) * (0.5 + 0.5 * math.cos(math.pi * i / steps)) + 1e-6
        for p in opt.param_groups:
            p["lr"] = lr
        x, good, _ = world(160, 12, g)
        guess = m(x).squeeze(2)
        # How good each one is, and which of the list is better.
        rel = lambda t: t - t.mean(1, keepdim=True)
        loss = ((guess - good) ** 2).mean() + ((rel(guess) - rel(good)) ** 2).mean()
        opt.zero_grad(set_to_none=True)
        loss.backward()
        nn.utils.clip_grad_norm_(m.parameters(), 1.0)
        opt.step()
        seen = seen * 0.98 + loss.item() * 0.02 if i else loss.item()
        if i % max(1, steps // 100) == 0 or i == steps - 1:
            print(f"{i} loss {seen:.4f} {time.time() - started:.0f}s", flush=True)
            torch.save(m.state_dict(), f"{OUT}/{name}.pt")
    r = compare(m)
    r["megabytes"] = round(params * 4 / 1e6, 1)
    json.dump(r, open(f"{OUT}/{name}.json", "w"), indent=1)
    for k, v in r.items():
        print(k, v)


if __name__ == "__main__":
    main()
