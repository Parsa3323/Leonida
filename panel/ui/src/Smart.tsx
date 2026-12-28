import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeft, ArrowUp, Check, Clock, GitBranch, Hourglass, LayoutGrid, type LucideIcon, Maximize, MessageSquare, Minus, Play, Plug, Plus, Redo2, Repeat, ServerCog, Smartphone, Trash2, Undo2, X,
} from "lucide-react";
import { AddServer, Chips, Confirm, Dialog, errorText, type Guard, ICON, PRESETS, BLANK, Switch, useSubmit } from "./App";
import { api, type Ask, type AskKind, type Block, type Flow, FlowError, type FlowNode, type FlowRun, type Server, serverKind, type ServerRef } from "./api";
import Select from "./Select";
import { IconPicker, ServerIcon } from "./ServerIcon";

type Side = "app" | "panel";

/** What each block is called and does. `side` is where it can run. */
const BLOCKS: Record<Block["type"], { name: string; about: string; icon: LucideIcon; side: Side | "both"; outs: [string, string][] }> = {
  connected: { name: "When someone connects", about: "Runs in their app", icon: Smartphone, side: "app", outs: [["next", ""]] },
  every: { name: "Every few minutes", about: "Runs on this panel", icon: Clock, side: "panel", outs: [["next", ""]] },
  connect: { name: "Connect", about: "Tries servers until one works", icon: Plug, side: "app", outs: [["failed", "None work"]] },
  if: { name: "If", about: "Goes one way or the other", icon: GitBranch, side: "both", outs: [["yes", "Yes"], ["no", "No"]] },
  repeat: { name: "Repeat", about: "Does the same blocks again", icon: Repeat, side: "both", outs: [["each", "Each time"], ["done", "Afterwards"]] },
  wait: { name: "Wait", about: "Pauses for some seconds", icon: Hourglass, side: "both", outs: [["next", ""]] },
  tell: { name: "Show a message", about: "Tells the person something", icon: MessageSquare, side: "app", outs: [["next", ""]] },
  make: { name: "Make a server", about: "Runs one here, and replaces it when it's blocked", icon: ServerCog, side: "panel", outs: [["next", "Ready"], ["failed", "Couldn't make it"]] },
};

function fresh(type: Block["type"], side: Side): Block {
  switch (type) {
    case "connected": return { type };
    case "every": return { type, minutes: 5 };
    case "connect": return { type, servers: [], how: "fastest" };
    case "if": return { type, match: "all", asks: [freshAsk(side === "app" ? "answers" : "unreachable")] };
    case "repeat": return { type, times: 3 };
    case "wait": return { type, seconds: 5 };
    case "tell": return { type, text: "" };
    case "make": return { type, name: "Spare server", like: null, spec: { ...BLANK, ...PRESETS[0].spec }, from: 20100, to: 60000, people: 1, minutes: 30 };
  }
}

function freshAsk(test: AskKind): Ask {
  switch (test) {
    case "answers": return { test, servers: [], not: false };
    case "ping": return { test, servers: [], op: "under", ms: 200 };
    case "unreachable": return { test, servers: [], people: 1, minutes: 30 };
    case "time": return { test, from: "18:00", to: "23:00" };
    case "device": return { test, device: "phone" };
    case "data": return { test, op: "under", gb: 5 };
  }
}

const ASKS: Record<AskKind, { name: string; side: Side | "both" }> = {
  answers: { name: "A server answers", side: "both" },
  ping: { name: "Ping", side: "both" },
  unreachable: { name: "People can't reach a server", side: "panel" },
  time: { name: "Time of day", side: "app" },
  device: { name: "Device", side: "app" },
  data: { name: "Data left", side: "app" },
};

// Drawing: every size is known, so lines need no measuring.
const W = 232;
const HEAD = 60;
const ROW = 28;
const GRID = 20;
const snap = (n: number) => Math.round(n / GRID) * GRID;
const labelled = (t: Block["type"]) => BLOCKS[t].outs.some(([, label]) => label);
const heightOf = (t: Block["type"]) => HEAD + (labelled(t) ? BLOCKS[t].outs.length * ROW + 8 : 0);
const inAt = (n: FlowNode) => ({ x: n.x, y: n.y + HEAD / 2 });
const outAt = (n: FlowNode, out: string) => {
  const i = BLOCKS[n.type].outs.findIndex(([o]) => o === out);
  return { x: n.x + W, y: labelled(n.type) ? n.y + HEAD + i * ROW + ROW / 2 : n.y + HEAD / 2 };
};
const curve = (a: { x: number; y: number }, b: { x: number; y: number }) => {
  const d = Math.max(40, Math.abs(b.x - a.x) / 2);
  return `M${a.x} ${a.y}C${a.x + d} ${a.y} ${b.x - d} ${b.y} ${b.x} ${b.y}`;
};

/** The blocks after a start, itself too. */
function reached(flow: Flow, from: string) {
  const seen = new Set<string>();
  const left = [from];
  while (left.length) {
    const id = left.pop()!;
    if (seen.has(id)) continue;
    seen.add(id);
    for (const e of flow.edges) if (e.from === id) left.push(e.to);
  }
  return seen;
}

/** Where a block runs: under someone connecting, under a timer, or nowhere yet. */
function sideOf(flow: Flow, id: string): Side | null {
  for (const n of flow.nodes) {
    if (n.type !== "connected" && n.type !== "every") continue;
    if (reached(flow, n.id).has(id)) return n.type === "connected" ? "app" : "panel";
  }
  return null;
}

const newId = (flow: Flow, type: string) => {
  let i = 1;
  while (flow.nodes.some((n) => n.id === `${type}${i}`)) i++;
  return `${type}${i}`;
};

const refKey = (r: ServerRef) => (typeof r === "number" ? `s${r}` : `m${r.made}`);

/** Whether a smart server works in Leonida alone. */
function OnlyLeonida({ on, onChange }: { on: boolean; onChange: (v: boolean) => void }) {
  return (
    <Switch id="only-leonida" label="Only in Leonida" on={on} onChange={onChange}
      hint={on
        ? "Its servers leave people's subscription links, and those this panel runs with Xray are disguised in a way only this panel has. Other apps can't use them"
        : "People can use its servers in other apps too, with their subscription link"} />
  );
}

