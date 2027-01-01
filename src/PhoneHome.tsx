import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ArrowDown, ArrowUp, ChevronRight } from "lucide-react";
import { api } from "./api";
import Earth from "./Earth";
import Flag from "./Flag";

/** How far down a finger pulls the details to close them. */
const ENOUGH = 72;

type Row = [string, React.ReactNode];

/** The rest about the server, in a sheet that comes up from the bottom. */
function Details({ title, rows, onClose }: { title: string; rows: Row[]; onClose: () => void }) {
  const sheet = useRef<HTMLDivElement>(null);
  const from = useRef<number | null>(null);
  /** Where the finger was a moment ago, for a quick flick down. */
  const trail = useRef<{ y: number; t: number }[]>([]);
  const [closing, setClosing] = useState(false);
  const close = () => {
    sheet.current?.style.removeProperty("transition");
    sheet.current?.style.removeProperty("transform");
    setClosing(true);
  };
  useEffect(() => {
    if (!closing) return;
    const t = setTimeout(onClose, 300);
    return () => clearTimeout(t);
  }, [closing]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && close();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, []);
  const move = (e: React.TouchEvent) => {
    const el = sheet.current;
    if (!el) return;
    from.current ??= e.touches[0].clientY;
    trail.current = [...trail.current.slice(-4), { y: e.touches[0].clientY, t: e.timeStamp }];
    el.style.transition = "none";
    el.style.transform = `translateY(${Math.max(0, e.touches[0].clientY - from.current)}px)`;
  };
  const up = (e: React.TouchEvent) => {
    const gone = from.current === null ? 0 : e.changedTouches[0].clientY - from.current;
    from.current = null;
    const [first] = trail.current;
    const flicked = gone > 12 && first && e.timeStamp > first.t && (e.changedTouches[0].clientY - first.y) / (e.timeStamp - first.t) > 0.5;
    trail.current = [];
    if (e.type === "touchend" && (gone > ENOUGH || flicked)) return close();
    sheet.current?.style.removeProperty("transition");
    sheet.current?.style.removeProperty("transform");
  };
  return createPortal(
    <div className={`backdrop sheet-back ${closing ? "closing" : ""}`} onClick={(e) => e.target === e.currentTarget && close()}>
      <div className="sheet" ref={sheet} role="dialog" aria-modal="true" aria-label={title} onTouchMove={move} onTouchEnd={up} onTouchCancel={up}>
        <span className="sheet-grip" aria-hidden="true" />
        <h2>
          <bdi>{title}</bdi>
        </h2>
        <dl>
          {rows.map(([k, v]) => (
            <div className="row" key={k}>
              <dt>{k}</dt>
              <dd>{v}</dd>
            </div>
          ))}
        </dl>
      </div>
    </div>,
    document.querySelector(".app") ?? document.body,
  );
}

const speed = (perSec: number) =>
  perSec >= 1e6 ? `${(perSec / 1e6).toFixed(1)} MB/s` : perSec >= 1e3 ? `${Math.round(perSec / 1e3)} KB/s` : `${Math.round(perSec)} B/s`;

/** A bar for every reading, so the circle holds about a minute. */
const BARS = 60;
/** The least that makes the longest bar, so a trickle doesn't look like a flood. */
const FULL = 200_000;

/** The first line starts at the top, and a reading that came late leaves no hole. */
function whole(list: { n: number; v: number }[]) {
  const all: { n: number; v: number }[] = [];
  for (const b of list) {
    if (b.n < 0) continue;
    const next = all.length ? all[all.length - 1].n + 1 : 0;
    if (b.n - next <= 4) for (let n = next; n < b.n; n++) all.push({ n, v: b.v });
    all.push(b);
  }
  return all;
}

/**
 * How fast the connection is, read once a second (every other second while
 * saving battery), and only while Leonida is on screen.
 */
function useSpeed(connected: boolean, since: number, slower: boolean) {
  const [now, setNow] = useState<{ down: number; up: number } | null>(null);
  const [minute, setMinute] = useState<{ n: number; v: number }[]>([]);
  useEffect(() => {
    if (connected) return;
    setNow(null);
    setMinute([]);
  }, [connected]);
  const on = connected;
  useEffect(() => {
    if (!on) return;
    let last: { down: number; up: number; at: number } | null = null;
    let timer = 0;
    let over = false;
    const step = slower ? 2000 : 1000;
    /** Each reading's place goes by how long it's been connected: from the top, and the same when Leonida opens again. */
    const place = () => Math.max(0, Math.floor((Date.now() - since) / step) - 1);
    /** What the phone noted while the page was away. */
    const fill = async () => {
      const notes = await api.trail().catch(() => []);
      if (over || notes.length < 2) return;
      const total = (ago: number) => {
        const i = notes.findIndex((n) => n.ago <= ago);
        if (i < 0) return null;
        const b = notes[i];
        const a = notes[i - 1];
        if (!a) return b.ago === ago ? b.down + b.up : null;
        return a.down + a.up + ((b.down + b.up - a.down - a.up) * (a.ago - ago)) / Math.max(1, a.ago - b.ago);
      };
      const at = place();
      const past: { n: number; v: number }[] = [];
      for (let k = BARS; k > 0; k--) {
        const from = total(k * step);
        const to = total((k - 1) * step) ?? (k === 1 ? notes[notes.length - 1].down + notes[notes.length - 1].up : null);
        if (from !== null && to !== null) past.push({ n: at - k + 1, v: Math.max(0, ((to - from) * 1000) / step) });
      }
      setMinute((m) => (past.length ? whole(past) : m));
    };
    const back = () => {
      if (document.hidden) return;
      last = null;
      void fill();
    };
    document.addEventListener("visibilitychange", back);
    const read = async () => {
      if (!document.hidden) {
        const t = await api.traffic().catch(() => null);
        if (over) return;
        const at = performance.now();
        // After a while out of sight, the first reading only starts it again.
        if (t && last && at - last.at < 5000) {
          const secs = (at - last.at) / 1000;
          const down = Math.max(0, (t.down - last.down) / secs);
          const up = Math.max(0, (t.up - last.up) / secs);
          setNow({ down, up });
          const n = place();
          setMinute((m) => {
            const kept = m.filter((b) => b.n < n && b.n > n - BARS);
            return whole([...kept, { n, v: down + up }]);
          });
        }
        last = t && { ...t, at };
      }
      timer = window.setTimeout(read, step);
    };
    void fill();
    void read();
    return () => {
      over = true;
      document.removeEventListener("visibilitychange", back);
      clearTimeout(timer);
    };
  }, [on, since, slower]);
  return { now, minute };
}

