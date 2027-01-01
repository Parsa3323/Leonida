import { useEffect, useMemo, useState } from "react";
import { Check, ChevronRight, Copy, Link2, Nfc } from "lucide-react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import QRCode from "qrcode";
import { api } from "./api";
import Flag from "./Flag";
import { isPhone } from "./haptics";
import { cleanName } from "./names";
import Sheet from "./Sheet";

interface Props {
  title: string;
  name: string;
  /** What it is, in a word: its protocol, or a subscription. */
  kind: string;
  /** What's shared: a link, or an OpenVPN profile's text. */
  text: string;
  /** What to know before passing it on. */
  note: string;
  /** Phones: to the phone held against this one, instead. */
  onLeo: () => void;
  onClose: () => void;
}

/** The code, with its three corners rounded. Every scanner still finds them by their proportions. */
function Code({ text }: { text: string }) {
  const { size, path } = useMemo(() => {
    const { modules } = QRCode.create(text, { errorCorrectionLevel: "L" });
    const n = modules.size;
    const corner = (x: number, y: number) => (x < 7 || x >= n - 7) && (y < 7 || (y >= n - 7 && x < 7));
    let path = "";
    for (let y = 0; y < n; y++)
      for (let x = 0; x < n; x++) {
        if (!modules.get(y, x) || corner(x, y)) continue;
        // One piece for a whole run, so no hairlines show between them.
        let w = 1;
        while (x + w < n && modules.get(y, x + w) && !corner(x + w, y)) w++;
        path += `M${x} ${y}h${w}v1h-${w}z`;
        x += w;
      }
    return { size: n, path };
  }, [text]);
  return (
    <svg viewBox={`0 0 ${size} ${size}`} shapeRendering="geometricPrecision">
      <path d={path} shapeRendering="crispEdges" />
      {[[0, 0], [size - 7, 0], [0, size - 7]].map(([x, y]) => (
        <g key={`${x} ${y}`} transform={`translate(${x} ${y})`}>
          <rect x="0.5" y="0.5" width="6" height="6" rx="1.15" fill="none" stroke="#000" />
          <rect x="2" y="2" width="3" height="3" rx="0.8" />
        </g>
      ))}
    </svg>
  );
}

/** A server or subscription for another device: a QR code to scan, and its link to copy. */
export default function ShareDialog({ title, name, kind, text, note, onLeo, onClose }: Props) {
  const link = !text.trim().includes("\n");
  const [qr, setQr] = useState<string | null>("");
  const [copied, setCopied] = useState<"yes" | "no" | null>(null);
  // Not on a phone without NFC.
  const [leo, setLeo] = useState(false);
  useEffect(() => {
    if (isPhone) void api.leoShare("state").then((s) => setLeo(s !== "none"), () => {});
  }, []);
  useEffect(() => {
    // The sheet on phones hears it by itself, and slides away first.
    if (isPhone) return;
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onClose]);
  useEffect(() => {
    // Dark on light, which every scanner reads. A longer text makes a code
    // too dense for a phone to make out.
    if (text.length > 1800) return setQr(null);
    QRCode.toString(text, { type: "svg", margin: 2, errorCorrectionLevel: "L" }).then(setQr, () => setQr(null));
  }, [text]);
  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(null), 2000);
    return () => clearTimeout(t);
  }, [copied]);

  const copy = () => void writeText(text).then(() => setCopied("yes"), () => setCopied("no"));
  if (isPhone) {
    const { country, text: clean } = cleanName(name);
    return (
      <Sheet label={title} className="share-sheet" onClose={onClose}>
        <div className="share-head">
          {kind === "Subscription" ? <span className="flag"><Link2 size={22} strokeWidth={1.5} aria-hidden /></span> : <Flag country={country} />}
          <span>
            <h2><bdi>{clean}</bdi></h2>
            <small>{kind}</small>
          </span>
        </div>
        {qr !== null && <div className="share-code" role="img" aria-label="QR code"><Code text={text} /></div>}
        <p className="share-how">{qr === null ? "Too long for a QR code. Copy it, and paste it into Leonida on the other device" : "Scan it with Leonida on the other device"}</p>
        <div className="share-ways">
          {leo && (
            <button onClick={onLeo}>
              <span className="share-icon"><Nfc size={22} strokeWidth={1.5} aria-hidden /></span>
              <span className="share-way">
                LeoShare
                <small>Hold two phones together</small>
              </span>
              <ChevronRight size={20} strokeWidth={1.5} aria-hidden />
            </button>
          )}
          <button onClick={copy}>
            <span className="share-icon">{copied === "yes" ? <Check size={20} strokeWidth={1.75} aria-hidden /> : <Copy size={20} strokeWidth={1.5} aria-hidden />}</span>
            <span className="share-way" aria-live="polite">
              {copied === "yes" ? "Copied" : copied === "no" ? "Couldn't copy" : link ? "Copy link" : "Copy text"}
              <small>{link ? text : "Paste it into Leonida on the other device"}</small>
            </span>
          </button>
        </div>
        {note && <p className="share-warn">{note}</p>}
      </Sheet>
    );
  }

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="dialog share" role="dialog" aria-modal="true" aria-labelledby="share-title">
        <h2 id="share-title">
          <bdi>{title}</bdi>
        </h2>
        {qr !== null && <div className="share-qr" role="img" aria-label="QR code" dangerouslySetInnerHTML={{ __html: qr }} />}
        {link ? (
          <code className="share-link">{text}</code>
        ) : (
          <p className="dialog-text">{qr === null ? "This profile is too long for a QR code. Copy its text, and paste it into Leonida on the other device" : "Scan it, or copy its text"}</p>
        )}
        {note && <p className="share-note">{note}</p>}
        <div className="import-actions">
          <button className="ghost" onClick={onClose}>
            Close
          </button>
          <button className="primary" onClick={copy}>
            {copied === "yes" ? <Check size={16} strokeWidth={1.5} /> : <Copy size={16} strokeWidth={1.5} />}
            {copied === "yes" ? "Copied" : copied === "no" ? "Couldn't copy" : link ? "Copy link" : "Copy text"}
          </button>
        </div>
      </div>
    </div>
  );
}
