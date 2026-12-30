"""Shows how far a training is, live. python watch.py large 5000"""
import os, sys, time
from datetime import datetime, timedelta

name, steps = sys.argv[1], int(sys.argv[2])
path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "out", name + ".txt")
os.system("")  # colors in older consoles
print(f"\n  Training {name}\n")
shown = 0
while True:
    lines = open(path).read().splitlines()
    marks = [l.split() for l in lines if " loss " in l]
    for l in lines[shown:]:
        print("\r\033[K  " + l)
    shown = len(lines)
    if any(l.startswith("megabytes") for l in lines):
        print("\n  Done\n")
        break
    if marks:
        at, loss, secs = int(marks[-1][0]), marks[-1][2], float(marks[-1][3][:-1])
        # As fast as lately, and never past the next line, which may be late
        # when something else, like a game, uses the graphics card.
        before = marks[-2] if len(marks) > 1 else ["0", "", "", "0s"]
        gap = max(at - int(before[0]), 1)
        each = (secs - float(before[3][:-1])) / gap if at else 0
        since = time.time() - os.path.getmtime(path)
        now = min(at + min(since / max(each, 1e-6), gap), steps - 1) if at else 0
        part = now / steps
        left = timedelta(seconds=int((steps - now) * each))
        end = (datetime.now() + left).strftime("%H:%M")
        bar = "#" * int(part * 40) + "." * (40 - int(part * 40))
        print(f"\r\033[K  [{bar}] {part:4.0%}  step {int(now)}/{steps}  error {loss}  about {left} left, {end}, last news {int(since)}s ago", end="", flush=True)
    time.sleep(1)
