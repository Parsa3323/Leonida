import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowRight, ClipboardPaste, FileUp, LogOut, Search as SearchIcon, Server as ServerIcon, Settings2, User as UserIcon, UserPlus, Users, Network, Package, Workflow } from "lucide-react";
import { daysLeft, formatBytes, serversOf, serverKind, type Pack, type Server, type User } from "./api";

const ICON = { size: 16, strokeWidth: 1.5 } as const;

/** What a chosen result asks the panel to do. */
export type Go =
  | { to: "page"; page: "users" | "servers" | "packs" | "automation" | "xray" | "settings" }
  | { to: "user"; id: number }
  | { to: "server"; id: number }
  | { to: "pack"; id: number }
  | { to: "new-user" }
  | { to: "paste-servers" }
  | { to: "file-servers" }
  | { to: "sign-out" };

interface Result {
  key: string;
  group: string;
  title: string;
  sub?: string;
  /** Other words it's found by. */
  words?: string;
  icon: React.ReactNode;
  go: Go;
}

export const isMac = /Mac|iPhone|iPad/.test(navigator.platform);

/** How well `text` matches what was typed: higher is better, 0 is no match. */
function score(query: string, text: string): number {
  const q = query.toLowerCase();
  const t = text.toLowerCase();
  if (!q) return 1;
  if (t === q) return 100;
  if (t.startsWith(q)) return 80 - Math.min(t.length - q.length, 30) / 10;
  if (t.split(/[\s\-_.@]+/).some((w) => w.startsWith(q))) return 60;
  if (t.includes(q)) return 40;
  // Letters in order, like "fkf" for Frankfurt.
  let i = 0;
  for (const ch of t) if (ch === q[i]) i++;
  return i === q.length ? 20 : 0;
}