/** Starting points for a new smart server. Made when asked for, as App.tsx, where BLANK is, loads after this file. */
const templates = (): { id: string; name: string; about: string; hosting?: boolean; flow: Flow | null }[] => [
  {
    id: "leoray", name: "Leoray", about: "Makes the servers for you: Hysteria 2 and VLESS, and WireGuard where this machine can run it. Leonida uses the first that works and moves on when it stops", hosting: true, flow: null,
  },
  {
    id: "fastest", name: "The fastest that works", about: "Pings your servers from each person's device and connects to the best one",
    flow: {
      nodes: [{ id: "start", type: "connected", x: 0, y: 0 }, { id: "connect", type: "connect", x: 320, y: 0, servers: [], how: "fastest" }],
      edges: [{ from: "start", out: "next", to: "connect" }],
    },
  },
  {
    id: "backup", name: "Main servers, then backups", about: "Tries the main ones three times, then moves on to the backups",
    flow: {
      nodes: [
        { id: "start", type: "connected", x: 0, y: 0 },
        { id: "repeat", type: "repeat", x: 320, y: 0, times: 3 },
        { id: "main", type: "connect", x: 640, y: -60, servers: [], how: "fastest" },
        { id: "wait", type: "wait", x: 960, y: -60, seconds: 3 },
        { id: "backup", type: "connect", x: 640, y: 120, servers: [], how: "listed" },
        { id: "tell", type: "tell", x: 960, y: 120, text: "Every server is down right now. Try again in a few minutes" },
      ],
      edges: [
        { from: "start", out: "next", to: "repeat" },
        { from: "repeat", out: "each", to: "main" },
        { from: "main", out: "failed", to: "wait" },
        { from: "repeat", out: "done", to: "backup" },
        { from: "backup", out: "failed", to: "tell" },
      ],
    },
  },
  {
    id: "renew", name: "A new server when one is blocked", about: "When people can't reach your server, the panel makes another and their apps use it", hosting: true,
    flow: {
      nodes: [
        { id: "start", type: "connected", x: 0, y: 0 },
        { id: "main", type: "connect", x: 320, y: 0, servers: [], how: "fastest" },
        { id: "spare", type: "connect", x: 640, y: 0, servers: [{ made: "make" }], how: "listed" },
        { id: "tell", type: "tell", x: 960, y: 0, text: "Servers are being replaced. Try again in a few minutes" },
        { id: "every", type: "every", x: 0, y: 200, minutes: 5 },
        { id: "if", type: "if", x: 320, y: 200, match: "all", asks: [{ test: "unreachable", servers: [], people: 1, minutes: 30 }] },
        { ...(fresh("make", "panel") as Extract<Block, { type: "make" }>), id: "make", x: 640, y: 200 },
      ],
      edges: [
        { from: "start", out: "next", to: "main" },
        { from: "main", out: "failed", to: "spare" },
        { from: "spare", out: "failed", to: "tell" },
        { from: "every", out: "next", to: "if" },
        { from: "if", out: "yes", to: "make" },
      ],
    },
  },
];

/** A new smart server: its name, icon and what its flow starts as. */
export function NewSmart({ hosting, onClose, onSave }: { hosting: boolean; onClose: () => void; onSave: (name: string, icon: string, flow: Flow | null, only: boolean) => Promise<void> }) {
  const [name, setName] = useState("");
  const [icon, setIcon] = useState("");
  const offered = useMemo(() => templates().filter((t) => hosting || !t.hosting), [hosting]);
  const [template, setTemplate] = useState(offered[0].id);
  const [only, setOnly] = useState(false);
  const { busy, error, submit } = useSubmit(() => onSave(name.trim(), icon, structuredClone(offered.find((t) => t.id === template)!.flow), only));
  return (
    <Dialog title="New smart server" onClose={onClose} onSubmit={submit}>
      <p className="dialog-text">People see one server in Leonida. Behind it, your flow decides which server they get</p>
      <label>
        Name
        <input className="field" value={name} onChange={(e) => setName(e.target.value)} placeholder="Auto" maxLength={60} autoFocus />
      </label>
      <IconPicker value={icon} onChange={setIcon} />
      <fieldset className="smart-starts">
        <legend>Start from</legend>
        {offered.map((t) => (
          <label key={t.id} className="item choice">
            <input type="radio" name="template" checked={template === t.id} onChange={() => setTemplate(t.id)} />
            <span className="choice-text">
              {t.name}
              <small>{t.about}</small>
            </span>
          </label>
        ))}
      </fieldset>
      <OnlyLeonida on={only} onChange={setOnly} />
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        <button type="button" className="ghost" onClick={onClose}>Cancel</button>
        <button className="primary" disabled={busy || !name.trim()}>{template === "leoray" ? "Make it" : "Continue"}</button>
      </div>
    </Dialog>
  );
}

/** A smart server's name and icon, and whether other apps can use it. */
export function SmartDialog({ server, onClose, onSave, onRemove }: { server: Server; onClose: () => void; onSave: (name: string, icon: string, only: boolean) => Promise<void>; onRemove: () => void }) {
  const [name, setName] = useState(server.name);
  const [icon, setIcon] = useState(server.icon);
  const [only, setOnly] = useState(server.only);
  const { busy, error, submit } = useSubmit(() => onSave(name.trim(), icon, only));
  return (
    <Dialog title={`Edit ${server.name}`} onClose={onClose} onSubmit={submit}>
      <label>
        Name
        <input className="field" value={name} onChange={(e) => setName(e.target.value)} maxLength={60} />
      </label>
      <IconPicker value={icon} onChange={setIcon} />
      <OnlyLeonida on={only} onChange={setOnly} />
      {error && <p className="error">{error}</p>}
      <div className="import-actions">
        <button type="button" className="ghost text-danger push" onClick={onRemove}>Remove</button>
        <button type="button" className="ghost" onClick={onClose}>Cancel</button>
        <button className="primary" disabled={busy || !name.trim()}>Save</button>
      </div>
    </Dialog>
  );
}

const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

type View = { x: number; y: number; k: number };
type Adding = { x: number; y: number; at: { x: number; y: number }; from: { id: string; out: string } };

