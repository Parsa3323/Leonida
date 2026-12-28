import { useEffect, useState } from "react";
import { flagOf } from "./Flag";

/** A piece of a country, and the box around it: left, top, right, bottom. */
type Piece = [string, number, number, number, number];
/** The earth from above a country, on a circle of 60. See scripts/globe.mjs. */
interface View {
  land: string;
  /** The borders between countries. */
  lines: string;
  flags: Piece[];
  /** The country is too small to fill, so a round flag marks its place. */
  dot?: 1;
}

const views: Record<string, View> = {};

/** Each country's view is a file of its own, read when it's needed. */
async function load(code: string): Promise<string> {
  if (views[code]) return code;
  try {
    views[code] = (await import(/* @vite-ignore */ `/globe/${code}.js`)).default;
    return code;
  } catch {
    // A flag that isn't a country's, like the EU's.
    return code === "world" ? code : load("world");
  }
}

/** The earth, turned to the server's country, which is filled with its flag. */
export default function Earth({ country, icon }: { country: string | null; icon?: string }) {
  // A symbol the panel's owner chose hides the flag, not where the server is.
  const { code, src } = flagOf(country, icon?.startsWith("flag:") ? icon : undefined);
  const want = code && src ? code.toLowerCase() : "world";
  // The last one stays until the next is there, so the ring is never empty.
  const [shown, setShown] = useState({ code: views[want] ? want : "", src, turned: false });
  useEffect(() => {
    let gone = false;
    void load(want).then((code) => {
      if (!gone) setShown((s) => (s.code === code && s.src === src ? s : { code, src, turned: s.code !== "" }));
    });
    return () => {
      gone = true;
    };
  }, [want, src]);
  const view = views[shown.code];
  return (
    <svg className="hero-earth" viewBox="-62 -62 124 124">
      <defs>
        <clipPath id="earth-dot">
          <circle r="9" />
        </clipPath>
        {view?.flags.map(([d], i) => (
          <clipPath id={`earth-${i}`} key={i}>
            <path d={d} />
          </clipPath>
        ))}
      </defs>
      <circle r="60" fill="#1c1c20" />
      {view && (
        <g key={shown.code} className={shown.turned ? "earth-turned" : undefined}>
          <path className="earth-land" d={view.land} />
          <path className="earth-lines" d={view.lines} />
          <g className="earth-flag">
            {view.flags.map(([d, x0, y0, x1, y1], i) => {
              // Big enough to cover the country, whatever its shape.
              const w = Math.max(x1 - x0, ((y1 - y0) * 4) / 3);
              const h = (w * 3) / 4;
              return (
                <g key={i}>
                  <image href={shown.src} x={(x0 + x1 - w) / 2} y={(y0 + y1 - h) / 2} width={w} height={h} clipPath={`url(#earth-${i})`} />
                  <path className="earth-edge" d={d} />
                </g>
              );
            })}
            {view.dot && (
              <>
                <image href={shown.src} x="-12" y="-9" width="24" height="18" clipPath="url(#earth-dot)" />
                <circle className="earth-edge" r="9" />
              </>
            )}
          </g>
        </g>
      )}
    </svg>
  );
}
