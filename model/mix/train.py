"""Trains the part of Leo-v1.5 that mixes networks. python train.py <rounds> <seconds of simulating each> <width>
Each round plays days with the model of the round before, tries both networks at
some moments, and learns which one turned out better."""
import math, os, struct, subprocess, sys
import numpy as np, torch
from torch import nn

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "out")
EACH, INPUTS = 17, 36
DEVICE = "cuda" if torch.cuda.is_available() else "cpu"


def moments(i, seconds, model):
    f = f"{OUT}/m{i}.bin"
    args = [f"{OUT}/mix", "moments", str(100 + i), str(seconds), f] + ([model] if model else [])
    print(subprocess.run(args, check=True, capture_output=True, text=True).stdout.strip(), flush=True)
    d = torch.from_numpy(np.fromfile(f, "<f4").reshape(-1, INPUTS + 1))
    os.remove(f)
    return d.to(DEVICE)


def swap(x):
    """The same with the networks the other way around."""
    return torch.cat([x[:, EACH:2 * EACH], x[:, :EACH], -x[:, 2 * EACH:2 * EACH + 1], x[:, 2 * EACH + 1:]], 1)


def fit(d, width, epochs):
    d = d[torch.randperm(len(d), device=DEVICE)]
    test, d = d[:20000], d[20000:]
    m = nn.Sequential(nn.Linear(INPUTS, width), nn.ReLU(), nn.Linear(width, width), nn.ReLU(), nn.Linear(width, 1)).to(DEVICE)
    opt = torch.optim.AdamW(m.parameters(), lr=2e-3, weight_decay=1e-3)
    size, step = 4096, 0
    total = epochs * (len(d) // size)
    for _ in range(epochs):
        order = torch.randperm(len(d), device=DEVICE)
        for k in range(len(d) // size):
            b = d[order[k * size:(k + 1) * size]]
            x, y = b[:, :INPUTS], b[:, INPUTS]
            for p in opt.param_groups:
                p["lr"] = 2e-3 * (0.5 + 0.5 * math.cos(math.pi * step / total)) + 1e-6
            loss = ((m(x).squeeze(1) - y) ** 2).mean() + ((m(swap(x)).squeeze(1) + y) ** 2).mean()
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
            step += 1
    with torch.no_grad():
        x, y = test[:, :INPUTS], test[:, INPUTS]
        won = lambda pick: (y * torch.sign(pick)).mean().item()
        print(f"gain a moment: rule {won(x[:, 2 * EACH]):.4f}, model {won(m(x).squeeze(1)):.4f}, knowing {y.abs().mean().item():.4f}", flush=True)
    return m


def save(m, file):
    out = b"LEOM1" + struct.pack("<I", 3)
    for l in (x for x in m if isinstance(x, nn.Linear)):
        out += struct.pack("<I", l.out_features)
        out += l.weight.detach().cpu().numpy().astype("<f4").tobytes() + l.bias.detach().cpu().numpy().astype("<f4").tobytes()
    open(file, "wb").write(out)


def main():
    rounds, seconds, width = (int(a) for a in sys.argv[1:4])
    torch.manual_seed(1)
    print("on", DEVICE, flush=True)
    kept, model = [], None
    for i in range(rounds):
        kept = (kept + [moments(i, seconds, model)])[-6:]
        m = fit(torch.cat(kept), width, 12)
        model = f"{OUT}/round{i}.model"
        save(m, model)
        print(f"round {i}\n" + subprocess.run([f"{OUT}/mix", "compare", "5", "300", model], capture_output=True, text=True).stdout, flush=True)


if __name__ == "__main__":
    main()
