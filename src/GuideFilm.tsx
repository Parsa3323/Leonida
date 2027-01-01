import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";

/* The devices guide's scene for phones, filmed beforehand by
   scripts/film-guide.mjs. Drawn live it's dozens of layers in 3D, which
   phones can't show without flickers and rough edges. */

/** How long each step is, in seconds. After the last one the first is filmed again, as the camera comes back to it. */
export const LONG = [6, 8.4, 10.4];
const PARTS = [...LONG, LONG[0]];
const FROM = PARTS.map((_, i) => PARTS.slice(0, i).reduce((a, b) => a + b, 0));
const SRC = new URL("./guide.mp4", import.meta.url).href;
/** Its first picture, which is there at once. */
const FIRST = new URL("./guide.webp", import.meta.url).href;
const FADE = 260;
/** The guide fades in first. Starting a film meanwhile makes that stutter. */
const SETTLE = 180;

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

/** `onFail`: this phone can't play it. */
const GuideFilm = forwardRef<Film, { still: boolean; onFail: () => void }>(function GuideFilm({ still, onFail }, ref) {
  const a = useRef<HTMLVideoElement>(null);
  const b = useRef<HTMLVideoElement>(null);
  const told = useRef({ onFail });
  told.current = { onFail };
  /** The film, once it's loaded, and whether it's being shown. */
  const film = useRef("");
  const on = useRef({ started: false, held: false, timers: [] as number[] });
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
      .then((blob) => {
        if (gone) return;
        url = URL.createObjectURL(new Blob([blob], { type: "video/mp4" }));
        film.current = url;
        if (on.current.started) begin();
      })
      .catch(() => told.current.onFail());
    return () => {
      gone = true;
      URL.revokeObjectURL(url);
    };
  }, []);

  /** Gives the first its film, and shows it in place of the picture once it runs. */
  const begin = () => {
    const [first, second] = pair();
    if (!film.current || first.src) return;
    first.src = film.current;
    if (still) first.currentTime = LONG[0] - 0.5;
    const shown = () => {
      if (!on.current.started) return;
      first.style.opacity = "1";
      on.current.timers.forEach(clearTimeout);
      // Ready for a swipe, without both starting at once.
      on.current.timers = [window.setTimeout(() => (second.src = film.current), 400)];
      const next = now.current.next;
      now.current.next = null;
      if (next !== null) cut(next);
    };
    if (still) first.addEventListener("seeked", shown, { once: true });
    else if ("requestVideoFrameCallback" in first) first.requestVideoFrameCallback(shown);
    else (first as HTMLVideoElement).addEventListener("playing", shown, { once: true });
    if (!on.current.held) play(first);
  };

  const cut = (part: number) => {
    const n = now.current;
    // Before it runs there's nothing to cut from.
    if (pair()[0].style.opacity !== "1" && !pair()[1].src) return void (n.next = part);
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
    const seek = () => mine === n.turn && (over.currentTime = still ? FROM[part] + PARTS[part] - 0.5 : FROM[part] + 0.001);
    if (!over.src) over.src = film.current;
    if (over.readyState) seek();
    else over.addEventListener("loadedmetadata", seek, { once: true });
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
    hold() {
      on.current.held = true;
      pair()[now.current.top]?.pause();
    },
    play() {
      const o = on.current;
      o.held = false;
      if (o.started) return play(pair()[now.current.top]);
      o.started = true;
      o.timers = [
        window.setTimeout(begin, SETTLE),
        // Too long means it never comes, and then it's drawn live.
        window.setTimeout(() => told.current.onFail(), 3000),
      ];
    },
    rest() {
      const n = now.current;
      if (!pair()[0]) return;
      Object.assign(n, { top: 0, part: 0, busy: false, next: null, turn: n.turn + 1 });
      on.current.timers.forEach(clearTimeout);
      on.current = { started: false, held: false, timers: [] };
      // Without its film a player holds nothing of the phone's. The picture is there again.
      pair().forEach((v, i) => {
        v.style.cssText = `z-index: ${1 - i}; opacity: 0`;
        if (!v.src) return;
        v.pause();
        v.removeAttribute("src");
        v.load();
      });
    },
  }));

  return (
    <div className="g-film">
      <img src={FIRST} alt="" decoding="sync" />
      <video ref={a} muted playsInline disablePictureInPicture preload="auto" style={{ zIndex: 1, opacity: 0 }} onError={(e) => e.currentTarget.src && told.current.onFail()} />
      <video ref={b} muted playsInline disablePictureInPicture preload="auto" style={{ zIndex: 0, opacity: 0 }} />
    </div>
  );
});
export default GuideFilm;
