import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Check, Link2 } from "lucide-react";
import { api } from "./api";
import { brief } from "./brief";
import Flag from "./Flag";
import { feel, felt, hapticLead } from "./haptics";
import { glass, GOES, prepare, type Glass } from "./leo-glass";
import { cleanName } from "./names";
import "./leo.css";

/** What the phone's NFC says, from LeoShare.kt. */
export interface LeoNews {
  /** The phones met, a part went over, everything is here, everything is there, or they came apart too soon. */
  what: "near" | "part" | "got" | "sent" | "lost";
  /** To this phone, not from it. */
  coming: boolean;
  at?: number;
  name?: string;
  text?: string;
}

/** What's being shared, or `null` while this phone waits for something. */
export interface Shared {
  name: string;
  text: string;
  /** What to know before passing it on. */
  note?: string;
}

/** A test version for one phone: another one is always there. Never in a release. */
export const TEST = import.meta.env.VITE_LEO_TEST === "1";

/** Listens to the phone's NFC. Nothing else calls this. */
export function onLeoShare(hear: (n: LeoNews) => void) {
  const w = window as unknown as { leoShare?: (n: LeoNews) => void };
  w.leoShare = hear;
  return () => {
    if (w.leoShare === hear) delete w.leoShare;
  };
}

const kindOf = (text: string) => (/^(https?:|leonida:\/\/login)/i.test(text.trim()) ? "Subscription" : "Server");

function Card({ name, text, ref }: { name: string; text: string; ref?: React.Ref<HTMLDivElement> }) {
  const { country, text: clean } = cleanName(name);
  const kind = kindOf(text);
  return (
    <div className="leo-card" ref={ref}>
      <i className="leo-face" aria-hidden="true" />
      {kind === "Server" ? <Flag country={country} /> : <span className="flag"><Link2 size={18} strokeWidth={1.5} aria-hidden /></span>}
      <span className="leo-card-text">
        <bdi>{clean}</bdi>
        <small>{kind}</small>
      </span>
    </div>
  );
}

/** One phone, made of thin slices so it has sides. */
function Phone({ which }: { which: "mine" | "theirs" }) {
  return (
    <div className={`leo-phone ${which}`}>
      {Array.from({ length: 7 }, (_, i) => (
        <i key={i} className="leo-slice" style={{ transform: `translateZ(${(i - 3) * 1.3}px)` }} />
      ))}
      <div className="leo-back"><i /><i /><i /></div>
      <div className="leo-front">
        <b className="leo-item" />
      </div>
    </div>
  );
}

/** Two phones that meet back to back, pass a server over, and turn around to show it. It starts over without a seam. */
function Scene() {
  return (
    <div className="leo-scene" aria-hidden="true">
      <div className="leo-world">
        <Phone which="mine" />
        <Phone which="theirs" />
        <span className="leo-pulse" />
        <span className="leo-pulse two" />
      </div>
    </div>
  );
}

/* How it moves on phones that can't draw leo-glass.ts, at the same times. In
   seconds from when it goes. */
const LEAVES = 0.68;
const COMES = 0.3;
const clamp = (x: number) => Math.min(1, Math.max(0, x));
const mix = (a: number, b: number, k: number) => a + (b - a) * k;
const soft = (x: number) => x * x * x * (x * (x * 6 - 15) + 10);
const eased = (x: number) => 1 - (1 - x) ** 3;
/** Where a spring let go at 0 is, on its way to 1. */
const spring = (t: number, hz: number, z: number) => {
  if (t <= 0) return 0;
  const w = hz * 2 * Math.PI;
  const d = w * Math.sqrt(1 - z * z);
  return 1 - Math.exp(-z * w * t) * (Math.cos(d * t) + ((z * w) / d) * Math.sin(d * t));
};
/** Plays `at(seconds)` as keyframes, which the phone moves on its own. */
const play = (el: Element, seconds: number, at: (t: number) => Keyframe) =>
  el.animate(
    Array.from({ length: Math.round(seconds * 60) + 1 }, (_, i) => at(i / 60)),
    { duration: seconds * 1000, fill: "both" },
  );

const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches || !Element.prototype.animate;

