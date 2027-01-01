import { memo, startTransition, useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { brief } from "./brief";
import { useModel } from "./model";
import { LeoStardust } from "./Leo";
import { step, press as pickUp } from "./haptics";
import { AppWindow, ChevronRight, FolderOpen, GraduationCap, ListOrdered, Plus, ShieldCheck, Split, X, type LucideIcon } from "lucide-react";
import { api, type AppRule, type Settings as Values, type TunnelMode } from "./api";
import { Lines, Num, Pick, Switch, Text } from "./fields";
import { askDevices, DevicesPage } from "./Devices";
import type { Platform } from "./TitleBar";
import AppSheet from "./AppSheet";

const MODES: { mode: TunnelMode; name: string; about: string }[] = [
  { mode: "proxy", name: "Browsers", about: "And other apps that use the system proxy" },
  { mode: "all", name: "All apps", about: "Everything on this computer" },
  { mode: "only", name: "Only some apps", about: "Everything else connects without the tunnel" },
  { mode: "except", name: "All but some apps", about: "The ones you choose connect without the tunnel" },
];

const TABS = ["Tunnel", "General", "Leo", "Devices", "Proxy", "Sites", "V2Ray", "OpenVPN", "WireGuard"] as const;
type Tab = (typeof TABS)[number];

const isIp = (s: string) => /^(\d{1,3}\.){3}\d{1,3}$/.test(s) && s.split(".").every((n) => Number(n) < 256);
const isRange = (v: string) => (/^\d+(-\d+)?$/.test(v) ? null : "A number or a range, like 10-20");
const ipList = (v: string) => v.split(/[\s,]+/).filter(Boolean);

/** The apps found last time, shown at once while they're looked up again. */
let lastApps: AppRule[] | null = null;

/** An app to pick. Phones have hundreds, so only the ones that change draw again. */
const PickRow = memo(function PickRow({ app, pick }: { app: AppRule; pick: (app: AppRule) => void }) {
  return (
    <li className="pick-row">
      <button className="item" onClick={() => pick(app)}>
        <AppIcon app={app} />
        <bdi className="item-name">{app.name}</bdi>
        <Plus size={16} strokeWidth={1.5} className="add" />
      </button>
    </li>
  );
});

export function AppIcon({ app }: { app: AppRule }) {
  return (
    <span className="app-icon">
      {app.icon ? (
        <img src={`data:image/png;base64,${app.icon}`} width="20" height="20" alt="" decoding="async" />
      ) : (
        <AppWindow size={16} strokeWidth={1.5} />
      )}
    </span>
  );
}

/** Phones: the chosen apps on one line, which opens all of them. */
function AppsRow({ apps, onOpen }: { apps: AppRule[]; onOpen: () => void }) {
  const names = apps.map((a) => a.name);
  return (
    <button className="item apps-open" onClick={onOpen}>
      {apps.length > 0 ? (
        <span className="app-stack">
          {apps.slice(0, apps.length > 4 ? 3 : 4).map((a) => <AppIcon key={a.id} app={a} />)}
          {apps.length > 4 && <span className="app-icon more">+{apps.length - 3}</span>}
        </span>
      ) : (
        <span className="app-icon"><Plus size={18} strokeWidth={1.5} /></span>
      )}
      <span className="apps-text">
        {apps.length > 0 ? `${apps.length} ${apps.length === 1 ? "app" : "apps"}` : "Choose apps"}
        <small><bdi>{names.length ? names.join(", ") : "None yet"}</bdi></small>
      </span>
      <ChevronRight size={18} strokeWidth={1.5} />
    </button>
  );
}

interface Page {
  values: Values;
  platform: Platform;
  /** For the next connect. */
  set: (part: Partial<Values>) => void;
  /** Right away. */
  setNow: (part: Partial<Values>) => void;
}

function Group({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="group">
      <div className="group-head">
        <h2>{title}</h2>
      </div>
      {children}
    </section>
  );
}

function TunnelPage({ values: saved, platform, set, setNow }: Page) {
  const phone = platform === "android";
  // A phone has no system proxy for browsers alone: everything goes
  // through Android's VPN unless some apps are picked.
  const values = phone && saved.mode === "proxy" ? { ...saved, mode: "all" as TunnelMode } : saved;
  const modes = phone
    ? MODES.filter((m) => m.mode !== "proxy").map((m) => (m.mode === "all" ? { ...m, about: "Everything on this phone" } : m))
    : MODES;
  const [adding, setAdding] = useState(false);
  const [installed, setInstalled] = useState<AppRule[] | null>(lastApps);
  const [search, setSearch] = useState("");
  // Typing stays smooth while a long list catches up.
  const typed = useDeferredValue(search);
  const file = useRef<HTMLInputElement>(null);
  const chooses = values.mode === "only" || values.mode === "except";
  const ranged = values.ranges_mode !== "" && values.ranges.length > 0;
  /** Nothing is meant to go around the tunnel, so everything that does can be blocked. */
  const blockable = !chooses && !ranged && (phone || (values.mode === "all" && !values.ovpn_routes));

  // Takes a moment, so start before it's asked for: on a phone as soon as
  // this page opens.
  const looked = useRef(false);
  useEffect(() => {
    if (looked.current || !(chooses || phone)) return;
    looked.current = true;
    api.listApps().then(
      (list) => {
        lastApps = list;
        setInstalled(list);
      },
      () => setInstalled((now) => now ?? []),
    );
  }, [chooses]);

  // Newer and sharper than the icon saved with the choice.
  const icons = useMemo(() => new Map(installed?.filter((a) => a.icon).map((a) => [a.id, a])), [installed]);
  const chosen = new Set(values.apps.map((a) => a.id));
  const add = (apps: AppRule[]) => set({ apps: [...values.apps, ...apps.filter((a) => !chosen.has(a.id))] });
  const addNow = useRef(add);
  addNow.current = add;
  const pick = useCallback((a: AppRule) => addNow.current([a]), []);
  const query = typed.trim().toLowerCase();
  const found = (a: AppRule) => `${a.name} ${a.id}`.toLowerCase().includes(query);
  const matches = installed?.filter((a) => !chosen.has(a.id) && found(a));
  const added = query ? values.apps.find(found) : undefined;

  return (
    <>
      <section className="group">
        <div className="group-head">
          <h2 id="tunnel-title">What goes through the tunnel</h2>
        </div>
        <div className="list" role="radiogroup" aria-labelledby="tunnel-title">
          {modes.map(({ mode, name, about }) => (
            <label className={`item choice ${values.mode === mode ? "selected" : ""}`} key={mode}>
              <input type="radio" name="mode" checked={values.mode === mode} onChange={() => set({ mode })} />
              <span className="choice-text">
                {name}
                <small>{about}</small>
              </span>
            </label>
          ))}
        </div>
        {!phone && values.mode !== "proxy" && <p className="hint">Needs admin permission, once each time you open Leonida</p>}
        {platform === "macos" && values.mode !== "all" && (
          <p className="hint">On a Mac, OpenVPN profiles decide this themselves unless you choose all apps</p>
        )}
        {!phone && values.ovpn_routes && <p className="hint">OpenVPN profiles decide this themselves, as set in the OpenVPN tab</p>}
      </section>

      {chooses && (
        <section className="group">
          <div className="group-head">
            <div className="group-name">
              <h2>{values.mode === "only" ? "Tunneled apps" : "Apps outside the tunnel"}</h2>
            </div>
            {!phone && (
              <button className={`ghost ${adding ? "active" : ""}`} aria-expanded={adding} onClick={() => setAdding((v) => !v)}>
                {adding ? (
                  "Done"
                ) : (
                  <>
                    <Plus size={16} strokeWidth={1.5} /> Add
                  </>
                )}
              </button>
            )}
          </div>
          {phone ? (
            <AppsRow apps={values.apps.map((a) => icons.get(a.id) ?? a)} onOpen={() => setAdding(true)} />
          ) : values.apps.length > 0 ? (
            <ul className="list">
              {values.apps.map((a) => (
                <li className="item app-row" key={a.id}>
                  <AppIcon app={icons.get(a.id) ?? a} />
                  <bdi className="item-name">{a.name}</bdi>
                  <button
                    className="icon-btn"
                    aria-label={`Remove ${a.name}`}
                    onClick={() => set({ apps: values.apps.filter((x) => x.id !== a.id) })}
                  >
                    <X size={16} strokeWidth={1.5} />
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            !adding && <p className="hint">No apps yet</p>
          )}
          {phone && adding && (
            <AppSheet
              title={values.mode === "only" ? "Tunneled apps" : "Apps outside the tunnel"}
              chosen={values.apps}
              installed={installed}
              onChange={(apps) => set({ apps })}
              onClose={() => setAdding(false)}
            />
          )}
          {!phone && adding && (
            <div className="picker">
              <div className="picker-head">
                <input
                  className="field"
                  placeholder="Search"
                  aria-label="Search apps"
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  spellCheck={false}
                  autoFocus
                />
                {platform !== "macos" && (
                  <button className="ghost" onClick={() => file.current?.click()}>
                    <FolderOpen size={16} strokeWidth={1.5} /> Browse
                  </button>
                )}
                <input
                  ref={file}
                  type="file"
                  accept={platform === "windows" ? ".exe" : undefined}
                  multiple
                  hidden
                  onChange={(e) => {
                    // Apps are recognized by file name, so that's all we need.
                    const names = Array.from(e.target.files ?? []).map((f) => f.name.replace(/\.exe$/i, ""));
                    e.target.value = "";
                    add(names.map((n) => ({ id: n, name: n, icon: null })));
                  }}
                />
              </div>
              <ul className="list picker-list" aria-busy={!matches}>
                {matches
                  ? matches.map((a) => <PickRow key={a.id} app={a} pick={pick} />)
                  : [0, 1, 2, 3].map((i) => (
                      <li className="item" key={i}>
                        <span className="ping skeleton" />
                      </li>
                    ))}
                {matches?.length === 0 && (
                  <li className="hint">
                    {added ? `${added.name} is already in the list` : "No apps found"}
                  </li>
                )}
              </ul>
            </div>
          )}
        </section>
      )}

      <Group title="IP ranges">
        <Pick
          name="Use the VPN for"
          value={values.ranges_mode}
          options={[
            ["", "All addresses"],
            ["only", "Only these"],
            ["except", "All but these"],
          ]}
          onChange={(ranges_mode) => (values.ranges.length ? set : setNow)({ ranges_mode })}
        />
        {values.ranges_mode && (
          <Lines
            name="Addresses"
            about="One range or address on each line"
            value={values.ranges}
            placeholder={"10.0.0.0/8\n10.0.0.1-10.0.0.50"}
            onChange={(ranges) => set({ ranges })}
          />
        )}
      </Group>
      <Group title="Without the VPN">
        <Switch
          name="Block connections without the VPN"
          about={
            blockable
              ? "From connecting until you disconnect, nothing gets out around the VPN, even while it drops or changes servers"
              : phone || values.mode === "all"
                ? "Only when everything goes through the tunnel"
                : "Only with All apps"
          }
          value={values.block_outside && blockable}
          disabled={!blockable}
          onChange={(block_outside) => (phone || !block_outside ? setNow : set)({ block_outside })}
        />
      </Group>
      <Group title="Faster internet">
        <Switch
          name={phone ? "Use Wi-Fi and mobile data together" : "Use two networks together"}
          about={
            phone
              ? "Faster downloads. Uses your mobile data"
              : "Faster downloads with Wi-Fi and a cable or phone"
          }
          value={values.both}
          onChange={(both) => setNow({ both })}
        />
        {values.both && <Together phone={phone} />}
      </Group>
      <Group title="While connected">
        <Switch
          name="Change apps without reconnecting"
          about={phone ? "Your choice above applies right away" : "Your choice above and the system proxy apply right away"}
          value={values.live_changes}
          onChange={(live_changes) => (live_changes ? set : setNow)({ live_changes })}
        />
        {values.live_changes && (
          <p className="hint">
            {phone
              ? "Apps may reload what they're doing for a moment"
              : platform === "macos"
                ? "Going from browsers to apps asks for admin permission. OpenVPN profiles still reconnect"
                : "Going from browsers to apps asks for admin permission"}
          </p>
        )}
      </Group>
      <Group title="Names and packets">
        <Text
          name="DNS servers"
          about="Where the tunnel looks names up"
          value={values.dns.join(", ")}
          wide
          check={(v) => (ipList(v).length && ipList(v).every(isIp) ? null : "IP addresses, like 1.1.1.1")}
          onChange={(v) => set({ dns: ipList(v) })}
        />
        <Num
          name="Largest packet"
          about="Lower it if some sites never load"
          value={values.mtu}
          min={576}
          max={9000}
          unit="bytes"
          onChange={(mtu) => set({ mtu })}
        />
      </Group>
      {phone && <HotspotGroup values={saved} set={set} />}
    </>
  );
}

/**
 * Android doesn't send a hotspot's traffic through a VPN app, so the phone
 * shares its connection as a proxy instead, which the computer points at.
 */
function HotspotGroup({ values, set }: Pick<Page, "values" | "set">) {
  const [address, setAddress] = useState<string | null>(null);
  useEffect(() => {
    if (!values.share) return;
    const look = () => {
      if (document.visibilityState === "visible") api.hotspotAddress().then(setAddress, () => setAddress(null));
    };
    look();
    const t = window.setInterval(look, 3000);
    return () => clearInterval(t);
  }, [values.share]);
  return (
    <Group title="Hotspot">
      <Switch
        name="Share over the hotspot"
        about="Devices on your hotspot can use Leonida's connection"
        value={values.share}
        onChange={(share) => {
            if (share) void api.nearDevices("ask").catch(() => {});
            set({ share });
          }}
      />
      {values.share && (
        <>
          <p className="hint">
            {address
              ? `A computer with Leonida finds this phone by itself, under Profiles. On other devices, set the proxy to ${address}, port ${values.share_port}, as HTTP or SOCKS`
              : "Turn on the hotspot, and the address to use shows here. A computer with Leonida finds this phone by itself, under Profiles"}
          </p>
          <Num name="Port" about="HTTP and SOCKS" value={values.share_port} min={1024} max={65535} onChange={(share_port) => set({ share_port })} />
          <Text name="Username" value={values.share_user} onChange={(share_user) => set({ share_user })} />
          <Text name="Password" value={values.share_password} secret onChange={(share_password) => set({ share_password })} />
          {!values.share_user && <p className="hint">Without a username, anyone on your hotspot can use it</p>}
        </>
      )}
    </Group>
  );
}

function GeneralPage({ values, platform, set, setNow, onReset }: Page & { onReset: () => void }) {
  const phone = platform === "android";
  const early = (
    <Switch
      name="Early releases"
      about="New versions before everyone else. They can have bugs"
      value={values.early}
      onChange={(early) => setNow({ early })}
    />
  );
  return (
    <>
      <Group title="Start">
        {!phone && <Switch name="Start with the computer" about="In the tray" value={values.launch} onChange={(launch) => setNow({ launch })} />}
        <Switch
          name="Connect on start"
          about="To the server you used last"
          value={values.auto_connect}
          onChange={(auto_connect) => setNow({ auto_connect })}
        />
        <Switch
          name="Reconnect"
          about="When the connection drops"
          value={values.reconnect}
          onChange={(reconnect) => setNow({ reconnect })}
        />
        <Switch
          name="Check the server"
          about="After connecting, loads a tiny page from Cloudflare or Google through it, and tells you if nothing gets through"
          value={values.check_server}
          onChange={(check_server) => setNow({ check_server })}
        />
      </Group>
      {phone && (
        <Group title="Battery">
          <Switch
            name="Save battery"
            about="Leonida uses less when the battery is low. When it's nearly empty, it disconnects, closes and tells you"
            value={values.battery_saver}
            onChange={(battery_saver) => setNow({ battery_saver })}
          />
        </Group>
      )}
      {!phone && (
        <Group title="Window and updates">
        <Pick
          name="Closing the window"
          value={values.on_close}
          options={[
            ["tray", "Keeps Leonida in the tray"],
            ["quit", "Quits Leonida"],
          ]}
          onChange={(on_close) => setNow({ on_close })}
        />
        <Switch
          name="Update automatically"
          about="Leonida, xray and OpenVPN. Critical updates of Leonida always install"
          value={values.auto_update}
          onChange={(auto_update) => setNow({ auto_update })}
        />
        {early}
        </Group>
      )}
      {phone && <Group title="Updates">{early}</Group>}
      <Group title="Subscriptions and tests">
        <Pick
          name="Refresh subscriptions"
          about="Also when their panel asks for it"
          value={values.refresh_hours}
          options={[
            [0, "On start"],
            [1, "Every hour"],
            [6, "Every 6 hours"],
            [12, "Every 12 hours"],
            [24, "Every day"],
          ]}
          onChange={(refresh_hours) => setNow({ refresh_hours })}
        />
        <Pick
          name="Information entries"
          about="Lines like what's left, sent as servers"
          value={values.info_entries}
          options={[
            ["notes", "Under the name"],
            ["servers", "As servers"],
            ["hidden", "Hidden"],
          ]}
          onChange={(info_entries) => setNow({ info_entries })}
        />
        <Text
          name="User agent"
          about="What providers see when you refresh"
          value={values.user_agent}
          placeholder="Leonida"
          check={(v) => (/^[\x20-\x7e]*$/.test(v) ? null : "Plain letters, numbers and signs")}
          onChange={(user_agent) => setNow({ user_agent })}
        />
        <Num
          name="Give up a test after"
          value={values.ping_secs}
          min={1}
          max={30}
          unit="seconds"
          onChange={(ping_secs) => setNow({ ping_secs })}
        />
        <Switch
          name="Sort by ping"
          about="After a test, the fastest servers come first"
          value={values.sort_by_ping}
          onChange={(sort_by_ping) => setNow({ sort_by_ping })}
        />
      </Group>
      <Group title="Problems">
        <Pick
          name="V2Ray log"
          value={values.log_level}
          options={[
            ["none", "Off"],
            ["error", "Errors"],
            ["warning", "Warnings"],
            ["info", "Detailed"],
            ["debug", "Everything"],
          ]}
          onChange={(log_level) => set({ log_level })}
        />
        {!phone && (
        <Pick
          name="OpenVPN log"
          value={values.ovpn_verb}
          options={[
            [3, "Normal"],
            [4, "Detailed"],
            [6, "Everything"],
          ]}
          onChange={(ovpn_verb) => set({ ovpn_verb })}
        />
        )}
        <div className="setting-actions">
          {platform !== "android" && (
            <button className="ghost" onClick={() => void api.openLogs()}>
              Open logs
            </button>
          )}
          <button className="ghost" onClick={onReset}>
            Reset settings
          </button>
        </div>
      </Group>
    </>
  );
}

/** What Leonida's own model does. */
function LeoPage({ values, platform, set, setNow, onStopTraining }: Page & { onStopTraining: () => void }) {
  const phone = platform === "android";
  const leo = useLeo(phone);
  const model = useModel();
  const here = !!model?.here;
  const sorts = values.sort_by_ping && values.sort_smart;
  return (
    <div className="leo-page">
      <LeoStardust name={model?.name ?? "Leo-v1.5"} />
      <LeoCard icon={ListOrdered} lit={here && sorts}>
        <Switch
          name="Advanced server sorting"
          about={leo("Puts the servers that work best for you first", values.sort_by_ping ? null : "Sort by ping in General", values.sort_smart)}
          value={values.sort_smart}
          disabled={!here || !values.sort_by_ping}
          onChange={(sort_smart) => setNow({ sort_smart })}
        />
      </LeoCard>
      <LeoCard icon={Split} lit={here && values.both && values.both_smart}>
        <Switch
          name="Smart network mixing"
          about={leo(
            phone ? "Picks Wi-Fi or mobile data, whichever is faster" : "Picks whichever network is faster",
            values.both ? null : phone ? "Wi-Fi and mobile data together in Tunnel" : "two networks together in Tunnel",
            values.both_smart,
          )}
          value={values.both_smart}
          disabled={!here || !values.both}
          onChange={(both_smart) => setNow({ both_smart })}
        />
      </LeoCard>
      <LeoCard icon={ShieldCheck} lit={here && values.security !== "off"}>
        <Pick
          name="Advanced security"
          about={leo(
            {
              off: "Tests how safe each server is after connecting",
              low: "Only warns about really dangerous servers",
              medium: "Warns at 6 out of 10 or less",
              max: "Warns about any problem, or says Secure",
            }[values.security],
            null,
            values.security !== "off",
          )}
          value={values.security}
          disabled={!here}
          options={[
            ["off", "Off"],
            ["low", "Low"],
            ["medium", "Medium"],
            ["max", "Max"],
          ]}
          // Turning it on takes the next connect, and the rest works right away.
          onChange={(security) => (values.security === "off" ? set : setNow)({ security })}
        />
      </LeoCard>
      <LeoCard icon={GraduationCap} lit={here && sorts && values.train_ai}>
        <Switch
          name="Help train AI"
          about={
            values.sort_by_ping && values.sort_smart
              ? "Once a day, sends how servers did and which you picked. Never names, addresses or sites"
              : "Turn on Advanced server sorting first"
          }
          value={values.train_ai}
          asks
          disabled={!here || !values.sort_by_ping || !values.sort_smart}
          onChange={(train_ai) => (train_ai ? setNow({ train_ai }) : onStopTraining())}
        />
      </LeoCard>
    </div>
  );
}

/** One thing the model does, its icon shining while it's on. */
function LeoCard({ icon: Icon, lit, children }: { icon: LucideIcon; lit: boolean; children: React.ReactNode }) {
  return <section className={`leo-card ${lit ? "lit" : ""}`}><span className="leo-icon" aria-hidden="true"><Icon size={24} strokeWidth={1.5} /></span>{children}</section>;
}

function ProxyPage({ values, set }: Page) {
  return (
    <>
      <Group title="System proxy">
        <Switch
          name="Set it when connecting"
          about="Browsers follow it when only they are tunneled"
          value={values.system_proxy}
          onChange={(system_proxy) => set({ system_proxy })}
        />
        <Lines
          name="Addresses that skip it"
          value={values.bypass}
          placeholder="example.com"
          onChange={(bypass) => set({ bypass })}
        />
      </Group>
      <Group title="On this computer">
        <Num name="SOCKS port" value={values.socks_port} min={1} max={65535} onChange={(socks_port) => set({ socks_port })} />
        <Num name="HTTP port" value={values.http_port} min={1} max={65535} onChange={(http_port) => set({ http_port })} />
        <Switch name="UDP" about="For calls and games in apps set to use SOCKS" value={values.udp} onChange={(udp) => set({ udp })} />
      </Group>
      <Group title="On your network">
        <Switch
          name="Share the connection"
          about="Other devices can use this computer as their proxy"
          value={values.share}
          onChange={(share) => {
            if (share) void api.nearDevices("ask").catch(() => {});
            set({ share });
          }}
        />
        {values.share && (
          <>
            <Num name="Port" about="SOCKS and HTTP" value={values.share_port} min={1} max={65535} onChange={(share_port) => set({ share_port })} />
            <Text name="Username" value={values.share_user} onChange={(share_user) => set({ share_user })} />
            <Text name="Password" value={values.share_password} secret onChange={(share_password) => set({ share_password })} />
            {!values.share_user && <p className="hint">Without a username, anyone on your network can use it</p>}
          </>
        )}
      </Group>
    </>
  );
}

function SitesPage({ values, set }: Page) {
  const about = "One site or address on each line";
  return (
    <>
      <Group title="Outside the tunnel">
        <Switch
          name="Local network"
          about="Printers, routers and other devices near you"
          value={values.lan_direct}
          onChange={(lan_direct) => set({ lan_direct })}
        />
        <Pick
          name="Sites in"
          value={values.country}
          options={[
            ["", "No country"],
            ["ir", "Iran"],
            ["cn", "China"],
            ["ru", "Russia"],
          ]}
          onChange={(country) => set({ country })}
        />
        <Lines name="These too" about={about} value={values.direct} placeholder="example.com" onChange={(direct) => set({ direct })} />
      </Group>
      <Group title="Always in the tunnel">
        <Lines name="Sites" about={about} value={values.tunneled} placeholder="example.com" onChange={(tunneled) => set({ tunneled })} />
      </Group>
      <Group title="Blocked">
        <Switch name="Ads" value={values.block_ads} onChange={(block_ads) => set({ block_ads })} />
        <Switch
          name="QUIC"
          about="Browsers use TCP, which some servers carry better"
          value={values.block_quic}
          onChange={(block_quic) => set({ block_quic })}
        />
        <Switch name="BitTorrent" value={values.block_bittorrent} onChange={(block_bittorrent) => set({ block_bittorrent })} />
        <Lines name="Sites" about={about} value={values.blocked} placeholder="example.com" onChange={(blocked) => set({ blocked })} />
        <p className="hint">OpenVPN skips the rules on this page when it tunnels all apps</p>
      </Group>
    </>
  );
}

function V2RayPage({ values, set }: Page) {
  return (
    <>
      <Group title="Getting past filters">
        <Switch
          name="Split the first packets"
          about="Some filters can't read them then"
          value={values.fragment}
          onChange={(fragment) => set({ fragment })}
        />
        {values.fragment && (
          <>
            <Text
              name="Packets to split"
              about="tlshello, or a range"
              value={values.fragment_packets}
              check={(v) => (v === "tlshello" ? null : isRange(v))}
              onChange={(fragment_packets) => set({ fragment_packets })}
            />
            <Text name="Size of a piece" about="Bytes" value={values.fragment_length} check={isRange} onChange={(fragment_length) => set({ fragment_length })} />
            <Text name="Wait between pieces" about="Milliseconds" value={values.fragment_delay} check={isRange} onChange={(fragment_delay) => set({ fragment_delay })} />
          </>
        )}
        <Switch
          name="Send noise first"
          about="Meaningless data before the real, for Hysteria and mKCP"
          value={values.noise}
          onChange={(noise) => set({ noise })}
        />
        {values.noise && (
          <>
            <Text name="Size of the noise" about="Bytes" value={values.noise_length} check={isRange} onChange={(noise_length) => set({ noise_length })} />
            <Text name="Wait after it" about="Milliseconds" value={values.noise_delay} check={isRange} onChange={(noise_delay) => set({ noise_delay })} />
          </>
        )}
        <Pick
          name="Look like"
          about="The browser that servers and filters see"
          value={values.fingerprint}
          options={[
            ["", "As in the link"],
            ["chrome", "Chrome"],
            ["firefox", "Firefox"],
            ["safari", "Safari"],
            ["edge", "Edge"],
            ["ios", "iPhone"],
            ["android", "Android"],
            ["random", "Any browser"],
          ]}
          onChange={(fingerprint) => set({ fingerprint })}
        />
      </Group>
      <Group title="Connections">
        <Switch
          name="Share one connection"
          about="Faster to open sites, but not every server can"
          value={values.mux}
          onChange={(mux) => set({ mux })}
        />
        {values.mux && (
          <Num name="Shared by" value={values.mux_streams} min={1} max={128} unit="requests" onChange={(mux_streams) => set({ mux_streams })} />
        )}
        {values.mux && (
          <Pick
            name="QUIC"
            about="What browsers use for video and calls"
            value={values.mux_quic}
            options={[
              ["reject", "Turn off"],
              ["allow", "Share too"],
              ["skip", "Keep apart"],
            ]}
            onChange={(mux_quic) => set({ mux_quic })}
          />
        )}
        <p className="hint">What a server or its panel sets itself comes before all of this</p>
      </Group>
      <Group title="Site rules">
        <Switch name="Read site names from traffic" about="Rules for sites need this" value={values.sniff} onChange={(sniff) => set({ sniff })} />
        <Pick
          name="Recognize sites by"
          value={values.domain_strategy}
          options={[
            ["AsIs", "Name"],
            ["IPIfNonMatch", "Name, then address"],
            ["IPOnDemand", "Name and address"],
          ]}
          onChange={(domain_strategy) => set({ domain_strategy })}
        />
      </Group>
    </>
  );
}

function OpenVpnPage({ values, platform, set }: Page) {
  return (
    <>
      <Group title="Connection">
        <Switch
          name="Let profiles choose what to tunnel"
          about="Instead of your choice in the Tunnel tab"
          value={values.ovpn_routes}
          onChange={(ovpn_routes) => set({ ovpn_routes })}
        />
        <Pick
          name="Protocol"
          value={values.ovpn_protocol}
          options={[
            ["", "As in the profile"],
            ["udp", "Only UDP"],
            ["tcp", "Only TCP"],
          ]}
          onChange={(ovpn_protocol) => set({ ovpn_protocol })}
        />
        <Num
          name="Give up connecting after"
          value={values.ovpn_timeout}
          min={10}
          max={600}
          unit="seconds"
          onChange={(ovpn_timeout) => set({ ovpn_timeout })}
        />
        <Text
          name="Connect through a proxy"
          value={values.ovpn_proxy}
          placeholder="socks5://127.0.0.1:1080"
          wide
          check={(v) => (!v || /^(http|socks5?):\/\/[^\s/:]+:\d+$/.test(v) ? null : "Like socks5://127.0.0.1:1080 or http://127.0.0.1:8080")}
          onChange={(ovpn_proxy) => set({ ovpn_proxy })}
        />
      </Group>
      <Group title="Names and addresses">
        <Switch
          name="Use your DNS servers"
          about="Instead of the ones the VPN server sends"
          value={values.ovpn_dns}
          onChange={(ovpn_dns) => set({ ovpn_dns })}
        />
        {platform === "windows" && (
          <Switch
            name="Block other DNS"
            about="With all apps tunneled, names are only looked up inside the tunnel"
            value={values.ovpn_only_dns}
            onChange={(ovpn_only_dns) => set({ ovpn_only_dns })}
          />
        )}
        <Switch name="IPv6" value={values.ovpn_ipv6} onChange={(ovpn_ipv6) => set({ ovpn_ipv6 })} />
      </Group>
      <Group title="Security">
        <Pick
          name="Oldest TLS version"
          value={values.ovpn_tls}
          options={[
            ["", "As in the profile"],
            ["1.0", "1.0"],
            ["1.2", "1.2"],
            ["1.3", "1.3"],
          ]}
          onChange={(ovpn_tls) => set({ ovpn_tls })}
        />
        <Num name="New keys every" value={values.ovpn_renew} min={60} max={86400} auto unit="seconds" onChange={(ovpn_renew) => set({ ovpn_renew })} />
        <Switch
          name="Old ciphers"
          about="Less secure, for old servers"
          value={values.ovpn_old_ciphers}
          onChange={(ovpn_old_ciphers) => set({ ovpn_old_ciphers })}
        />
        <Switch
          name="Old certificates"
          about="Less secure, for old servers"
          value={values.ovpn_old_certs}
          onChange={(ovpn_old_certs) => set({ ovpn_old_certs })}
        />
        <Pick
          name="Compression"
          about="Less secure when on"
          value={values.ovpn_compress}
          options={[
            ["", "As in the profile"],
            ["no", "Off"],
            ["asym", "Only incoming"],
            ["yes", "On"],
          ]}
          onChange={(ovpn_compress) => set({ ovpn_compress })}
        />
      </Group>
      <Group title="Speed and stability">
        {/* Phones have no OpenVPN driver of their own. */}
        {platform !== "android" && (
          <Switch
            name="Fast driver"
            about="Turn off if the connection is unstable"
            value={values.ovpn_dco}
            onChange={(ovpn_dco) => set({ ovpn_dco })}
          />
        )}
        <Num name="Largest packet" value={values.ovpn_mtu} min={576} max={9000} auto unit="bytes" onChange={(ovpn_mtu) => set({ ovpn_mtu })} />
        <Num name="Largest TCP piece" about="mssfix" value={values.ovpn_mss} min={500} max={9000} auto unit="bytes" onChange={(ovpn_mss) => set({ ovpn_mss })} />
        <Num name="Check the connection every" value={values.ovpn_ping} min={1} max={3600} auto unit="seconds" onChange={(ovpn_ping) => set({ ovpn_ping })} />
        <Num
          name="Restart when silent for"
          value={values.ovpn_ping_restart}
          min={10}
          max={3600}
          auto
          unit="seconds"
          onChange={(ovpn_ping_restart) => set({ ovpn_ping_restart })}
        />
      </Group>
      <Group title="Anything else">
        <Lines
          name="More OpenVPN options"
          about="One on each line, as in a profile"
          value={values.ovpn_extra.split("\n").filter(Boolean)}
          placeholder="sndbuf 0"
          onChange={(lines) => set({ ovpn_extra: lines.join("\n") })}
        />
      </Group>
    </>
  );
}

function WireGuardPage({ values, platform, set }: Page) {
  return (
    <>
      <Group title="Connection">
        <Switch
          name="Use the profile's DNS"
          about="Look names up at the servers the profile names, when it names any"
          value={values.wg_dns}
          onChange={(wg_dns) => set({ wg_dns })}
        />
        <Switch
          name="IPv6"
          about="Reach sites over IPv6 too, when the profile has an IPv6 address"
          value={values.wg_ipv6}
          onChange={(wg_ipv6) => set({ wg_ipv6 })}
        />
      </Group>
      <Group title="Speed and stability">
        <Num name="Largest packet" about={platform === "android" ? "Empty for the profile's, or 1280" : "Empty for the profile's, or 1420"} value={values.wg_mtu} min={576} max={9000} auto unit="bytes" onChange={(wg_mtu) => set({ wg_mtu })} />
        <Num
          name="Keep alive every"
          about="Empty for the profile's, or 25. Keeps routers from forgetting an idle connection"
          value={values.wg_keepalive}
          min={1}
          max={600}
          auto
          unit="seconds"
          onChange={(wg_keepalive) => set({ wg_keepalive })}
        />
      </Group>
    </>
  );
}

/** How long a finger rests on the open tab before it picks up the pill, in ms. */
const HOLD = 220;

interface Props {
  platform: Platform;
  values: Values;
  /** Connected with other settings than these. */
  stale: boolean;
  busy: boolean;
  onChange: (part: Partial<Values>, nextConnect: boolean) => Promise<void>;
  onReset: () => void;
  onStopTraining: () => void;
  onReconnect: () => void;
  /** Phones: opens LeoShare to take something in. */
  onLeo: () => void;
  onClose: () => void;
}

export default function Settings({ platform, values, stale, busy, onChange, onReset, onStopTraining, onReconnect, onLeo, onClose }: Props) {
  // A phone sends everything through its VPN, and has no OpenVPN yet.
  const tabs: readonly Tab[] = platform === "android" ? TABS.filter((t) => t !== "Proxy") : TABS;
  const [tab, setTabNow] = useState<Tab>(tabs[0]);
  /**
   * The highlight moves at once and the page follows when it's ready, so
   * quick taps skip the tabs in between instead of building each one.
   */
  const [picked, setPicked] = useState<Tab | null>(null);
  const setTab = (t: Tab) => {
    setPicked(t);
    startTransition(() => setTabNow(t));
  };
  useEffect(() => {
    const t = window.setTimeout(() => askDevices(platform === "android"), 400);
    return () => clearTimeout(t);
  }, []);
  useEffect(() => {
    if (picked === tab) setPicked(null);
  }, [picked, tab]);
  /** The page rises in only when switching tabs, not as Settings opens. */
  const firstTab = useRef(tab);
  const switched = tab !== firstTab.current || firstTab.current === null;
  useEffect(() => {
    if (tab !== firstTab.current) firstTab.current = null as unknown as Tab;
  }, [tab]);
  const phone = platform === "android";
  /**
   * Phones: the tab highlight is one pill that slides to the open tab, and
   * holding it for a moment and dragging it along the row takes it to another
   * one, opened on release. Without the hold, a swipe scrolls the row.
   */
  const row = useRef<HTMLDivElement>(null);
  const [dragTab, setDragTabNow] = useState<Tab | null>(null);
  // Read by the touches themselves, as what's on screen can be a frame behind.
  const dragAt = useRef<Tab | null>(null);
  const setDragTab = (t: Tab | null) => {
    dragAt.current = t;
    setDragTabNow(t);
  };
  /** Counts down while a finger rests on the open tab, until it picks up the pill. */
  const hold = useRef(0);
  /** The finger has the pill. */
  const held = useRef(false);
  const letGo = () => {
    clearTimeout(hold.current);
    held.current = false;
    swipe.current = null;
    setDragTab(null);
  };
  useEffect(() => {
    const el = row.current;
    if (!el || !phone) return;
    // With the pill in hand, the row stays where it is.
    const stay = (e: TouchEvent) => {
      if (held.current && e.cancelable) e.preventDefault();
    };
    el.addEventListener("touchmove", stay, { passive: false });
    return () => {
      clearTimeout(hold.current);
      el.removeEventListener("touchmove", stay);
    };
  }, [phone]);
  // An up or down swipe on the tab row scrolls the page under it, as if it had started there.
  const swipe = useRef<{ x: number; y: number; dir: "v" | "h" | null } | null>(null);
  const [thumb, setThumb] = useState<{ left: number; width: number } | null>(null);
  const shown = dragTab ?? picked ?? tab;
  // The pill only slides between tabs. While Settings opens it sits still,
  // placed again once the page has finished sliding in.
  const [still, setStill] = useState(true);
  useEffect(() => {
    const t = setTimeout(() => {
      const b = row.current?.querySelector<HTMLElement>(`[data-tab="${shownRef.current}"]`);
      if (b) setThumb({ left: b.offsetLeft, width: b.offsetWidth });
      requestAnimationFrame(() => requestAnimationFrame(() => setStill(false)));
    }, 300);
    return () => clearTimeout(t);
  }, []);
  const shownRef = useRef(shown);
  shownRef.current = shown;
  useEffect(() => {
    const b = row.current?.querySelector<HTMLElement>(`[data-tab="${shown}"]`);
    if (b) {
      setThumb({ left: b.offsetLeft, width: b.offsetWidth });
      // Keep the highlighted tab in view when the row is wider than the screen.
      stopGlide();
      b.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "smooth" });
    }
  }, [shown]);
  // On a computer the row scrolls by itself too, and fades out where more tabs wait.
  const fade = () => {
    const el = row.current;
    if (!el || phone) return;
    const left = el.scrollWidth - el.clientWidth - el.scrollLeft;
    el.style.setProperty("--before", `${Math.min(32, el.scrollLeft)}px`);
    el.style.setProperty("--after", `${Math.min(32, Math.max(0, left))}px`);
  };
  // A mouse wheel moves in big steps, so the row glides to where they add up to.
  const glide = useRef<{ to: number; frame: number } | null>(null);
  const stopGlide = () => {
    if (glide.current) cancelAnimationFrame(glide.current.frame);
    glide.current = null;
  };
  const wheel = (by: number) => {
    const el = row.current!;
    const to = Math.max(0, Math.min(el.scrollWidth - el.clientWidth, (glide.current?.to ?? el.scrollLeft) + by));
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      el.scrollLeft = to;
      return;
    }
    if (glide.current) {
      glide.current.to = to;
      return;
    }
    let at = el.scrollLeft;
    let last = performance.now();
    const move = (now: number) => {
      const g = glide.current;
      if (!g) return;
      at += (g.to - at) * (1 - Math.exp(-Math.max(0, now - last) / 80));
      last = now;
      const there = Math.abs(g.to - at) < 0.5;
      el.scrollLeft = there ? g.to : at;
      if (there) glide.current = null;
      else g.frame = requestAnimationFrame(move);
    };
    glide.current = { to, frame: requestAnimationFrame(move) };
  };
  useEffect(() => stopGlide, []);
  useEffect(() => {
    fade();
    addEventListener("resize", fade);
    return () => removeEventListener("resize", fade);
  }, []);
  const tabUnder = (x: number) => {
    const box = row.current!.getBoundingClientRect();
    const b = document.elementFromPoint(x, box.top + box.height / 2)?.closest<HTMLElement>("[data-tab]");
    return (b?.dataset.tab as Tab | undefined) ?? null;
  };
  const [error, setError] = useState<string | null>(null);
  const scroll = useRef<HTMLDivElement>(null);

  useEffect(() => {
    // What's open on top closes first, and this stays.
    const key = (e: KeyboardEvent) => e.key === "Escape" && !document.querySelector(".backdrop:not(.leaving), .menu:not(.leaving)") && onClose();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onClose]);

  const change = (nextConnect: boolean) => (part: Partial<Values>) => {
    setError(null);
    onChange(part, nextConnect).catch((e) => {
      setError(brief(e));
      scroll.current?.scrollTo(0, 0);
    });
  };
  const page: Page = { values, platform, set: change(true), setNow: change(false) };

  const onTabKey = (e: React.KeyboardEvent) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    const next = tabs[(tabs.indexOf(tab) + step + tabs.length) % tabs.length];
    setTab(next);
    document.getElementById(`tab-${next}`)?.focus({ preventScroll: true });
  };

  const staleBar = (
    <div className="stale">
      <span>Reconnect to use your changes</span>
      <button className="ghost" onClick={onReconnect} disabled={busy}>
        Reconnect
      </button>
    </div>
  );

  return (
    <main className="panel settings">
      <header className="panel-head">
        <h1>Settings</h1>
        <button className="icon-btn" aria-label="Close settings" onClick={onClose}>
          <X size={16} strokeWidth={1.5} />
        </button>
      </header>
      <div
        className={`tabs ${dragTab ? "dragging" : ""}`}
        role="tablist"
        onKeyDown={onTabKey}
        ref={row}
        onScroll={fade}
        onWheel={(e) => {
          // A plain mouse wheel only turns up and down.
          if (phone) return;
          if (e.deltaX || e.shiftKey) stopGlide();
          else wheel(e.deltaMode ? e.deltaY * 16 : e.deltaY);
        }}
        onTouchStart={(e) => {
          // Scrolling comes first: up and down for the page, sideways for a
          // long row. Only a finger that rests on the open tab picks up its pill.
          letGo();
          if (e.touches.length > 1) return;
          swipe.current = { x: e.touches[0].clientX, y: e.touches[0].clientY, dir: null };
          if (phone && (e.target as HTMLElement).closest("[data-tab]")?.getAttribute("data-tab") === tab)
            hold.current = window.setTimeout(() => {
              held.current = true;
              pickUp();
              setDragTab(tab);
            }, HOLD);
        }}
        onTouchMove={(e) => {
          const s = swipe.current;
          if (s && !held.current) {
            const { clientX: x, clientY: y } = e.touches[0];
            if (!s.dir && Math.max(Math.abs(x - s.x), Math.abs(y - s.y)) >= 8) {
              s.dir = Math.abs(y - s.y) > Math.abs(x - s.x) ? "v" : "h";
              clearTimeout(hold.current);
            }
            if (s.dir === "v") {
              scroll.current?.scrollBy(0, s.y - y);
              s.y = y;
            }
            return;
          }
          if (!dragAt.current) return;
          const t = tabUnder(e.touches[0].clientX);
          if (t && t !== dragAt.current) {
            step();
            setDragTab(t);
          }
        }}
        onTouchEnd={() => {
          if (dragAt.current && dragAt.current !== (picked ?? tab)) setTab(dragAt.current);
          letGo();
        }}
        onTouchCancel={letGo}
      >
        {phone && thumb && <span className={`tabs-thumb ${still ? "still" : ""}`} aria-hidden="true" style={{ transform: `translateX(${thumb.left}px)`, width: thumb.width }} />}
        {tabs.map((t) => (
          <button
            key={t}
            data-tab={t}
            id={`tab-${t}`}
            role="tab"
            aria-selected={t === (picked ?? tab)}
            aria-controls="settings-page"
            tabIndex={t === tab ? 0 : -1}
            onClick={() => setTab(t)}
          >
            {t}
          </button>
        ))}
      </div>
      {stale && !phone && staleBar}
      <div className={`scroll ${switched ? "switched" : ""}`} id="settings-page" role="tabpanel" aria-labelledby={`tab-${tab}`} tabIndex={-1} key={tab} ref={scroll}>
        {/* Phones: it scrolls with the page, so it never hides under the tabs */}
        {stale && phone && staleBar}
        {error && <p className="error settings-error">{error}</p>}
        {tab === "Tunnel" && <TunnelPage {...page} />}
        {tab === "General" && <GeneralPage {...page} onReset={onReset} />}
        {tab === "Leo" && <LeoPage {...page} onStopTraining={onStopTraining} />}
        {tab === "Devices" && <DevicesPage values={page.values} setNow={page.set} phone={phone} onPaired={() => void onReconnect()} onLeo={onLeo} />}
        {tab === "Proxy" && <ProxyPage {...page} />}
        {tab === "Sites" && <SitesPage {...page} />}
        {tab === "V2Ray" && <V2RayPage {...page} />}
        {tab === "OpenVPN" && <OpenVpnPage {...page} />}
        {tab === "WireGuard" && <WireGuardPage {...page} />}
      </div>
    </main>
  );
}

