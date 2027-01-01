import { useEffect, useRef, useState } from "react";
import { Check, Link2 } from "lucide-react";
import { api } from "./api";
import { brief } from "./brief";
import Flag from "./Flag";
import { feel } from "./haptics";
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

/** Listens to the phone's NFC. Nothing else calls this. */
export function onLeoShare(hear: (n: LeoNews) => void) {
  const w = window as unknown as { leoShare?: (n: LeoNews) => void };
  w.leoShare = hear;
  return () => {
    if (w.leoShare === hear) delete w.leoShare;
  };
}

const kindOf = (text: string) => (/^(https?:|leonida:\/\/login)/i.test(text.trim()) ? "Subscription" : "Server");

function Card({ name, text }: { name: string; text: string }) {
  const { country, text: clean } = cleanName(name);
  const kind = kindOf(text);
  return (
    <div className="leo-card">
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

/**
 * LeoShare's panel: to share something, or for what comes in. The phones
 * meet, light gathers at the top edge, the card goes out or comes in through
 * it, and a wave runs down the screen. The haptic has the same times.
 */
export default function LeoShare({ give, news, onAdd, onClose }: {
  give: Shared | null;
  news: LeoNews | null;
  onAdd: (text: string) => void;
  onClose: () => void;
}) {
  const [nfc, setNfc] = useState<"none" | "off" | "on" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const done = news?.what === "sent" || news?.what === "got";
  const near = news?.what === "near" || news?.what === "part";
  const phase = done ? "go" : near ? "near" : "wait";
  const shown = give ?? (news?.what === "got" ? { name: news.name ?? "", text: news.text ?? "" } : null);

  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onClose]);

  // Shared only while this is open.
  useEffect(() => {
    if (!give) return;
    api.leoShare("offer", give.name, give.text).then(setNfc, (e) => setError(brief(e)));
    return () => void api.leoShare("stop").catch(() => {});
  }, [give?.text]);
  // It may be turned on meanwhile, in the phone's settings or its quick panel.
  useEffect(() => {
    const look = () => void api.leoShare("state").then(setNfc, () => {});
    look();
    const t = window.setInterval(look, 1500);
    return () => clearInterval(t);
  }, []);

  const felt = useRef("");
  useEffect(() => {
    if (felt.current === phase) return;
    felt.current = phase;
    if (phase === "near") feel("leo-near");
    if (phase === "go") feel("leo");
  }, [phase]);

  const off = nfc === "off" && phase === "wait";
  const title = error ? "Can't share this" : done ? (give ? "Shared" : "Add this?") : near ? "Keep them together" : off ? "NFC is off" : "LeoShare";
  const about = error
    ? error
    : done
      ? give
        ? "It's on the other phone now"
        : "From the phone you just held against this one"
      : near
        ? " "
        : off
          ? "The two phones find each other with it"
          : news?.what === "lost"
            ? "They came apart too soon. Hold them together again"
            : give
              ? "Open Leonida on the other phone, then hold the backs of both together"
              : "On the other phone, hold a server, tap Share, then LeoShare. Then hold the backs of both together";

  return (
    <div className={`backdrop leo ${phase} ${give ? "gives" : "takes"}`} role="dialog" aria-modal="true" aria-labelledby="leo-title">
      <div className="leo-light" style={{ "--at": news?.at ?? 0 } as React.CSSProperties} aria-hidden="true" />
      {done && (
        <div className="leo-waves" aria-hidden="true">
          <i className="leo-burst" />
          <i className="leo-wave" />
          <i className="leo-wave two" />
        </div>
      )}
      <div className="leo-body">
        <div className="leo-stage">
          {!done && <Scene />}
          {done && shown && (
            <div className="leo-flight">
              <Card {...shown} />
            </div>
          )}
          {done && give && (
            <span className="leo-done" aria-hidden="true">
              <Check size={34} strokeWidth={1.75} />
            </span>
          )}
        </div>
        <div className="leo-words" key={`${title}${phase}`}>
          <h2 id="leo-title" aria-live="polite">{title}</h2>
          <p>{about}</p>
        </div>
        {give && !done && <Card {...give} />}
        {give?.note && !done && <p className="leo-note">{give.note}</p>}
      </div>
      <div className="leo-actions">
        {done && !give ? (
          <>
            <button className="ghost" onClick={onClose}>Not now</button>
            <button className="primary" onClick={() => shown && onAdd(shown.text)}>Add</button>
          </>
        ) : done ? (
          <button className="primary" onClick={onClose}>Done</button>
        ) : (
          <>
            <button className="ghost" onClick={onClose}>{give ? "Cancel" : "Close"}</button>
            {off && <button className="primary" onClick={() => void api.leoShare("settings").catch(() => {})}>Turn on NFC</button>}
          </>
        )}
      </div>
    </div>
  );
}