/**
 * LeoShare's panel: to share something, or for what comes in. The phones
 * meet, and light gathers at the top edge. The card that's shared lifts off,
 * leaves through the top, and a wave runs down that bends the screen and wipes
 * it. On the other phone the wave runs over what was open, and the card drops out of it.
 */
export default function LeoShare({ give, news: heard, onAdd, onClose }: {
  give: Shared | null;
  news: LeoNews | null;
  onAdd: (text: string) => void;
  onClose: () => void;
}) {
  const [nfc, setNfc] = useState<"none" | "off" | "on" | null>(TEST ? "on" : null);
  const [error, setError] = useState<string | null>(null);
  const [made, setMade] = useState<LeoNews | null>(null);
  const news = made ?? heard;
  const done = news?.what === "sent" || news?.what === "got";
  const near = news?.what === "near" || news?.what === "part";
  // What comes in by itself does so over what was open, not over this panel's words.
  const [over] = useState(!give && (TEST || !!heard));
  /** "near" shows for a moment even when it's all there at once. */
  const [phase, setPhase] = useState<"wait" | "near" | "go">("wait");
  /** Settles once the glass is there, or can't be. */
  const ready = useRef<Promise<void>>(Promise.resolve());
  useEffect(() => {
    if (!near && !done) return setPhase("wait");
    if (phase === "wait") {
      return setPhase("near");
    }
    if (!done || phase === "go") return;
    let gone = false;
    void ready.current.then(async () => {
      await inked.current;
      if (gone) return;
      // The glass asks for each vibration as it gets there. Without it they're all sent at once.
      if (!bent.current) await felt(still() ? "success" : give ? "leo-out" : "leo-in");
      if (!gone) setPhase("go");
    });
    return () => void (gone = true);
  }, [near, done, phase]);
  const shown = give ?? (news?.what === "got" ? { name: news.name ?? "", text: news.text ?? "" } : null);

  useEffect(() => {
    if (!TEST) return;
    const coming = !give;
    const timers: number[] = [];
    const later = (ms: number, n: LeoNews | null) => timers.push(window.setTimeout(() => setMade(n), ms));
    const again = (ms: number) => {
      later(ms, { what: "near", coming });
      later(ms + 300, coming ? { what: "got", coming, name: "🇩🇪 Frankfurt", text: "vless://test" } : { what: "sent", coming });
    };
    again(coming ? 500 : 1800);
    return () => timers.forEach(clearTimeout);
  }, []);

  /** Fades out first, and only then goes. */
  const [leaving, setLeaving] = useState(false);
  const left = useRef(false);
  const leave = (then: () => void) => {
    if (left.current) return;
    left.current = true;
    setLeaving(true);
    feel("leo-stop");
    window.setTimeout(then, 190);
  };
  const close = () => leave(onClose);
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && close();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onClose]);

  // As many pictures a second as the screen can show, while this is open.
  useEffect(() => {
    void api.leoShare("fast").catch(() => {});
    return () => void api.leoShare("calm").catch(() => {});
  }, []);

  // Shared only while this is open.
  useEffect(() => {
    if (!give || TEST) return;
    api.leoShare("offer", give.name, give.text).then(setNfc, (e) => setError(brief(e)));
    return () => void api.leoShare("stop").catch(() => {});
  }, [give?.text]);
  // It may be turned on meanwhile, in the phone's settings or its quick panel.
  useEffect(() => {
    if (TEST) return;
    const look = () => void api.leoShare("state").then(setNfc, () => {});
    look();
    const t = window.setInterval(look, 1500);
    return () => clearInterval(t);
  }, []);

  /** "plain": older phones can't bend the page. They get the light and a simple wave. */
  const [way, setWay] = useState<"" | "glass" | "plain">("");
  const plain = way === "plain";
  const pane = useRef<HTMLCanvasElement>(null);
  /** A canvas that was let go can't be drawn on again. */
  const [round, setRound] = useState(0);
  const bent = useRef<Glass | null>(null);
  const lead = useRef(0.04);
  useEffect(() => void hapticLead().then((s) => (lead.current = s)), []);
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
      // Later: freed while it's still on screen, it flashes black or white.
      const was = bent.current;
      if (was) window.setTimeout(was.stop, 800);
    };
  }, []);
  const lift = (k: number) => `translateY(${-10 * k}px) scale(${1 + 0.07 * k})`;
  const bend = async () => {
    try {
      const began = performance.now();
      // What moved has stopped now, and the picture must show it that way.
      if (give) await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
      const data = Uint8Array.from(atob(await api.leoShot()), (c) => c.charCodeAt(0));
      // Unpacked away from the page, so nothing waits for it.
      const picture = await createImageBitmap(new Blob([data], { type: "image/jpeg" }));
      if (!open.current || !pane.current) return;
      bent.current = await glass(pane.current, picture, mine.current, over, feel, () => lead.current);
      if (!open.current) bent.current.stop();
      else setWay("glass");
      if (TEST) feel(`leo-note-light after ${Math.round(performance.now() - began)} ms`);
      await bent.current.shines;
      return true;
    } catch {
      feel("leo-near");
      setWay("plain");
      if (mine.current) lifted.current = play(mine.current, 0.4, (t) => ({ transform: lift(soft(t / 0.4)) }));
    }
  };
  useEffect(() => {
    if (still()) return;
    // Once the panel stands still.
    const t = window.setTimeout(() => {
      try {
        if (pane.current) prepare(pane.current);
      } catch {
        // bend() finds out again, and takes the plain way.
      }
    }, 340);
    return () => clearTimeout(t);
  }, [round]);
  const mine = useRef<HTMLDivElement>(null);
  const theirs = useRef<HTMLDivElement>(null);
  const veil = useRef<HTMLElement>(null);
  const lifted = useRef<Animation | null>(null);
  // Its words are drawn as soon as they're here, and not when it's needed.
  const inked = useRef<Promise<void>>(Promise.resolve());
  useEffect(() => {
    if (give || !shown || way !== "glass" || !bent.current || !theirs.current) return;
    inked.current = bent.current.card(theirs.current).catch(() => {});
  }, [shown?.text, way]);
  useLayoutEffect(() => {
    if (phase === "wait") {
      lifted.current?.cancel();
      lifted.current = null;
      const was = bent.current;
      bent.current = null;
      if (was) was.off(() => (setWay(""), setRound((n) => n + 1), setTimeout(was.stop, 800)));
      else setWay("");
      return;
    }
    if (still()) {
      if (phase === "near") ready.current = new Promise((r) => setTimeout(r, 480));
      return;
    }
    // A little early: the glass has the exact time.
    if (phase === "near") ready.current = bend().then((bends) => new Promise((r) => setTimeout(r, bends ? GOES[give ? "out" : "in"] * 1000 - 24 : 320)));
    else if (bent.current) return bent.current.go();
    const card = mine.current;
    if (phase === "near") return;
    const high = window.innerHeight;
    const last = give ? 1.35 : 1.4;
    const from = give ? LEAVES : COMES;
    if (veil.current)
      play(veil.current, from + last, (t) => {
        const w = clamp((t - from) / last);
        const r = -60 + (high + 330) * (1 - (1 - w) ** 1.35);
        return { transform: `scale(${Math.max(0, r / 200) * mix(1, 1.18, w)})` };
      });
    if (card) {
      const { top, height } = card.getBoundingClientRect();
      const y0 = top + height / 2;
      play(card, 0.76, (t) => {
        const go = clamp(t / 0.76);
        const path = go ** 2 * (go * 0.55 + 0.45);
        const y = mix(y0, -70, path);
        // Drawn thin by the edge it leaves through.
        const close = clamp(1 - (y + 30) / 230);
        const thin = close ** 2.4;
        return {
          transform: `translateY(${y - y0 - 10}px) scale(${mix(1.07, 0.5, thin)}, ${1.07 * (1 + 0.28 * go * go * (0.4 + close))})`,
          opacity: go === 1 ? 0 : 1,
        };
      });
    }
    const drop = theirs.current;
    if (drop) {
      const { top, height, width } = drop.getBoundingClientRect();
      const y1 = top + height / 2;
      const begins = COMES + 0.16;
      const fall = (s: number) => spring(s, 0.98, 0.74);
      play(drop, 2, (t) => {
        const s = t - begins;
        const speed = (fall(s + 0.01) - fall(s - 0.01)) / 0.02;
        const sy = 1 + Math.min(0.2, Math.max(-0.05, speed * 0.055));
        const sx = 1 - Math.min(0.11, Math.max(-0.04, speed * 0.03));
        return { transform: `translateY(${mix(-50 - y1, 0, fall(s))}px) scale(${sx}, ${sy})`, opacity: s > 0 ? 1 : 0 };
      });
      // A drop at first, that opens on its way down.
      const face = drop.querySelector(".leo-face");
      if (face)
        play(face, 2, (t) => {
          const open = spring(t - begins - 0.2, 1.35, 0.66);
          const w = mix(92, width, open);
          const h = mix(60, height, open);
          return { inset: `${(height - h) / 2}px ${(width - w) / 2}px`, borderRadius: `${mix(30, 24, clamp(open))}px` };
        });
      drop.querySelectorAll(":scope > :not(.leo-face)").forEach((el) => play(el, 2, (t) => ({ opacity: eased(clamp((t - begins - 0.42) / 0.3)) })));
    }
  }, [phase]);

  const off = nfc === "off" && phase === "wait";
  const about = error
    ? error
    : off
      ? "The two phones find each other with it"
      : news?.what === "lost"
        ? "They came apart too soon. Hold them together again"
        : give
          ? "Open Leonida on the other phone, then hold the backs of both together"
          : "On the other phone, hold a server, tap Share, then LeoShare. Then hold the backs of both together";
  const gone = phase === "go";

  return (
    <div className={`backdrop leo ${phase} ${give ? "gives" : "takes"} ${over && (phase !== "wait" || TEST) ? "over" : ""} ${way || (still() ? "plain" : "")} ${leaving ? "leaving" : ""}`} role="dialog" aria-modal="true" aria-labelledby={gone ? "leo-done" : "leo-title"}>
      {over && gone && <div className="leo-dim" aria-hidden="true" />}
      <canvas className="leo-pane" key={round} ref={pane} aria-hidden="true" />
      <div className="leo-old" aria-hidden={gone}>
        <div className="leo-body">
          <div className="leo-stage">
            <Scene />
          </div>
          <div className="leo-words">
            <h2 id="leo-title">{error ? "Can't share this" : off ? "NFC is off" : "LeoShare"}</h2>
            <p aria-live="polite">{about}</p>
          </div>
          {give && <Card {...give} ref={mine} />}
          {give?.note && <p className="leo-note">{give.note}</p>}
        </div>
        <div className="leo-actions">
          <button className="ghost" disabled={gone} onClick={close}>{give ? "Cancel" : "Close"}</button>
          {off && <button className="primary" onClick={() => void api.leoShare("settings").catch(() => {})}>Turn on NFC</button>}
        </div>
      </div>
      {gone && <i className="leo-veil" ref={veil} aria-hidden="true" />}
      {plain && phase !== "wait" && (
        <div className="leo-plain" aria-hidden="true">
          <i className="leo-light" />
          {gone && <i className="leo-ring" />}
        </div>
      )}
      {phase !== "wait" && (give || shown) && (
        <div className="leo-new" aria-hidden={!gone}>
          <div className="leo-result">
            {give ? (
              <span className="leo-done" aria-hidden="true" onAnimationStart={(e) => way === "glass" && e.target !== e.currentTarget && feel("leo-sent")}>
                <Check size={36} strokeWidth={2} />
              </span>
            ) : (
              shown && <Card {...shown} ref={theirs} />
            )}
            <h2 id="leo-done" aria-live="polite">{give ? "Sent" : "Add this?"}</h2>
            <p>{give ? <><bdi>{cleanName(give.name).text}</bdi> is on the other phone</> : "From the phone you just held against this one"}</p>
          </div>
          <div className="leo-actions">
            {give ? (
              <button className="primary" onClick={close}>Done</button>
            ) : (
              <>
                <button className="ghost" onClick={close}>Not now</button>
                <button className="primary" onClick={() => (TEST ? close() : shown && leave(() => onAdd(shown.text)))}>Add</button>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