/** Which networks are used together, and with what kind of server. */
function Together({ phone }: { phone: boolean }) {
  const [now, setNow] = useState<string[] | null>(null);
  useEffect(() => {
    if (phone) return;
    const look = () => void api.networks().then(setNow, () => {});
    look();
    const again = setInterval(look, 3000);
    return () => clearInterval(again);
  }, [phone]);
  const uses =
    now === null ? null
    : now.length > 1 ? `Using ${now[0]} and ${now[1]}.`
    : now.length ? `Only ${now[0]} is connected. Plug in a cable or a phone.` : "No network is connected.";
  return (
    <p className="hint">
      {uses} Works with VLESS, VMess and Trojan servers
    </p>
  );
}

/**
 * What an option that uses Leo-v1.5 says. It downloads on its own, and until
 * it's here they're gray. While one is `on`, it says which version it uses.
 */
function useLeo(phone: boolean) {
  const now = useModel();
  // Its name stays on one line.
  const name = now?.name.replace("-", "-\u2060");
  return (does: string, needs: string | null, on: boolean) => {
    const far =
      !now || now.here ? ""
      : now.waits === "vpn" ? "Downloads when the VPN is off"
      : now.waits === "mobile" ? (phone ? "Downloads on Wi-Fi" : "Downloads when you're not on mobile data")
      : now.waits === "internet" ? "Downloads when you're online"
      : now.error ? "Not downloaded yet"
      : `Downloading, ${now.percent}%`;
    if (needs) return `Turn on ${needs} first${far ? `. ${far}` : now ? `, ${name}` : ""}`;
    if (far) return `${far}. It needs Leo-v1.5 to work`;
    if (!now) return does;
    if (now.newest || !on) return `${does}, ${name}`;
    // The old one works until the new one is here.
    return now.waits || now.error ? does : `${does}, updating to ${name}, ${now.percent}%`;
  };
}
