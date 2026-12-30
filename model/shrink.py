"""Takes out what a trained model hardly uses, and trains the rest a little more.
python shrink.py <name> <width> <layers> <share to drop> <steps> <as>, like pro 2048 4 0.003 6000 pro-small"""
import json, math, sys
import torch
from torch import nn
from simulate import world
from train import DEVICE, OUT, compare, net


def linear(m):
    return [x for x in m if isinstance(x, nn.Linear)]


def build(layers):
    parts = []
    for i, (w, b) in enumerate(layers):
        l = nn.Linear(w.shape[1], w.shape[0])
        l.weight.data, l.bias.data = w.clone(), b.clone()
        parts += [l] + ([nn.ReLU()] if i < len(layers) - 1 else [])
    return nn.Sequential(*parts)


@torch.no_grad()
def says(m):
    """How much each inner number adds to what comes after it."""
    g, all_ = torch.Generator(DEVICE).manual_seed(3), linear(m)
    sums = [0] * (len(all_) - 1)
    for _ in range(20):
        h = world(500, 12, g)[0]
        for i, l in enumerate(all_[:-1]):
            h = l(h).relu()
            sums[i] = sums[i] + h.flatten(0, 1).pow(2).mean(0)
    return [s / 20 * n.weight.pow(2).sum(0) for s, n in zip(sums, all_[1:])]


def shrink(m, drop):
    layers, before = [], None
    said = says(m)
    for i, l in enumerate(linear(m)):
        w, b = l.weight.data, l.bias.data
        if before is not None:
            w = w[:, before]
        if i < len(said):
            much, order = said[i].sort(descending=True)
            n = int((much.cumsum(0) < much.sum() * (1 - drop)).sum()) + 1
            before = order[:n].sort().values
            w, b = w[before], b[before]
        layers.append((w, b))
    return build(layers)


def main():
    name, width, count, drop, steps, to = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), float(sys.argv[4]), int(sys.argv[5]), sys.argv[6]
    torch.set_default_device(DEVICE)
    m = net(width, count)
    m.load_state_dict(torch.load(f"{OUT}/{name}.pt", weights_only=True, map_location=DEVICE))
    m = shrink(m, drop)
    sizes = [l.out_features for l in linear(m)]
    print(to, sizes, f"{sum(p.numel() for p in m.parameters()) / 1e6:.2f}M numbers", compare(m)["model"], flush=True)
    g = torch.Generator(DEVICE).manual_seed(11)
    opt = torch.optim.AdamW(m.parameters(), lr=1e-4, weight_decay=1e-4)
    for i in range(steps):
        for p in opt.param_groups:
            p["lr"] = 2e-4 * min(1, (i + 1) / 100) * (0.5 + 0.5 * math.cos(math.pi * i / steps)) + 1e-7
        x, good, _ = world(160, 12, g)
        guess = m(x).squeeze(2)
        rel = lambda t: t - t.mean(1, keepdim=True)
        loss = ((guess - good) ** 2).mean() + ((rel(guess) - rel(good)) ** 2).mean()
        opt.zero_grad(set_to_none=True)
        loss.backward()
        nn.utils.clip_grad_norm_(m.parameters(), 1.0)
        opt.step()
    r = compare(m, 20000)
    torch.save(m.state_dict(), f"{OUT}/{to}.pt")
    json.dump(r, open(f"{OUT}/{to}.json", "w"), indent=1)
    print(to, "after", r["model"], flush=True)


if __name__ == "__main__":
    main()