/** The flow's editor, over the whole panel. */
export default function FlowEditor({ server, start, servers, hosting, relaying, guard, reload, onClose }: { server: Server; start: Flow | null; servers: Server[]; hosting: boolean; relaying: boolean; guard: Guard; reload: () => Promise<void>; onClose: () => void }) {
  const [flow, setFlow] = useState<Flow | null>(start);
  const [saved, setSaved] = useState<string | null>(null);
  const [made, setMade] = useState<Record<string, number>>({});
  const [last, setLast] = useState<FlowRun | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [line, setLine] = useState<number | null>(null);
  const [view, setView] = useState<View>({ x: 80, y: 160, k: 1 });
  const [adding, setAdding] = useState<Adding | null>(null);
  /** The list of every block, open at first where there's room for it. */
  const [blocks, setBlocks] = useState(() => window.innerWidth > 1000);
  /** A block on its way from the list to the flow. */
  const [carried, setCarried] = useState<{ type: Block["type"]; x: number; y: number } | null>(null);
  const [error, setError] = useState<{ text: string; node: string | null } | null>(null);
  const [busy, setBusy] = useState<"save" | "run" | null>(null);
  const [leaving, setLeaving] = useState(false);
  const past = useRef<Flow[]>([]);
  const future = useRef<Flow[]>([]);
  const canvas = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);

  const load = useCallback(async () => {
    const got = await guard(() => api.smart(server.id));
    setMade(got.made);
    setLast(got.last);
    return got.flow;
  }, [guard, server.id]);
  useEffect(() => {
    load().then((f) => (setSaved(JSON.stringify(f)), setFlow((now) => now ?? f)), (e) => setError({ text: errorText(e), node: null }));
  }, [load]);
  const dirty = flow !== null && saved !== null && JSON.stringify(flow) !== saved;
  useEffect(() => {
    if (!dirty) return;
    const stay = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener("beforeunload", stay);
    return () => window.removeEventListener("beforeunload", stay);
  }, [dirty]);

  /** Changes the flow, so that it can be undone. Typing in one field is one step. */
  const step = useRef("");
  const now = useRef(flow);
  now.current = flow;
  const change = useCallback((f: (flow: Flow) => Flow, what = "") => {
    const old = now.current;
    if (!old) return;
    const next = f(old);
    if (next === old) return;
    if (!what || what !== step.current) past.current = [...past.current.slice(-49), old];
    step.current = what;
    future.current = [];
    // Kept right away, as a second change can come before the page draws.
    now.current = next;
    setFlow(next);
    setError(null);
  }, []);
  const undo = () => {
    const back = past.current.pop();
    if (!back || !flow) return;
    future.current.push(flow);
    step.current = "";
    setFlow(back);
  };
  const redo = () => {
    const next = future.current.pop();
    if (!next || !flow) return;
    past.current.push(flow);
    step.current = "";
    setFlow(next);
  };

  /** The whole flow in sight, no larger than it is. */
  const fit = useCallback((f: Flow) => {
    const el = canvas.current;
    if (!el || !f.nodes.length) return;
    const [w, h] = [el.clientWidth, el.clientHeight];
    const x0 = Math.min(...f.nodes.map((n) => n.x));
    const y0 = Math.min(...f.nodes.map((n) => n.y));
    const x1 = Math.max(...f.nodes.map((n) => n.x + W));
    const y1 = Math.max(...f.nodes.map((n) => n.y + heightOf(n.type)));
    const k = Math.max(0.3, Math.min(1, (w - 96) / (x1 - x0), (h - 96) / (y1 - y0)));
    setView({ k, x: (w - (x1 - x0) * k) / 2 - x0 * k, y: (h - (y1 - y0) * k) / 2 - y0 * k });
  }, []);
  const placed = useRef(false);
  useLayoutEffect(() => {
    if (!flow || placed.current) return;
    placed.current = true;
    fit(flow);
  }, [flow, fit]);

  // A chosen block's settings take room beside the flow: keep it in sight.
  const viewNow = useRef(view);
  viewNow.current = view;
  useLayoutEffect(() => {
    const el = canvas.current;
    const n = now.current?.nodes.find((x) => x.id === picked);
    if (!el || !n) return;
    const { x, y, k } = viewNow.current;
    const [left, top, w, h] = [n.x * k + x, n.y * k + y, W * k, heightOf(n.type) * k];
    // On a narrow screen they cover its lower part instead.
    const tall = window.innerWidth <= 760 ? el.clientHeight * 0.4 : el.clientHeight;
    const by = (at: number, size: number, room: number) => (at + size > room - 24 ? Math.max(24, room - 24 - size) - at : at < 24 ? 24 - at : 0);
    const [dx, dy] = [by(left, w, el.clientWidth), by(top, h, tall)];
    if (dx || dy) setView((v) => ({ ...v, x: v.x + dx, y: v.y + dy }));
  }, [picked]);

  const toFlow = (x: number, y: number) => {
    const r = canvas.current!.getBoundingClientRect();
    return { x: (x - r.left - view.x) / view.k, y: (y - r.top - view.y) / view.k };
  };
  const zoom = (by: number, cx?: number, cy?: number) =>
    setView((v) => {
      const el = canvas.current!;
      const [x, y] = [cx ?? el.clientWidth / 2, cy ?? el.clientHeight / 2];
      const k = Math.max(0.3, Math.min(1.5, v.k * by));
      return { k, x: x - ((x - v.x) / v.k) * k, y: y - ((y - v.y) / v.k) * k };
    });
  // React listens to the wheel passively, and this keeps the page still.
  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      if (e.ctrlKey || e.metaKey) zoom(Math.exp(-e.deltaY * 0.004), e.clientX - r.left, e.clientY - r.top);
      else setView((v) => ({ ...v, x: v.x - (e.shiftKey ? e.deltaY : e.deltaX), y: v.y - (e.shiftKey ? 0 : e.deltaY) }));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);

  /** Follows the pointer from here until it lifts. */
  const follow = (e: React.PointerEvent, move: (dx: number, dy: number, e: PointerEvent) => void, up: (moved: boolean, e: PointerEvent) => void) => {
    const [x, y, id] = [e.clientX, e.clientY, e.pointerId];
    let moved = false;
    const onMove = (m: PointerEvent) => {
      if (m.pointerId !== id) return;
      if (!moved && Math.hypot(m.clientX - x, m.clientY - y) < 4) return;
      moved = true;
      move(m.clientX - x, m.clientY - y, m);
    };
    const onUp = (m: PointerEvent) => {
      if (m.pointerId !== id) return;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      up(moved, m);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  };

  const [panning, setPanning] = useState(false);
  const pan = (e: React.PointerEvent) => {
    if (e.button > 1) return;
    setAdding(null);
    setLine(null);
    const from = view;
    follow(
      e,
      (dx, dy) => (setPanning(true), setView((v) => ({ ...v, x: from.x + dx, y: from.y + dy }))),
      (moved) => (setPanning(false), moved || setPicked(null)),
    );
  };
  const drag = (e: React.PointerEvent, n: FlowNode) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    setAdding(null);
    setLine(null);
    const what = `move ${n.id} ${e.timeStamp}`;
    follow(
      e,
      (dx, dy) => change((f) => ({ ...f, nodes: f.nodes.map((m) => (m.id === n.id ? { ...m, x: snap(n.x + dx / view.k), y: snap(n.y + dy / view.k) } : m)) }), what),
      (moved) => moved || setPicked(n.id),
    );
  };

  const [pulling, setPulling] = useState<{ from: { id: string; out: string }; x: number; y: number; over: string | null } | null>(null);
  /** Whether a line may go there: not to a start, itself, or round in a circle. */
  const joins = (from: string, to: string) => {
    const n = flow?.nodes.find((x) => x.id === to);
    return !!flow && !!n && n.type !== "connected" && n.type !== "every" && !reached(flow, to).has(from);
  };
  const join = (f: Flow, from: string, out: string, to: string): Flow => ({ ...f, edges: [...f.edges.filter((e) => e.from !== from || e.out !== out), { from, out, to }] });
  const pull = (e: React.PointerEvent, n: FlowNode, out: string) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    setPicked(null);
    setLine(null);
    setAdding(null);
    const under = (m: PointerEvent) => (document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>("[data-node]")?.dataset.node ?? null);
    follow(
      e,
      (_x, _y, m) => {
        const over = under(m);
        setPulling({ from: { id: n.id, out }, ...toFlow(m.clientX, m.clientY), over: over && joins(n.id, over) ? over : null });
      },
      (moved, m) => {
        setPulling(null);
        if (m.type === "pointercancel") return;
        const over = moved ? under(m) : null;
        if (over) {
          if (joins(n.id, over)) change((f) => join(f, n.id, out, over));
          return;
        }
        const r = canvas.current!.getBoundingClientRect();
        // Dropped on nothing, or only pressed: choose the next block there.
        const at = moved ? toFlow(m.clientX, m.clientY) : { x: n.x + W + 88, y: outAt(n, out).y };
        setAdding({ x: m.clientX - r.left, y: m.clientY - r.top, at: { x: at.x, y: at.y - HEAD / 2 }, from: { id: n.id, out } });
      },
    );
  };

  const add = (type: Block["type"], to: { x: number; y: number }, from: Adding["from"] | null) => {
    if (!flow) return;
    const side: Side = BLOCKS[type].side !== "both" ? (BLOCKS[type].side as Side) : (from && sideOf(flow, from.id)) || "app";
    const id = newId(flow, type);
    let [x, y] = [snap(to.x), snap(to.y)];
    // Not on top of another block.
    while (flow.nodes.some((n) => Math.abs(n.x - x) < W && y < n.y + heightOf(n.type) + GRID && n.y < y + heightOf(type) + GRID)) y += GRID;
    change((f) => {
      const next = { ...f, nodes: [...f.nodes, { ...fresh(type, side), id, x, y } as FlowNode] };
      return from ? join(next, from.id, from.out, id) : next;
    });
    setAdding(null);
    setPicked(id);
  };
  /** From the list: pressed, it goes in the middle. Dragged, where it's let go. */
  const addMiddle = (type: Block["type"]) => {
    const r = canvas.current!.getBoundingClientRect();
    const mid = toFlow(r.left + r.width / 2, r.top + r.height / 2);
    add(type, { x: mid.x - W / 2, y: mid.y - HEAD / 2 }, null);
    if (window.innerWidth <= 760) setBlocks(false);
  };
  const dragged = useRef(false);
  const carry = (e: React.PointerEvent, type: Block["type"]) => {
    dragged.current = false;
    // A finger scrolls the list instead.
    if (e.button !== 0 || e.pointerType === "touch") return;
    follow(
      e,
      (_x, _y, m) => (dragged.current = true, setCarried({ type, x: m.clientX, y: m.clientY })),
      (moved, m) => {
        setCarried(null);
        const r = canvas.current!.getBoundingClientRect();
        if (!moved || m.type === "pointercancel" || m.clientX < r.left || m.clientX > r.right || m.clientY < r.top || m.clientY > r.bottom) return;
        const to = toFlow(m.clientX, m.clientY);
        add(type, { x: to.x - W / 2, y: to.y - HEAD / 2 }, null);
      },
    );
  };
  const remove = (id: string) => {
    change((f) => ({ nodes: f.nodes.filter((n) => n.id !== id), edges: f.edges.filter((e) => e.from !== id && e.to !== id) }));
    setPicked(null);
  };
  const cut = (i: number) => {
    change((f) => ({ ...f, edges: f.edges.filter((_, j) => j !== i) }));
    setLine(null);
  };

  const failed = (e: unknown) => {
    const node = e instanceof FlowError ? e.node : null;
    setError({ text: errorText(e), node });
    if (node) setPicked(node);
  };
  const save = async () => {
    if (!flow || busy) return false;
    setBusy("save");
    try {
      await guard(() => api.saveSmart(server.id, flow));
      setSaved(JSON.stringify(flow));
      await load();
      void reload();
      setError(null);
      return true;
    } catch (e) {
      failed(e);
      return false;
    } finally {
      setBusy(null);
    }
  };
  const run = async () => {
    if (dirty && !(await save())) return;
    setBusy("run");
    try {
      setLast((await guard(() => api.runSmart(server.id))).last);
      await load();
      void reload();
    } catch (e) {
      failed(e);
    } finally {
      setBusy(null);
    }
  };
  const close = () => (dirty ? setLeaving(true) : onClose());

  const keys = useRef((_: KeyboardEvent) => {});
  keys.current = (e) => {
    if (document.querySelector(".backdrop, .context-menu")) return;
    const typing = (e.target as Element).closest?.("input, textarea, select");
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === "s") return e.preventDefault(), void save();
    if (mod && !typing && e.key.toLowerCase() === "z") return e.preventDefault(), e.shiftKey ? redo() : undo();
    if (mod && !typing && e.key.toLowerCase() === "y") return e.preventDefault(), redo();
    if (e.key === "Escape") {
      if (adding) setAdding(null);
      else if (picked) setPicked(null);
      else if (line !== null) setLine(null);
      return;
    }
    if (typing || (e.key !== "Delete" && e.key !== "Backspace")) return;
    if (line !== null) cut(line);
    else if (node && node.type !== "connected") remove(node.id);
  };
  useEffect(() => {
    const key = (e: KeyboardEvent) => keys.current(e);
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, []);

  const node = flow?.nodes.find((n) => n.id === picked) ?? null;
  const timed = !!flow?.nodes.some((n) => n.type === "every");
  const nameOf = useCallback(
    (r: ServerRef) => {
      if (typeof r === "number") return servers.find((s) => s.id === r)?.name ?? "A removed server";
      const m = flow?.nodes.find((n) => n.id === r.made);
      return m?.type === "make" ? m.name || "New server" : "A removed server";
    },
    [servers, flow],
  );
  const wentThrough = new Set(last?.path ?? []);

  return (
    <div className="flow" ref={box} role="dialog" aria-modal="true" aria-label={`${server.name}'s flow`}>
      <header className="flow-head">
        <button className="icon-btn" aria-label="Back to Automation" title="Back" onClick={close}>
          <ArrowLeft {...ICON} />
        </button>
        {server.icon && <ServerIcon icon={server.icon} />}
        <h1><bdi>{server.name}</bdi></h1>
        {dirty && <small className="muted flow-dirty">Not saved</small>}
        <button className="icon-btn" aria-label="Undo" title="Undo" disabled={!past.current.length} onClick={undo}><Undo2 {...ICON} /></button>
        <button className="icon-btn" aria-label="Redo" title="Redo" disabled={!future.current.length} onClick={redo}><Redo2 {...ICON} /></button>
        <button
          className={`ghost ${blocks ? "active" : ""}`}
          aria-label="Blocks"
          aria-expanded={blocks}
          onClick={() => (setAdding(null), setBlocks(!blocks))}
        >
          <LayoutGrid {...ICON} /> <span>Blocks</span>
        </button>
        {timed && (
          <button className="ghost" aria-label="Run now" disabled={busy !== null} onClick={() => void run()} title="Does what's under Every few minutes once, now">
            <Play {...ICON} /> <span>{busy === "run" ? "Running" : "Run now"}</span>
          </button>
        )}
        <button className="primary" disabled={!dirty || busy !== null} onClick={() => void save()}>{busy === "save" ? "Saving" : "Save"}</button>
      </header>
      {error && <p className="error flow-error" role="alert">{error.text}</p>}
      <div className="flow-body">
        {blocks && (
          <BlockList
            hosting={hosting}
            onDown={carry}
            onPick={(type) => (dragged.current ? (dragged.current = false) : addMiddle(type))}
            onClose={() => setBlocks(false)}
          />
        )}
        <div
          className={`flow-canvas ${panning ? "panning" : ""}`}
          ref={canvas}
          onPointerDown={pan}
          style={{ backgroundPosition: `${view.x}px ${view.y}px`, backgroundSize: `${GRID * view.k}px ${GRID * view.k}px` }}
        >
          {flow && (
            <div className="flow-space" style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.k})` }}>
              <svg className="flow-lines" aria-hidden="true">
                {flow.edges.map((e, i) => {
                  const [a, b] = [flow.nodes.find((n) => n.id === e.from), flow.nodes.find((n) => n.id === e.to)];
                  if (!a || !b) return null;
                  const d = curve(outAt(a, e.out), inAt(b));
                  return (
                    <g key={`${e.from} ${e.out}`} className={line === i ? "on" : ""} onPointerDown={(ev) => (ev.stopPropagation(), setPicked(null), setAdding(null), setLine(i))}>
                      <path className="hit" d={d} />
                      <path className="line" d={d} />
                    </g>
                  );
                })}
                {pulling && (() => {
                  const a = flow.nodes.find((n) => n.id === pulling.from.id)!;
                  const over = flow.nodes.find((n) => n.id === pulling.over);
                  return <path className="line pulled" d={curve(outAt(a, pulling.from.out), over ? inAt(over) : pulling)} />;
                })()}
              </svg>
              {flow.nodes.map((n) => (
                <BlockCard
                  key={n.id}
                  node={n}
                  text={summary(n, nameOf)}
                  selected={picked === n.id}
                  target={pulling?.over === n.id}
                  wrong={error?.node === n.id}
                  ran={wentThrough.has(n.id)}
                  joined={flow.edges.filter((e) => e.from === n.id).map((e) => e.out)}
                  onDown={(e) => drag(e, n)}
                  onOpen={() => setPicked(n.id)}
                  onMove={(dx, dy) => change((f) => ({ ...f, nodes: f.nodes.map((m) => (m.id === n.id ? { ...m, x: m.x + dx, y: m.y + dy } : m)) }), `keys ${n.id}`)}
                  onPull={(e, out) => pull(e, n, out)}
                />
              ))}
              {line !== null && flow.edges[line] && (() => {
                const e = flow.edges[line];
                const [a, b] = [flow.nodes.find((n) => n.id === e.from), flow.nodes.find((n) => n.id === e.to)];
                if (!a || !b) return null;
                const [p, q] = [outAt(a, e.out), inAt(b)];
                return (
                  <button className="flow-cut" style={{ left: (p.x + q.x) / 2, top: (p.y + q.y) / 2 }} aria-label="Remove this line" title="Remove" onPointerDown={(ev) => ev.stopPropagation()} onClick={() => cut(line)}>
                    <X size={14} strokeWidth={2} />
                  </button>
                );
              })()}
            </div>
          )}
          {adding && flow && (
            <BlockMenu
              at={adding}
              side={sideOf(flow, adding.from.id)}
              hosting={hosting}
              onPick={(type) => add(type, adding.at, adding.from)}
            />
          )}
          <div className="flow-zoom" onPointerDown={(e) => e.stopPropagation()}>
            <button className="icon-btn" aria-label="Zoom out" title="Zoom out" onClick={() => zoom(1 / 1.2)}><Minus {...ICON} /></button>
            <span>{Math.round(view.k * 100)}%</span>
            <button className="icon-btn" aria-label="Zoom in" title="Zoom in" onClick={() => zoom(1.2)}><Plus {...ICON} /></button>
            <button className="icon-btn" aria-label="Show the whole flow" title="Show everything" onClick={() => flow && fit(flow)}><Maximize {...ICON} /></button>
          </div>
          {timed && last && !adding && (
            <div className="flow-last" onPointerDown={(e) => e.stopPropagation()}>
              Last run {new Date(last.at * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}. {last.notes.length ? last.notes.join(". ") : "Nothing to do"}
            </div>
          )}
        </div>
        {node && flow && (
          <Inspector
            key={node.id}
            node={node}
            flow={flow}
            side={sideOf(flow, node.id)}
            servers={servers}
            made={made}
            hosting={hosting}
            relaying={relaying}
            guard={guard}
            reload={reload}
            nameOf={nameOf}
            joins={(to) => joins(node.id, to)}
            onChange={(to, what) => change((f) => ({ ...f, nodes: f.nodes.map((n) => (n.id === node.id ? ({ ...n, ...to } as FlowNode) : n)) }), what && `${node.id} ${what}`)}
            onJoin={(out, to) => change((f) => (to ? join(f, node.id, out, to) : { ...f, edges: f.edges.filter((e) => e.from !== node.id || e.out !== out) }))}
            onRemove={() => remove(node.id)}
            onClose={() => setPicked(null)}
          />
        )}
      </div>
      {carried && (() => {
        const b = BLOCKS[carried.type];
        return (
          <div className="flow-block flow-carried" style={{ left: carried.x - W / 2, top: carried.y - HEAD / 2, height: HEAD }}>
            <div className="flow-title"><b.icon {...ICON} /><span>{b.name}<small>{b.about}</small></span></div>
          </div>
        );
      })()}
      {leaving && (
        <Confirm title="Leave without saving?" text="Your changes to this flow are lost" action="Leave" onCancel={() => setLeaving(false)} onConfirm={onClose} />
      )}
    </div>
  );
}

/** One line saying how a block is set. */
function summary(n: FlowNode, nameOf: (r: ServerRef) => string): string {
  const names = (list: ServerRef[]) => (list.length === 0 ? "No server chosen" : list.length === 1 ? nameOf(list[0]) : `${nameOf(list[0])} and ${list.length - 1} more`);
  switch (n.type) {
    case "connected": return "In their app";
    case "every": return `${n.minutes === 1 ? "Every minute" : `Every ${n.minutes} minutes`}, on this panel`;
    case "connect": return names(n.servers);
    case "if": return n.asks.length === 1 ? askText(n.asks[0], names) : `${n.match === "all" ? "All" : "Any"} of ${n.asks.length} things`;
    case "repeat": return count(n.times, "time", "times");
    case "wait": return count(n.seconds, "second", "seconds");
    case "tell": return n.text || "No message yet";
    case "make": return n.name || "No name yet";
  }
}

function askText(a: Ask, names: (list: ServerRef[]) => string): string {
  switch (a.test) {
    case "answers": return !a.servers.length ? names(a.servers) : `${names(a.servers)} ${a.not ? "doesn't answer" : "answers"}`;
    case "ping": return !a.servers.length ? names(a.servers) : `${names(a.servers)} ${a.op} ${a.ms} ms`;
    case "unreachable": return a.servers.length ? `People can't reach ${names(a.servers)}` : names(a.servers);
    case "time": return `From ${a.from} to ${a.to}`;
    case "device": return a.device === "phone" ? "On a phone" : "On a computer";
    case "data": return `${a.op === "under" ? "Less" : "More"} than ${a.gb} GB left`;
  }
}

