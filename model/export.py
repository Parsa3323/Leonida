"""Writes a trained model as the file Leonida reads, with all that Leo-1 does
in it, its hash in models.json, and cases to check Leonida against.
python export.py <name> <width> <layers> <as>, like large 2048 4 leo-1-pro"""
import hashlib, json, os, struct, sys
import torch
from simulate import world
from train import OUT, net

HERE = os.path.dirname(os.path.abspath(__file__))


def main():
    name, width, layers = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
    file = f"{sys.argv[4]}.model"
    m = net(width, layers)
    m.load_state_dict(torch.load(f"{OUT}/{name}.pt", weights_only=True, map_location="cpu"))
    linear = [x for x in m if isinstance(x, torch.nn.Linear)]
    out = b"LEOR1" + struct.pack("<I", len(linear))
    for l in linear:
        out += struct.pack("<II", l.in_features, l.out_features)
        out += l.weight.detach().numpy().astype("<f4").tobytes() + l.bias.detach().numpy().astype("<f4").tobytes()
    # What mixes networks goes first, as it's read alone when connecting.
    mixing = open(f"{HERE}/mix/mixing.part", "rb").read()
    out = b"LEO-1" + struct.pack("<I", len(mixing)) + mixing + out
    # The app has these two in it.
    for place in [OUT] + ([] if sys.argv[4].endswith("pro") else [HERE]):
        open(f"{place}/{file}", "wb").write(out)
    path = f"{HERE}/models.json"
    all_ = json.load(open(path)) if os.path.exists(path) else {}
    all_[sys.argv[4]] = hashlib.sha256(out).hexdigest()
    json.dump(all_, open(path, "w", newline="\n"), indent=2)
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