export default function SearchBox({ users, servers, packs, hosting, onGo, onClose }: { users: User[]; servers: Server[]; packs: Pack[]; hosting: boolean; onGo: (g: Go) => void; onClose: () => void }) {
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const list = useRef<HTMLUListElement>(null);

  const all = useMemo<Result[]>(() => {
    const out: Result[] = [
      { key: "p-users", group: "Go to", title: "Users", icon: <Users {...ICON} />, go: { to: "page", page: "users" } },
      { key: "p-packs", group: "Go to", title: "Packs", words: "bundle group servers", icon: <Package {...ICON} />, go: { to: "page", page: "packs" } },
      { key: "p-servers", group: "Go to", title: "Servers", icon: <ServerIcon {...ICON} />, go: { to: "page", page: "servers" } },
      { key: "p-automation", group: "Go to", title: "Automation", words: "smart server flow blocks", icon: <Workflow {...ICON} />, go: { to: "page", page: "automation" } },
      ...(hosting ? [{ key: "p-xray", group: "Go to", title: "Xray", words: "inbound reality vless vmess trojan own", icon: <Network {...ICON} />, go: { to: "page" as const, page: "xray" as const } }] : []),
      { key: "p-settings", group: "Go to", title: "Settings", words: "name address limit counting password critical updates install warn ignore notifications", icon: <Settings2 {...ICON} />, go: { to: "page", page: "settings" } },
      { key: "a-user", group: "Actions", title: "Add user", words: "new account person", icon: <UserPlus {...ICON} />, go: { to: "new-user" } },
      { key: "a-paste", group: "Actions", title: "Paste servers", words: "add links vless vmess trojan wireguard ovpn", icon: <ClipboardPaste {...ICON} />, go: { to: "paste-servers" } },
      { key: "a-file", group: "Actions", title: "Add servers from a file", words: "upload ovpn conf wireguard", icon: <FileUp {...ICON} />, go: { to: "file-servers" } },
      { key: "a-out", group: "Actions", title: "Sign out", words: "log out leave", icon: <LogOut {...ICON} />, go: { to: "sign-out" } },
    ];
    for (const u of users) {
      const left = daysLeft(u.expire);
      const state = !u.enabled ? "Turned off" : left === null ? "" : left <= 0 ? "Ended" : `${left} days left`;
      const used = u.data_limit ? `${formatBytes(u.used)} of ${formatBytes(u.data_limit)}` : "";
      out.push({
        key: `u-${u.id}`,
        group: "Users",
        title: u.username,
        sub: [u.note, used, state].filter(Boolean).join(" · "),
        words: `${u.role === "admin" ? "admin " : ""}${u.note} ${servers.filter((s) => serversOf(u, packs).has(s.id)).map((s) => s.name).join(" ")} ${packs.filter((p) => u.packs.includes(p.id)).map((p) => p.name).join(" ")}`,
        icon: <UserIcon {...ICON} />,
        go: { to: "user", id: u.id },
      });
    }
    for (const p of packs) {
      out.push({
        key: `k-${p.id}`,
        group: "Packs",
        title: p.name,
        sub: `${p.servers.length === 1 ? "1 server" : `${p.servers.length} servers`} · ${p.users.length === 1 ? "1 user" : `${p.users.length} users`}`,
        words: "pack",
        icon: <Package {...ICON} />,
        go: { to: "pack", id: p.id },
      });
    }
    for (const s of servers) {
      out.push({
        key: `s-${s.id}`,
        group: s.smart ? "Automation" : "Servers",
        title: s.name,
        sub: `${serverKind(s)} · ${s.users === 1 ? "1 user" : `${s.users} users`}`,
        words: serverKind(s),
        icon: <ServerIcon {...ICON} />,
        go: { to: "server", id: s.id },
      });
    }
    return out;
  }, [users, servers, packs]);

  const shown = useMemo(() => {
    const q = query.trim();
    if (!q) return all.filter((r) => r.group === "Go to" || r.group === "Actions");
    return all
      .map((r) => ({ r, s: Math.max(score(q, r.title), score(q, r.words ?? "") * 0.6, score(q, r.sub ?? "") * 0.5) }))
      .filter((x) => x.s > 0)
      .sort((a, b) => b.s - a.s)
      .slice(0, 12)
      .map((x) => x.r);
  }, [all, query]);

  useEffect(() => {
    setAt(0);
  }, [query]);
  useEffect(() => {
    list.current?.querySelector(`[data-i="${at}"]`)?.scrollIntoView({ block: "nearest" });
  }, [at]);

  // The rest of the best match's name, shown faintly after what's typed.
  const best = shown[0];
  const rest = query && best && best.title.toLowerCase().startsWith(query.toLowerCase()) ? best.title.slice(query.length) : "";

  const run = (r: Result | undefined) => {
    if (!r) return;
    onClose();
    onGo(r.go);
  };

  const onKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = shown.length;
      if (n) setAt((i) => (i + (e.key === "ArrowDown" ? 1 : -1) + n) % n);
    } else if (e.key === "Enter") {
      e.preventDefault();
      run(shown[at]);
    } else if ((e.key === "Tab" || (e.key === "ArrowRight" && e.currentTarget.selectionStart === query.length)) && rest) {
      e.preventDefault();
      setQuery(best.title);
    } else if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    }
  };

  // Results in their groups, numbered in the order they're shown.
  const groups: { name: string; rows: { r: Result; i: number }[] }[] = [];
  shown.forEach((r, i) => {
    const g = query.trim() ? (i === 0 ? "Best match" : r.group) : r.group;
    const last = groups[groups.length - 1];
    if (last?.name === g) last.rows.push({ r, i });
    else groups.push({ name: g, rows: [{ r, i }] });
  });

  return (
    <div className="backdrop search-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="search-box" role="dialog" aria-modal="true" aria-label="Search">
        <div className="search-input">
          <SearchIcon {...ICON} />
          <span className="search-field">
            <span className="search-ghost" aria-hidden="true">
              <span>{query}</span>
              {rest}
            </span>
            <input
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={onKey}
              placeholder="Search users, servers and actions"
              spellCheck={false}
              autoComplete="off"
              role="combobox"
              aria-expanded="true"
              aria-controls="search-results"
              aria-activedescendant={shown[at] ? `search-${shown[at].key}` : undefined}
            />
          </span>
          {rest && <kbd className="key">Tab</kbd>}
        </div>
        <ul className="search-results" id="search-results" role="listbox" ref={list}>
          {groups.map((g) => (
            <li key={`${g.name}-${g.rows[0].i}`} role="presentation">
              <span className="search-group">{g.name}</span>
              <ul role="presentation">
                {g.rows.map(({ r, i }) => (
                  <li key={r.key} role="presentation">
                    <button
                      id={`search-${r.key}`}
                      data-i={i}
                      role="option"
                      aria-selected={i === at}
                      className={`item ${i === at ? "selected" : ""}`}
                      onMouseMove={() => setAt(i)}
                      onClick={() => run(r)}
                      tabIndex={-1}
                    >
                      {r.icon}
                      <span className="item-name">
                        <bdi>{r.title}</bdi>
                        {r.sub && <small>{r.sub}</small>}
                      </span>
                      {i === at && <ArrowRight {...ICON} className="search-enter" />}
                    </button>
                  </li>
                ))}
              </ul>
            </li>
          ))}
          {shown.length === 0 && <li className="search-none">Nothing matches “{query.trim()}”</li>}
        </ul>
        <footer className="search-foot">
          <span><kbd className="key">↑</kbd><kbd className="key">↓</kbd> Move</span>
          <span><kbd className="key">Enter</kbd> Open</span>
          <span><kbd className="key">Tab</kbd> Complete</span>
          <span><kbd className="key">Esc</kbd> Close</span>
        </footer>
      </div>
    </div>
  );
}