function BlockCard({ node, text, selected, target, wrong, ran, joined, onDown, onOpen, onMove, onPull }: { node: FlowNode; text: string; selected: boolean; target: boolean; wrong: boolean; ran: boolean; joined: string[]; onDown: (e: React.PointerEvent) => void; onOpen: () => void; onMove: (dx: number, dy: number) => void; onPull: (e: React.PointerEvent, out: string) => void }) {
  const b = BLOCKS[node.type];
  const start = node.type === "connected" || node.type === "every";
  const rows = labelled(node.type);
  const port = (out: string, label: string) => (
    <span
      key={out}
      className={`flow-port ${joined.includes(out) ? "joined" : ""}`}
      title={joined.includes(out) ? undefined : "Drag to another block, or press to add one"}
      data-out={out}
      aria-label={label || "Next"}
      onPointerDown={(e) => onPull(e, out)}
    >
      <span className="flow-knob">{!joined.includes(out) && <Plus size={10} strokeWidth={3} />}</span>
    </span>
  );
  return (
    <div className={`flow-block ${start ? "start" : ""} ${selected ? "selected" : ""} ${target ? "target" : ""} ${wrong ? "wrong" : ""}`} data-node={node.id} style={{ left: node.x, top: node.y, height: heightOf(node.type) }} onPointerDown={onDown}>
      {!start && <span className="flow-in" />}
      <button
        className="flow-title"
        aria-pressed={selected}
        onClick={(e) => e.detail === 0 && onOpen()}
        onKeyDown={(e) => {
          const by = { ArrowLeft: [-GRID, 0], ArrowRight: [GRID, 0], ArrowUp: [0, -GRID], ArrowDown: [0, GRID] }[e.key];
          if (!by) return;
          e.preventDefault();
          onMove(by[0], by[1]);
        }}
      >
        <b.icon {...ICON} />
        <span>
          {b.name}
          <small><bdi>{text}</bdi></small>
        </span>
        {ran && <Check className="flow-ran" size={14} strokeWidth={2} aria-label="In the last run" />}
      </button>
      {rows ? b.outs.map(([out, label]) => <div className="flow-out" key={out}>{label}{port(out, label)}</div>) : port(b.outs[0][0], "")}
    </div>
  );
}

