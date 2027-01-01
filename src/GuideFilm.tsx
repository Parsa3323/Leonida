import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";

/* The devices guide's scene for phones, filmed beforehand by
   scripts/film-guide.mjs. Drawn live it's dozens of layers in 3D, which
   phones can't show without flickers and rough edges. */

/** How long each step is, in seconds. After the last one the first is filmed again, as the camera comes back to it. */
export const LONG = [6, 8.4, 10.4];
const PARTS = [...LONG, LONG[0]];
const FROM = PARTS.map((_, i) => PARTS.slice(0, i).reduce((a, b) => a + b, 0));
const SRC = new URL("./guide.mp4", import.meta.url).href;
const FADE = 260;

export interface Film {
  /** Goes on to a step: by itself from the one before, or cut to with a fade. */
  go: (step: number, flows: boolean) => void;
  /** Milliseconds until the step is over. */
  left: () => number;
  hold: () => void;
  play: () => void;
  /** Back to its first picture. */
  rest: () => void;
}

/** `onReady`: its first picture is there. `onFail`: this phone can't play it. */
const GuideFilm = forwardRef<Film, { still: boolean; onReady: () => void; onFail: () => void }>(function GuideFilm({ still, onReady, onFail }, ref) {
  const a = useRef<HTMLVideoElement>(null);
  const b = useRef<HTMLVideoElement>(null);
  const told = useRef({ onReady, onFail });
  told.current = { onReady, onFail };
  /** Which of the two is on top, the part it's in, and what comes after the fade that's going on. */
  const now = useRef({ top: 0, part: 0, busy: false, next: null as number | null, turn: 0 });
  const pair = () => [a.current!, b.current!];
  const play = (v: HTMLVideoElement) => {
    if (!still) v.play().catch((e: Error) => e.name === "NotAllowedError" && told.current.onFail());
  };

  // Loaded whole, as parts of it can't be asked for from inside an app.
  useEffect(() => {
    let url = "";
    let gone = false;
    fetch(SRC)
      .then((r) => r.blob())
      .then((film) => {
        if (gone) return;
        url = URL.createObjectURL(new Blob([film], { type: "video/mp4" }));
        for (const v of pair()) v.src = url;
      })
      .catch(() => told.current.onFail());
    return () => {
      gone = true;
      URL.revokeObjectURL(url);
    };
  }, []);

  const cut = (part: number) => {
    const n = now.current;
    // The one below is still seen through a fade, so that ends first.
    if (n.busy) return void (n.next = part);
    n.busy = true;
    const mine = n.turn;
    const under = pair()[n.top];
    const over = pair()[1 - n.top];
    over.style.transition = "none";
    over.style.opacity = "0";
    over.style.zIndex = "1";
    under.style.zIndex = "0";
    const shown = () => {
      if (mine !== n.turn) return;
      play(over);
      over.style.transition = `opacity ${FADE}ms linear`;
      over.style.opacity = "1";
      window.setTimeout(() => {
        if (mine !== n.turn) return;
        under.pause();
        n.busy = false;
        const next = n.next;
        n.next = null;
        if (next !== null) cut(next);
      }, FADE + 60);
    };
    over.addEventListener("seeked", () => requestAnimationFrame(() => requestAnimationFrame(shown)), { once: true });
    over.currentTime = still ? FROM[part] + PARTS[part] - 0.5 : FROM[part] + 0.001;
    n.top = 1 - n.top;
    n.part = part;
  };

  useImperativeHandle(ref, () => ({
    go(step, flows) {
      const n = now.current;
      const after = n.part + 1;
      if (flows && !n.busy && !still && after < PARTS.length && after % LONG.length === step) {
        n.part = after;
        return play(pair()[n.top]);
      }
      cut(step);
    },
    left() {
      const { top, part } = now.current;
      return (FROM[part] + PARTS[part] - pair()[top].currentTime) * 1000;
    },
    hold: () => pair()[now.current.top]?.pause(),
    play: () => play(pair()[now.current.top]),
    rest() {
      const n = now.current;
      if (!pair()[0]) return;
      Object.assign(n, { top: 0, part: 0, busy: false, next: null, turn: n.turn + 1 });
      const [first, second] = pair();
      first.pause();
      second.pause();
      first.style.cssText = "z-index: 1";
      second.style.cssText = "z-index: 0";
      first.currentTime = still ? LONG[0] - 0.5 : 0;
    },
  }));

  return (
    <div className="g-film">
      <video ref={a} muted playsInline disablePictureInPicture preload="auto" style={{ zIndex: 1 }} onLoadedData={() => told.current.onReady()} onError={() => told.current.onFail()} />
      <video ref={b} muted playsInline disablePictureInPicture preload="auto" style={{ zIndex: 0 }} />
    </div>
  );
});
export default GuideFilm;
