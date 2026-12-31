# How Leo-v1.5 notices that a server changed

The one part of **Advanced security** in Settings, General that a model does. It looks at the last 32 things that happened with a server on this device (tests, connections that worked, failed or dropped, speeds) and how it did in each test next to the other servers, and says whether it acts differently than it used to. It's a part of every size of Leo-v1.5, and works on the device alone.

It's trained on simulated servers, as nobody's connections are collected. Half of them change at some moment: slower or quicker to answer, failing or dropping more, or carrying less. What happens to every server at once, like going from Wi-Fi to mobile data, isn't a change. So the results say how it does there, and not on real servers.

```sh
python train.py 30000       # needs PyTorch, and uses the graphics card if that can
cd ..                       # then export.py for each size, which puts change.part into it
```

What the model is given is worked out in `noticing` in `src-tauri/src/rank.rs`, and has to match `train.py`.

## Results

On 400,000 simulated servers it wasn't trained on:

| Wrong about servers that stayed the same | Changes a simple rule finds | Changes Leo-v1.5 finds |
|---|---|---|
| 1 in 100 | 11% | 52% |
| 1 in 500 | 2% | 42% |

Leonida uses the second line, as a false alarm is worse than a missed change. A change only counts once 3 things were seen after it and 5 before.
