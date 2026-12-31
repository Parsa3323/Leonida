"""Writes a trained model as the file Leonida reads, with all that Leo-v1.5 does
in it, its hash in models.json, and cases to check Leonida against.
python export.py <name> <as>, like pro-less leo-v1.5"""
import hashlib, json, os, struct, sys
import torch
from shrink import build
from simulate import world
from train import OUT

HERE = os.path.dirname(os.path.abspath(__file__))


def main():
    name, to = sys.argv[1], sys.argv[2]
    file = f"{to}.model"
    kept = list(torch.load(f"{OUT}/{name}.pt", weights_only=True, map_location="cpu").values())
    out, layers = b"LEOR2" + struct.pack("<I", len(kept) // 2), []
    for w, b in zip(kept[::2], kept[1::2]):
        # A byte for each weight, and how much each output is scaled.
        scale = w.abs().amax(1).clamp_min(1e-9) / 127
        small = (w / scale[:, None]).round().clamp(-127, 127)
        layers.append((small * scale[:, None], b))
        out += struct.pack("<II", w.shape[1], w.shape[0]) + scale.numpy().astype("<f4").tobytes() + b.numpy().astype("<f4").tobytes()
        out += small.T.contiguous().numpy().astype("i1").tobytes()
    m = build(layers)
    # What mixes networks goes first, as it's read alone when connecting.
    mixing = open(f"{HERE}/mix/mixing.part", "rb").read()
    noticing = open(f"{HERE}/change/change.part", "rb").read()
    out = b"LEO-1" + struct.pack("<I", len(mixing)) + mixing + struct.pack("<I", len(noticing)) + noticing + out
    # Small enough to keep here, for the tests.
    for place in [OUT] + [HERE]:
        open(f"{place}/{file}", "wb").write(out)
    path = f"{HERE}/models.json"
    all_ = json.load(open(path)) if os.path.exists(path) else {}
    all_[to] = hashlib.sha256(out).hexdigest()
    json.dump(all_, open(path, "w", newline="\n"), indent=2)
    # As it's named online, next to the ones older versions of Leonida use.
    os.makedirs(f"{OUT}/upload", exist_ok=True)
    open(f"{OUT}/upload/{to}-{all_[to][:8]}.model", "wb").write(out)
    print(len(out) / 1e6, "MB")

    e, now, cases = {}, 2_000_000_000, []
    x, _, _ = world(20, 12, torch.Generator().manual_seed(5), e)
    with torch.no_grad():
        scores = m(x).squeeze(2)
    for w in range(20):
        servers = []
        for s in range(12):
            newest = sorted(((t, k, v) for t, k, v, ok in zip(
                e["time"][w, s].tolist(), e["kind"][w, s].tolist(), e["value"][w, s].tolist(), e["valid"][w, s].tolist()) if ok), key=lambda q: q[0])
            servers.append([int(e["proto"][w, s]), [(now - round(t * 3600), k, v) for t, k, v in reversed(newest)]])
        cases.append(dict(now=now, hour=e["hour"][w].item(), weekend=e["day"][w].item() >= 5, servers=servers, scores=scores[w].tolist(), x=x[w].flatten().tolist()))
    json.dump(cases, open(f"{OUT}/{file}.json", "w"))


if __name__ == "__main__":
    main()
