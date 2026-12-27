import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ArrowDown, ArrowUp, ChevronRight } from "lucide-react";
import { api } from "./api";
import Flag from "./Flag";

const HELMET =
  "M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 150 211.3V164h22a12 12 0 0 0 12-12v-6a18 18 0 0 0-18-18H90a18 18 0 0 0-18 18v6a12 12 0 0 0 12 12h22v47.3a8 8 0 0 1-13.66 5.66L52.7 177.3A16 16 0 0 1 48 166z";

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
/** How many of the oldest are on their way out. */
const FADING = 14;
/** The least that makes the longest bar, so a trickle doesn't look like a flood. */
const FULL = 200_000;

/**
 * How fast the connection is, read once a second (every other second while
 * saving battery), and only while the page is on screen.
 */
function useSpeed(connected: boolean, live: boolean, slower: boolean) {
  const [now, setNow] = useState<{ down: number; up: number } | null>(null);
  const [minute, setMinute] = useState<{ n: number; v: number }[]>([]);
  /** Counts the readings: each takes the next place in the circle. */
  const count = useRef(0);
  useEffect(() => {
    if (connected) return;
    setNow(null);
    setMinute([]);
    count.current = 0;
  }, [connected]);
  const on = connected && live;
  useEffect(() => {
    if (!on) return;
    let last: { down: number; up: number; at: number } | null = null;
    let timer = 0;
    let over = false;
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
          const n = count.current++;
          setMinute((m) => [...m.slice(3 - BARS), { n, v: down + up }]);
        }
        last = t && { ...t, at };
      }
      timer = window.setTimeout(read, slower ? 2000 : 1000);
    };
    void read();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [on, slower]);
  return { now, minute };
}

/** The last minute's speed around the helmet: longer is faster, and it fades with age. */
function Minute({ minute }: { minute: { n: number; v: number }[] }) {
  const top = Math.max(FULL, ...minute.map((b) => b.v));
  const newest = minute.length ? minute[minute.length - 1].n : 0;
  const bars: ({ n: number; v: number } | undefined)[] = Array(BARS).fill(undefined);
  for (const b of minute) bars[b.n % BARS] = b;
  /** The oldest shrink and fade away one after another, well before the new ones come around. */
  const left = (b: { n: number }) => Math.max(0, Math.min(1, (BARS - 4 - (newest - b.n)) / FADING));
  return (
    <svg className="hero-minute" viewBox="0 0 200 200">
      {bars.map((b, i) => (
        <g key={i} transform={`rotate(${(i * 360) / BARS} 100 100)`}>
          <path className="still" d="M100 26v-4" />
          {/* Always there, so its length has something to grow from. */}
          <path
            className={`bar ${b ? "" : "gone"}`}
            d="M100 26v-22"
            style={{
              strokeDashoffset: b ? 18 * (1 - Math.sqrt(b.v / top) * left(b)) : 18,
              opacity: b ? (1 - (0.6 * (newest - b.n)) / BARS) * left(b) : 0,
            }}
          />
        </g>
      ))}
    </svg>
  );
}

interface Props {
  connected: boolean;
  pending: "on" | "off" | null;
  /** How long it's been connected, in words. */
  time: string;
  /** The page is the one on screen. */
  live: boolean;
  /** Saving battery. */
  slower: boolean;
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
export default function PhoneHome({ connected, pending, time, live, slower, server, any, main, rows, onServers }: Props) {
  const [details, setDetails] = useState(false);
  const { now, minute } = useSpeed(connected, live, slower);
  return (
    <>
      <div className={`hero ${connected ? "on" : ""} ${pending ? "pending" : ""}`}>
        <span className="hero-mark" aria-hidden="true">
          <Minute minute={connected ? minute : []} />
          <svg className="hero-helmet" viewBox="24 20 208 208" fill="currentColor">
            <path d={HELMET} />
          </svg>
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
            "\u00a0"
          )}
        </p>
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
