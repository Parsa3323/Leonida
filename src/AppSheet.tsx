import { memo, useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { Check, Search, X } from "lucide-react";
import type { AppRule } from "./api";
import { AppIcon } from "./Settings";
import Sheet from "./Sheet";

/** Drawn while the sheet comes up. The rest waits until it's there. */
const FIRST = 14;

const Row = memo(function Row({ app, on, turn }: { app: AppRule; on: boolean; turn: (app: AppRule) => void }) {
  return (
    <li>
      <button className="item" role="checkbox" aria-checked={on} onClick={() => turn(app)}>
        <AppIcon app={app} />
        <bdi className="item-name">{app.name}</bdi>
        <span className="tick"><Check size={14} strokeWidth={2.5} /></span>
      </button>
    </li>
  );
});

/**
 * Phones: every app, with the chosen ones on top. A tap puts one in or takes it
 * out, and it all counts once the sheet closes, so a connection isn't changed
 * again for each app.
 */
export default function AppSheet({ title, chosen, installed, onChange, onClose }: { title: string; chosen: AppRule[]; installed: AppRule[] | null; onChange: (apps: AppRule[]) => void; onClose: () => void }) {
  const [picked, setPicked] = useState(() => new Map(chosen.map((a) => [a.id, a])));
  const [search, setSearch] = useState("");
  const query = useDeferredValue(search).trim().toLowerCase();
  const [whole, setWhole] = useState(false);
  useEffect(() => {
    const t = window.setTimeout(() => setWhole(true), 460);
    return () => clearTimeout(t);
  }, []);
  const turn = useCallback(
    (app: AppRule) =>
      setPicked((was) => {
        const now = new Map(was);
        if (!now.delete(app.id)) now.set(app.id, app);
        return now;
      }),
    [],
  );
  // On top are the ones from before it opened: a row that left at a tap would
  // move all others under the finger.
  const before = useRef(chosen).current;
  const [top, rest] = useMemo(() => {
    const here = new Map(installed?.map((a) => [a.id, a]));
    const ids = new Set(before.map((a) => a.id));
    return [before.map((a) => here.get(a.id) ?? a), installed?.filter((a) => !ids.has(a.id)) ?? []];
  }, [installed]);
  const found = (all: AppRule[]) => (query ? all.filter((a) => `${a.name} ${a.id}`.toLowerCase().includes(query)) : all);
  const parts = [found(top), found(rest)];
  const room = (i: number) => (whole ? parts[i] : parts[i].slice(0, i ? Math.max(0, FIRST - parts[0].length) : FIRST));

  const latest = useRef(picked);
  latest.current = picked;
  const done = () => {
    const now = latest.current;
    if (now.size !== chosen.length || chosen.some((a) => !now.has(a.id))) onChange([...now.values()]);
    onClose();
  };

  return (
    <Sheet
      label={title}
      className="apps-sheet"
      onClose={done}
      head={(close) => (
        <div className="apps-head">
          <span>
            <h2>{title}</h2>
            <small>{picked.size ? `${picked.size} chosen` : "None chosen"}</small>
          </span>
          {picked.size > 0 && <button className="ghost" onClick={() => setPicked(new Map())}>Clear</button>}
          <button className="primary" onClick={close}>Done</button>
        </div>
      )}
    >
      <label className="apps-search">
        <Search size={18} strokeWidth={1.5} />
        <input placeholder="Search" aria-label="Search apps" value={search} onChange={(e) => setSearch(e.target.value)} spellCheck={false} enterKeyHint="search" onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
        {search && <button aria-label="Clear the search" onClick={() => setSearch("")}><X size={18} strokeWidth={1.5} /></button>}
      </label>
      <div className="apps-all" aria-busy={!installed}>
        {[0, 1].map((i) => (
          <section key={i}>
            {parts[i].length > 0 && top.length > 0 && <h3>{i ? "Other apps" : "Chosen before"}</h3>}
            <ul>{room(i).map((a) => <Row key={a.id} app={a} on={picked.has(a.id)} turn={turn} />)}</ul>
          </section>
        ))}
        {!installed && [0, 1, 2, 3, 4, 5].map((i) => <span className="apps-wait" key={i}><i className="skeleton" /><i className="skeleton" /></span>)}
        {installed && !parts[0].length && !parts[1].length && <p className="hint">No apps found</p>}
      </div>
    </Sheet>
  );
}