/** Every block there is, by where it runs. */
function BlockList({ hosting, onDown, onPick, onClose }: { hosting: boolean; onDown: (e: React.PointerEvent, t: Block["type"]) => void; onPick: (t: Block["type"]) => void; onClose: () => void }) {
  const groups: [string, Block["type"][]][] = [
    ["When someone connects", ["connect", "tell"]],
    ["By itself, on this panel", ["every", "make"]],
    ["Anywhere", ["if", "repeat", "wait"]],
  ];
  return (
    <aside className="flow-side flow-blocks dialog" aria-label="Blocks">
      <header className="dialog-head">
        <h2>Blocks</h2>
        <button type="button" className="icon-btn" aria-label="Close" onClick={onClose}><X {...ICON} /></button>
      </header>
      <p className="limit-note">Drag one into the flow, or click it</p>
      {groups.map(([title, types]) => (
        <section key={title}>
          <h3>{title}</h3>
          {types.map((t) => {
            const b = BLOCKS[t];
            const off = t === "make" && !hosting;
            return (
              <button type="button" key={t} disabled={off} onPointerDown={(e) => onDown(e, t)} onClick={() => onPick(t)}>
                <b.icon {...ICON} />
                <span>{b.name}<small>{off ? "Only when this panel hosts servers. Change that in Settings" : b.about}</small></span>
              </button>
            );
          })}
        </section>
      ))}
    </aside>
  );
}

