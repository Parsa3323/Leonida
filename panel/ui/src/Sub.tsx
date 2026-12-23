import { useEffect, useState } from "react";
import QRCode from "qrcode";
import { Download } from "lucide-react";
import { CopyButton, errorText, ICON, Mark } from "./App";
import { daysLeft, formatBytes } from "./api";
import { ServerIcon } from "./ServerIcon";

interface SubServer {
  name: string;
  icon: string;
  /** Whether V2Ray apps get it from the link, it comes as a file, or only Leonida can use it. */
  way: "link" | "file" | "leonida";
  file?: { ext: "ovpn" | "conf"; text: string };
  login?: { username: string; password: string; key_password: string };
  /** The person has a login of their own for it. */
  asks?: boolean;
}

interface SubInfo {
  panel: string;
  username: string;
  /** Why there are no servers, if so. */
  off: string | null;
  used: number;
  limit: number | null;
  expire: number | null;
  servers: SubServer[];
}

function save(s: SubServer) {
  if (!s.file) return;
  const url = URL.createObjectURL(new Blob([s.file.text], { type: "application/octet-stream" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = `${s.name.replace(/[^\p{L}\p{N} ._-]+/gu, "").trim() || "server"}.${s.file.ext}`;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

function Secret({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{value}</dd>
      <CopyButton text={value} label="Copy" />
    </div>
  );
}

/** What someone sees when they open their subscription link in a browser. */
export default function SubPage({ token }: { token: string }) {
  const [info, setInfo] = useState<SubInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [qr, setQr] = useState("");
  const link = `${window.location.origin}/sub/${token}`;
  useEffect(() => {
    fetch(`/api/sub/${encodeURIComponent(token)}`)
      .then(async (r) => {
        const data = await r.json().catch(() => ({}));
        if (!r.ok) throw new Error(data.error ?? `The panel answered ${r.status}`);
        document.title = data.panel;
        setInfo(data);
      })
      .catch((e) => setError(errorText(e)));
    // Black on white: some apps can't read a light code on a dark page.
    QRCode.toString(link, { type: "svg", margin: 0, errorCorrectionLevel: "M" }).then(setQr, () => {});
  }, [token, link]);

  if (error) return <main className="center"><p className="muted">{error}</p></main>;
  if (!info) return <main className="center"><p className="muted">Loading</p></main>;
  const left = daysLeft(info.expire);
  const [apps, files, only] = (["link", "file", "leonida"] as const).map((w) => info.servers.filter((s) => s.way === w));
  const kinds = [...new Set(files.map((s) => (s.file?.ext === "conf" ? "WireGuard" : "OpenVPN")))].sort().join(" and ");
  return (
    <main className="sub-page">
      <header>
        <span className="card-mark"><Mark /> <bdi>{info.panel}</bdi></span>
        <h1><bdi>{info.username}</bdi></h1>
        <dl className="sub-facts">
          <div><dt>Data used</dt><dd>{info.limit ? `${formatBytes(info.used)} of ${formatBytes(info.limit)}` : formatBytes(info.used)}</dd></div>
          <div><dt>Ends</dt><dd>{left === null || info.expire === null ? "No end" : left <= 0 ? "Ended" : `${new Date(info.expire * 1000).toLocaleDateString(undefined, { dateStyle: "medium" })}, ${left === 1 ? "1 day left" : `${left} days left`}`}</dd></div>
        </dl>
      </header>
      {info.off && <p className="note-warn">{info.off}</p>}
      {!info.off && info.servers.length === 0 && <p className="muted">You have no servers yet. Ask whoever gave you this link</p>}
      {apps.length > 0 && (
        <section>
          <h2>V2Ray apps</h2>
          <p className="muted">Scan the code with an app like v2rayNG, Hiddify or Streisand, or copy the link and add it there as a subscription. The app keeps the list up to date</p>
          <div className="share">
            <div className="qr sub-qr" role="img" aria-label="QR code of your subscription link" dangerouslySetInnerHTML={{ __html: qr }} />
            <div className="share-text">
              <code className="link">{link}</code>
              <span><CopyButton text={link} label="Copy link" /></span>
            </div>
          </div>
          <ul className="sub-names">
            {apps.map((s, i) => <li key={i}><ServerIcon icon={s.icon} /> <bdi>{s.name}</bdi></li>)}
          </ul>
        </section>
      )}
      {files.length > 0 && (
        <section>
          <h2>{kinds}</h2>
          <p className="muted">V2Ray apps can't use {files.length === 1 ? "this one" : "these"}. Download the file and open it in {kinds === "OpenVPN and WireGuard" ? "the OpenVPN or WireGuard app" : `the ${kinds} app`}, or in Leonida</p>
          <ul className="sub-files">
            {files.map((s, i) => (
              <li key={i}>
                <div className="sub-file">
                  <ServerIcon icon={s.icon} />
                  <bdi>{s.name}</bdi>
                  <button type="button" className="primary" aria-label={`Download ${s.name}`} onClick={() => save(s)}><Download {...ICON} /> Download</button>
                </div>
                {s.login && (
                  <dl className="sub-login">
                    {s.login.username && <Secret label="Username" value={s.login.username} />}
                    {s.login.password && <Secret label="Password" value={s.login.password} />}
                    {s.login.key_password && <Secret label="Key password" value={s.login.key_password} />}
                  </dl>
                )}
                {s.asks && <p className="muted">It asks for the username and password you were given for this server</p>}
              </li>
            ))}
          </ul>
        </section>
      )}
      {only.length > 0 && (
        <section>
          <h2>Only in Leonida</h2>
          <p className="muted">Sign in to Leonida as {info.username} to use {only.map((s) => s.name).join(", ")}</p>
        </section>
      )}
      {info.servers.length > 0 && <p className="sub-foot">This page is only for you. Anyone with its link can use your servers</p>}
    </main>
  );
}