/** Gray places between the newest line and the ones on their way out. */
const GAP = 4;
/** How many lines are on their way out at once, each smaller than the one after it. */
const FADING = 14;

/**
 * The last minute's speed around the earth: longer is faster. Every place has
 * one line, which grows out of its gray mark. Once the circle is full, the
 * oldest fade and shrink back into theirs, well before the new ones come around.
 */
function Minute({ minute }: { minute: { n: number; v: number }[] }) {
  const top = Math.max(FULL, ...minute.map((b) => b.v));
  const newest = minute.length ? minute[minute.length - 1].n : 0;
  const bars: ({ n: number; v: number } | undefined)[] = Array(BARS).fill(undefined);
  for (const b of minute) bars[b.n % BARS] = b;
  const full = newest >= BARS - 1;
  return (
    <svg className="hero-minute" viewBox="0 0 200 200">
      {bars.map((b, i) => {
        const age = b ? newest - b.n : 0;
        // 1 is a whole line, and 0 is the gray mark.
        const left = !b ? 0 : full ? Math.max(0, Math.min(1, (BARS - GAP - age) / FADING)) : 1;
        // Older lines are a little paler, too little to see from one second to
        // the next. In steps of five, most stay as they are and aren't redrawn.
        const green = left < 1 ? left * (1 - (0.6 * age) / BARS) : 1 - (0.6 * Math.floor(age / 5) * 5) / BARS;
        return (
          <path
            key={i}
            transform={`rotate(${(i * 360) / BARS} 100 100)`}
            d="M100 26v-22"
            style={{
              strokeDashoffset: b ? 18 * (1 - Math.sqrt(b.v / top) * left) : 18,
              stroke: `color-mix(in srgb, var(--accent) ${Math.round(green * 100)}%, #38383c)`,
              // As the circle fills up, the first few go one by one too.
              transitionDelay: newest < BARS + 1 && left < 1 && b ? `${(BARS - 1 - age) * 60}ms` : "0ms",
            }}
          />
        );
      })}
    </svg>
  );
}

interface Props {
  connected: boolean;
  pending: "on" | "off" | null;
  /** How long it's been connected, in words. */
  time: React.ReactNode;
  /** When it connected. */
  since: number;
  /** Saving battery. */
  slower: boolean;
  /** What went wrong, in words. */
  error: string | null;
  /** Connecting takes longer than usual. */
  slow: boolean;
  /** A warning about the connection. */
  notice: ReactNode;
  server: { name: string; country: string | null; icon?: string; from: string } | null;
  /** There are servers to choose from. */
  any: boolean;
  /** The three that matter most, on the card. */
  main: Row[];
  /** All of them, in the sheet. */
  rows: Row[];
  onServers: () => void;
}

/** Phones: what the connection page shows above the slider. */
export default function PhoneHome({ connected, pending, time, since, slower, error, slow, notice, server, any, main, rows, onServers }: Props) {
  const [details, setDetails] = useState(false);
  const { now, minute } = useSpeed(connected, since, slower);
  return (
    <>
      <div className={`hero ${connected ? "on" : ""} ${pending ? "pending" : ""} ${error ? "failed" : ""}`}>
        <span className="hero-mark" aria-hidden="true">
          <Minute minute={connected ? minute : []} />
          <Earth country={server?.country ?? null} icon={server?.icon} />
        </span>
        <p className="hero-value">{connected ? time : pending === "on" ? "Connecting" : "Not connected"}</p>
        <p className="hero-label">
          {connected ? (
            <>
              <span>
                <ArrowDown size={16} strokeWidth={1.5} aria-label="Download" /> {speed(now?.down ?? 0)}
              </span>
              <span>
                <ArrowUp size={16} strokeWidth={1.5} aria-label="Upload" /> {speed(now?.up ?? 0)}
              </span>
            </>
          ) : (
            // Keeps the line's place, so nothing moves when the speed comes.
            (!error && slow && "Taking more time than expected") || (error || notice ? null : "\u00a0")
          )}
        </p>
        {error ? <p className="error connect-error">{error}</p> : notice}
      </div>

      <div className="server-card">
        <button className="server-pick" onClick={onServers}>
          {server && <Flag country={server.country} icon={server.icon} />}
          <span className="server-text">
            <bdi>{server ? server.name : any ? "Choose a server" : "Add a server"}</bdi>
            {server?.from && <small>{server.from}</small>}
          </span>
          <ChevronRight size={18} strokeWidth={1.5} />
        </button>
        {server && (
          <button className="server-facts" onClick={() => setDetails(true)}>
            {main.map(([k, v]) => (
              <span key={k}>
                <small>{k}</small>
                <b>{v}</b>
              </span>
            ))}
          </button>
        )}
      </div>
      {details && server && <Details title={server.name} rows={rows} onClose={() => setDetails(false)} />}
    </>
  );
}