/** What can come next, where a line was let go. */
function BlockMenu({ at, side, hosting, onPick }: { at: Adding; side: Side | null; hosting: boolean; onPick: (t: Block["type"]) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x: at.x, y: at.y });
  useLayoutEffect(() => {
    const m = ref.current!;
    const p = m.parentElement!;
    setPos({ x: Math.max(8, Math.min(at.x, p.clientWidth - m.offsetWidth - 8)), y: Math.max(8, Math.min(at.y, p.clientHeight - m.offsetHeight - 8)) });
    m.querySelector("button")?.focus();
  }, [at]);
  const types = (Object.keys(BLOCKS) as Block["type"][]).filter((t) => {
    if (t === "connected" || t === "every") return false;
    if (t === "make" && !hosting) return false;
    return !side || BLOCKS[t].side === "both" || BLOCKS[t].side === side;
  });
  return (
    <div className="menu flow-menu" role="menu" ref={ref} style={{ left: pos.x, top: pos.y }} onPointerDown={(e) => e.stopPropagation()}>
      {types.map((t) => {
        const b = BLOCKS[t];
        return (
          <button key={t} role="menuitem" onClick={() => onPick(t)}>
            <b.icon {...ICON} />
            <span>{b.name}<small>{b.about}</small></span>
          </button>
        );
      })}
    </div>
  );
}

