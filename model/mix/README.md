# How Leo-v1.5 mixes networks

What **Smart network mixing** in Settings, Tunnel uses. A phone can have Wi-Fi and mobile data at once, and this decides which of the two each new connection takes. It sees how fast each network has been, how long connecting takes, what's open on it, what failed, and what's still waiting. It's a part of every size of Leo-v1.5, and works on the device alone.

It's trained on simulated days, as nobody's connections are collected: pages and downloads over two networks that are alike, slow, changing or stopping. So the results say how it does there, and not on real networks. At some moments both networks are tried, and the model learns which one turned out better.

The picker in `src-tauri/src/ways/pick.rs` is the one the app runs. What the model sees is worked out there, so after a change to it the model has to be trained again.

```sh
rustc -O --edition 2024 main.rs -o out/mix.exe    # out/mix elsewhere
python train.py 9 40 160                          # needs PyTorch, and uses the graphics card if that can
out/mix compare 77 1000 out/round8.model          # on days it hasn't seen
cp out/round8.model mixing.part                   # then ../export.py, which puts it into each Leo-v1.5
```

The rule the app had before still decides when it finds one network much better, as the model puts too many on one when a lot starts at once.

## Results

Seconds a page takes, on 1,000 simulated days of each kind it wasn't trained on, on networks it meets for the first time:

| Networks | Wi-Fi only | Taking turns | The rule | Leo-v1.5 |
|---|---|---|---|---|
| Alike | 1.28 | 1.02 | 1.01 | 0.98 |
| Slow Wi-Fi | 77.58 | 24.66 | 1.58 | 1.51 |
| Slow mobile data | 1.31 | 22.44 | 1.62 | 1.55 |
| One stops for a while | 1.87 | 2.35 | 1.22 | 1.19 |
| Changing speeds | 3.23 | 2.08 | 1.85 | 1.81 |

With slow mobile data, Wi-Fi alone is still faster until it knows the networks.
