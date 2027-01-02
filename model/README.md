# Leo-v1.5, Leonida's model

One file works for three options in Settings. It comes in three sizes: Leo-v1.5-flash (0.2 MB), Leo-v1.5-lite (0.4 MB) and Leo-v1.5 (1 MB). It has a neural network for each thing it does, as they look at different things:

- **Smart network mixing** decides between Wi-Fi and mobile data. It's the same in every size, and [`mix/`](mix/README.md) has how it's trained.
- **Advanced security** uses it for one thing: noticing when a server starts acting differently than it used to. Everything else there is fixed rules. It's the same in every size, and [`change/`](change/README.md) has how it's trained.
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
python export.py small-less leo-v1.5-flash    # the file, its hash in models.json, and cases to check
python export.py medium-less leo-v1.5-lite
python export.py pro-less leo-v1.5
cd ../src-tauri && cargo test --lib rank -- --include-ignored
```

None of them come with the app. It downloads the one that suits the device when it opens: Leo-v1.5, or Leo-v1.5-flash with little memory or few cores. Not over mobile data or a VPN. Until it's here, both options work without it, and once it is, both go on by themselves, one time. Leo-v1.5-lite is only for tests.

**A new model** goes out with a new version of Leonida, which has its hash from `models.json`. Copy it over the one here, and `.github/workflows/model.yml` checks it and puts it in the next release of Leonida, next to the installers. Each version downloads its models from its own release, so older versions keep theirs. After an update, Leonida downloads the new one in the background. The old one is used until the new one has the right hash and can be read, and stays if anything fails.

Leonida runs it with a few lines of Rust in `src-tauri/src/rank.rs`, without another library. What the model is given there has to match `simulate.py`.

## Data from people who help

With Advanced server sorting on, Leonida sends what sorting went by and which servers were used, as [the privacy policy](../PRIVACY.md) lists. `src-tauri/src/lesson.rs` puts it together, and [collector/](../collector) keeps it for 90 days. So far the model is trained on simulated networks alone.

## What it takes

Most of a trained model hardly does anything, so `shrink.py` takes that out: Leo-v1.5 goes from 12.9 to 1 million numbers and sorts as well. Each is then kept as one byte instead of four, and Leonida skips what's zero for a server. Sorting 500 servers with Leo-v1.5 takes about 0.05 seconds of one core on a Galaxy S23 Ultra and 5 MB of memory, which was 0.8 seconds and 100 MB before.

## Results

The quality, from 0 to 1, of the server each one puts first, over 20,000 simulated networks of 12 servers. About a quarter of them answer a ping and let nothing through, like a server with an old config or an account that ran out. Leonida finds those by loading a page through each server after the pings, and whatever failed that last goes below the rest:

| Sorted by | Quality | First one doesn't work |
|---|---|---|
| Nothing | 0.373 | 29.1% |
| Ping | 0.424 | 25.8% |
| Leo-v1.5-flash | 0.622 | 3.1% |
| Leo-v1.5-lite | 0.624 | 3.2% |
| Leo-v1.5 | 0.626 | 3.2% |
| Knowing everything | 0.730 | 0.1% |