function NumberField({ label, value, min, max, unit, onChange }: { label: string; value: number; min: number; max: number; unit?: string; onChange: (n: number) => void }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText((t) => (Number(t) === value ? t : String(value))), [value]);
  return (
    <label>
      {label}
      <span className="flow-number">
        <input
          className="field"
          inputMode="numeric"
          value={text}
          onChange={(e) => {
            const t = e.target.value.replace(/[^\d]/g, "").slice(0, 5);
            setText(t);
            if (Number(t) >= min && Number(t) <= max) onChange(Number(t));
          }}
          onBlur={() => {
            const n = Math.max(min, Math.min(max, Number(text) || min));
            setText(String(n));
            onChange(n);
          }}
        />
        {unit && <small>{unit}</small>}
      </span>
    </label>
  );
}

interface PickerProps {
  servers: Server[];
  flow: Flow;
  made: Record<string, number>;
  hosting: boolean;
  relaying: boolean;
  guard: Guard;
  reload: () => Promise<void>;
  nameOf: (r: ServerRef) => string;
}

/** The servers a block is about. New ones can be added right here. */
function ServerList({ value, ordered, onChange, servers, flow, made, hosting, relaying, guard, reload, nameOf }: PickerProps & { value: ServerRef[]; ordered?: boolean; onChange: (v: ServerRef[]) => void }) {
  const has = (r: ServerRef) => value.some((v) => refKey(v) === refKey(r));
  const kept = new Set(Object.entries(made).filter(([n]) => flow.nodes.some((x) => x.id === n)).map(([, id]) => id));
  const all: ServerRef[] = [
    ...flow.nodes.filter((n) => n.type === "make").map((n) => ({ made: n.id })),
    // One a block keeps is chosen by its block, so it stays right when it's replaced.
    ...servers.filter((s) => !s.smart && !kept.has(s.id)).map((s) => s.id),
  ];
  const lost = value.filter((v) => !all.some((a) => refKey(a) === refKey(v)));
  const rows = ordered ? [...value, ...all.filter((a) => !has(a))] : [...lost, ...all];
  const toggle = (r: ServerRef) => onChange(has(r) ? value.filter((v) => refKey(v) !== refKey(r)) : [...value, r]);
  return (
    <div className="label">
      <span className="pick-head">Servers <small>{value.length} chosen</small></span>
      {rows.length > 0 && (
        <ul className="list pick-list flow-servers">
          {rows.map((r) => {
            const s = typeof r === "number" ? servers.find((x) => x.id === r) : null;
            const at = value.findIndex((v) => refKey(v) === refKey(r));
            return (
              <li key={refKey(r)} className="row-wrap">
                <button type="button" className="item" role="checkbox" aria-checked={at >= 0} onClick={() => toggle(r)}>
                  <span className="tick"><Check size={12} strokeWidth={3} /></span>
                  <span className="item-name"><bdi>{nameOf(r)}</bdi></span>
                  <small>{s ? serverKind(s) : typeof r === "number" ? "" : "Made here"}</small>
                </button>
                {ordered && at > 0 && (
                  <button type="button" className="icon-btn" aria-label={`Try ${nameOf(r)} earlier`} title="Try earlier" onClick={() => onChange(value.map((v, i) => (i === at - 1 ? r : i === at ? value[at - 1] : v)))}>
                    <ArrowUp {...ICON} />
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
      <AddServer hosting={hosting} relaying={relaying} guard={guard} reload={reload} onAdded={(ids) => onChange([...value, ...ids.filter((id) => !has(id))])} />
    </div>
  );
}

function Inspector({ node, side, joins, onChange, onJoin, onRemove, onClose, ...rest }: PickerProps & { node: FlowNode; side: Side | null; joins: (to: string) => boolean; onChange: (to: Partial<Block>, what?: string) => void; onJoin: (out: string, to: string) => void; onRemove: () => void; onClose: () => void }) {
  const b = BLOCKS[node.type];
  const { flow, servers } = rest;
  /** Blocks by name, numbered when there are more of a kind. */
  const titles = useMemo(() => {
    const seen: Record<string, number> = {};
    return Object.fromEntries(
      flow.nodes.map((n) => {
        const name = BLOCKS[n.type].name;
        seen[name] = (seen[name] ?? 0) + 1;
        const more = flow.nodes.filter((m) => m.type === n.type).length > 1;
        return [n.id, more ? `${name} ${seen[name]}` : name];
      }),
    );
  }, [flow]);
  const inbounds = servers.filter((s) => s.own !== null);
  return (
    <aside className="flow-side dialog" aria-label={b.name}>
      <header className="dialog-head">
        <h2>{b.name}</h2>
        <button type="button" className="icon-btn" aria-label="Close" onClick={onClose}><X {...ICON} /></button>
      </header>
      <p className="limit-note">{b.about}{b.side === "both" && side ? `. Here, ${side === "app" ? "in the person's app" : "on this panel"}` : ""}</p>
      {node.type === "connected" && <p className="dialog-text">Servers are measured from the person's own device and network, so everyone gets what works for them. Their app also tells the panel which servers it couldn't reach</p>}
      {node.type === "every" && (
        <>
          <NumberField label="Every" unit="minutes" min={1} max={1440} value={node.minutes} onChange={(minutes) => onChange({ minutes }, "minutes")} />
          <p className="dialog-text">The panel can't tell from here whether a server is blocked where people are. Ask If people can't reach a server, which goes by what their apps say</p>
        </>
      )}
      {node.type === "connect" && (
        <>
          <Chips label="Try" value={node.how} options={["fastest", "listed", "random"]} names={(v) => ({ fastest: "Fastest first", listed: "In order", random: "Any" })[v] ?? v} onChange={(how) => onChange({ how: how as "fastest" })} />
          <ServerList {...rest} value={node.servers} ordered={node.how === "listed"} onChange={(v) => onChange({ servers: v })} />
        </>
      )}
      {node.type === "if" && (
        <>
          {node.asks.length > 1 && <Chips label="Yes when" value={node.match} options={["all", "any"]} names={(v) => (v === "all" ? "All are true" : "Any is true")} onChange={(match) => onChange({ match: match as "all" })} />}
          {node.asks.map((a, i) => (
            <AskFields
              key={i}
              {...rest}
              ask={a}
              side={side}
              onChange={(next, what) => onChange({ asks: node.asks.map((x, j) => (j === i ? next : x)) }, what && `${i} ${what}`)}
              onRemove={node.asks.length > 1 ? () => onChange({ asks: node.asks.filter((_, j) => j !== i) }) : undefined}
            />
          ))}
          {node.asks.length < 10 && (
            <button type="button" className="ghost flow-more" onClick={() => onChange({ asks: [...node.asks, freshAsk("answers")] })}>
              <Plus {...ICON} /> Ask something else too
            </button>
          )}
        </>
      )}
      {node.type === "repeat" && <NumberField label="How often" unit="times" min={1} max={20} value={node.times} onChange={(times) => onChange({ times }, "times")} />}
      {node.type === "wait" && <NumberField label="For" unit="seconds" min={1} max={60} value={node.seconds} onChange={(seconds) => onChange({ seconds }, "seconds")} />}
      {node.type === "tell" && (
        <label>
          Message
          <textarea className="field" rows={3} maxLength={200} value={node.text} onChange={(e) => onChange({ text: e.target.value }, "text")} placeholder="Like: We're fixing this. Try again tonight" />
        </label>
      )}
      {node.type === "make" && (
        <>
          <label>
            Name
            <input className="field" value={node.name} maxLength={60} onChange={(e) => onChange({ name: e.target.value }, "name")} />
          </label>
          <div className="label">
            Kind
            <Select
              label="Kind"
              value={node.like !== null ? `like ${node.like}` : (PRESETS.find((p) => JSON.stringify({ ...BLANK, ...p.spec }) === JSON.stringify(node.spec))?.name ?? "")}
              options={[
                ...PRESETS.map((p) => ({ value: p.name, name: p.name, group: "New" })),
                ...inbounds.map((s) => ({ value: `like ${s.id}`, name: s.name, group: "Same settings as" })),
              ]}
              onChange={(v) => onChange(v.startsWith("like ") ? { like: Number(v.slice(5)) } : { like: null, spec: { ...BLANK, ...PRESETS.find((p) => p.name === v)!.spec } })}
            />
          </div>
          <div className="pair">
            <NumberField label="Ports from" min={1} max={65535} value={node.from} onChange={(from) => onChange({ from }, "from")} />
            <NumberField label="To" min={1} max={65535} value={node.to} onChange={(to) => onChange({ to }, "to")} />
          </div>
          <div className="pair">
            <NumberField label="Replace it after" unit="people" min={1} max={100} value={node.people} onChange={(people) => onChange({ people }, "people")} />
            <NumberField label="Can't reach it in" unit="minutes" min={5} max={1440} value={node.minutes} onChange={(minutes) => onChange({ minutes }, "minutes")} />
          </div>
          <p className="limit-note">The panel keeps one, on a random port, and leaves it alone while it works. Keep these ports open on this machine. A new port helps when a port or a server's keys are blocked, not when this machine's whole address is. In a Connect block, it's in the list as Made here</p>
        </>
      )}
      <div className="label flow-next">
        {b.outs.map(([out, label]) => (
          <div className="label" key={out}>
            {label || "Next"}
            <Select
              label={label || "Next"}
              value={flow.edges.find((e) => e.from === node.id && e.out === out)?.to ?? ""}
              options={[{ value: "", name: "Nothing" }, ...flow.nodes.filter((n) => joins(n.id)).map((n) => ({ value: n.id, name: titles[n.id] }))]}
              onChange={(to) => onJoin(out, to)}
            />
          </div>
        ))}
      </div>
      {node.type !== "connected" && (
        <button type="button" className="ghost text-danger flow-more" onClick={onRemove}>
          <Trash2 {...ICON} /> Remove this block
        </button>
      )}
    </aside>
  );
}

/** Every quarter of an hour, and the one in use. */
const times = (now: string) =>
  [...new Set([now, ...Array.from({ length: 96 }, (_, i) => `${String(Math.floor(i / 4)).padStart(2, "0")}:${String((i % 4) * 15).padStart(2, "0")}`)])]
    .sort()
    .map((t) => ({ value: t, name: t }));

function AskFields({ ask, side, onChange, onRemove, ...rest }: PickerProps & { ask: Ask; side: Side | null; onChange: (a: Ask, what?: string) => void; onRemove?: () => void }) {
  const kinds = (Object.keys(ASKS) as AskKind[]).filter((k) => k === ask.test || !side || ASKS[k].side === "both" || ASKS[k].side === side);
  return (
    <div className="flow-ask">
      <div className="flow-ask-head">
        <Select
          label="What to ask"
          value={ask.test}
          options={kinds.map((k) => ({ value: k, name: ASKS[k].name }))}
          onChange={(k) => {
            const next = freshAsk(k as AskKind);
            onChange("servers" in next && "servers" in ask ? { ...next, servers: ask.servers } : next);
          }}
        />
        {onRemove && <button type="button" className="icon-btn" aria-label="Remove this question" title="Remove" onClick={onRemove}><X {...ICON} /></button>}
      </div>
      {ask.test === "answers" && <Chips label="Yes when" value={ask.not ? "none" : "any"} options={["any", "none"]} names={(v) => (v === "any" ? "Any of them answers" : "None of them does")} onChange={(v) => onChange({ ...ask, not: v === "none" })} />}
      {ask.test === "ping" && (
        <>
          <Chips label="Yes when the fastest is" value={ask.op} options={["under", "over"]} names={(v) => (v === "under" ? "Faster than" : "Slower than")} onChange={(op) => onChange({ ...ask, op: op as "under" })} />
          <NumberField label="Ping" unit="ms" min={1} max={10000} value={ask.ms} onChange={(ms) => onChange({ ...ask, ms }, "ms")} />
        </>
      )}
      {ask.test === "unreachable" && (
        <>
          <div className="pair">
            <NumberField label="At least" unit="people" min={1} max={100} value={ask.people} onChange={(people) => onChange({ ...ask, people }, "people")} />
            <NumberField label="In the last" unit="minutes" min={5} max={1440} value={ask.minutes} onChange={(minutes) => onChange({ ...ask, minutes }, "minutes")} />
          </div>
          <p className="limit-note">Their apps say so once they're online. It's a yes when none of the servers below could be reached, by more people than could reach them</p>
        </>
      )}
      {ask.test === "time" && (
        <div className="pair">
          <div className="label">From<Select label="From" value={ask.from} options={times(ask.from)} onChange={(from) => onChange({ ...ask, from })} /></div>
          <div className="label">To<Select label="To" value={ask.to} options={times(ask.to)} onChange={(to) => onChange({ ...ask, to })} /></div>
        </div>
      )}
      {ask.test === "device" && <Chips label="They're on" value={ask.device} options={["phone", "computer"]} names={(v) => (v === "phone" ? "A phone" : "A computer")} onChange={(device) => onChange({ ...ask, device: device as "phone" })} />}
      {ask.test === "data" && (
        <>
          <Chips label="They have" value={ask.op} options={["under", "over"]} names={(v) => (v === "under" ? "Less than" : "More than")} onChange={(op) => onChange({ ...ask, op: op as "under" })} />
          <NumberField label="Data left" unit="GB" min={1} max={99999} value={ask.gb} onChange={(gb) => onChange({ ...ask, gb }, "gb")} />
        </>
      )}
      {"servers" in ask && <ServerList {...rest} value={ask.servers} onChange={(servers) => onChange({ ...ask, servers })} />}
    </div>
  );
}
