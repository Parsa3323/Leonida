# Leo-1, Leonida's model

One file does all that Settings, Autopilot has. It comes in three sizes: Leo-1-flash (0.2 MB), Leo-1 (0.3 MB) and Leo-1-pro (1 MB). It has a neural network for each thing it does, as they look at different things:

- **Smart network mixing** decides between Wi-Fi and mobile data. It's the same in every size, and [`mix/`](mix/README.md) has how it's trained.
- **Advanced server sorting** is what the rest of this page is about, and what the size changes.

For sorting, a neural network looks at the last 16 things that happened with each server on this device (tests, connections that worked, failed or dropped, speeds), its protocol, the time, and how the other servers did, and says how good the server is likely to be now, from 0 to 100.

It's trained on simulated networks, as nobody's connections are collected. `simulate.py` says what they have in them. So the results below say how it does there, and not on real networks.

```sh
python train.py small 128 2 8000     # needs PyTorch, and uses the graphics card if that can
python train.py medium 512 3 6000
python train.py pro 2048 4 16000
python watch.py pro 16000           # how far it is, in another terminal
python shrink.py small 128 2 0.004 5000 small-less    # takes out what it hardly uses, and trains the rest a little more
python shrink.py medium 512 3 0.002 5000 medium-less
python shrink.py pro 2048 4 0.005 5000 pro-less
python export.py small-less leo-1-flash    # the file, its hash in models.json, and cases to check
python export.py medium-less leo-1
python export.py pro-less leo-1-pro
cd ../src-tauri && cargo test --lib rank -- --include-ignored
```

None of them come with the app. Autopilot has a button that asks first, and then downloads the one that suits the device: Leo-1, or Leo-1-flash with little memory or few cores. The others are downloaded when they're picked, and the one that's there does the work until then.

Leonida runs it with a few lines of Rust in `src-tauri/src/rank.rs`, without another library. What the model is given there has to match `simulate.py`. A model that takes something else needs a new file name, in both places.

## What it takes

Most of a trained model hardly does anything, so `shrink.py` takes that out: Leo-1-pro goes from 12.9 to 0.8 million numbers and sorts as well. Each is then kept as one byte instead of four, and Leonida skips what's zero for a server. Sorting 500 servers with Leo-1-pro takes about 0.05 seconds of one core on a Galaxy S23 Ultra and 5 MB of memory, which was 0.8 seconds and 100 MB before.

## Results

The quality, from 0 to 1, of the server each one puts first, over 20,000 simulated networks of 12 servers:

| Sorted by | Quality | First one doesn't work |
|---|---|---|
| Nothing | 0.497 | 6.7% |
| Ping | 0.561 | 2.0% |
| Leo-1-flash | 0.628 | 1.0% |
| Leo-1 | 0.630 | 0.9% |
| Leo-1-pro | 0.631 | 1.0% |
| Knowing everything | 0.753 | 0% |
