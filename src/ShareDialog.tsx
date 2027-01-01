import { useEffect, useState } from "react";
import { Check, Copy, Nfc } from "lucide-react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import QRCode from "qrcode";
import { api } from "./api";
import { isPhone } from "./haptics";

interface Props {
  title: string;
  /** What's shared: a link, or an OpenVPN profile's text. */
  text: string;
  /** What to know before passing it on. */
  note: string;
  /** Phones: to the phone held against this one, instead. */
  onLeo: () => void;
  onClose: () => void;
}

/** A server or subscription for another device: a QR code to scan, and its link to copy. */
export default function ShareDialog({ title, text, note, onLeo, onClose }: Props) {
  const link = !text.trim().includes("\n");
  const [qr, setQr] = useState<string | null>("");
  const [copied, setCopied] = useState<"yes" | "no" | null>(null);
  // Not on a phone without NFC.
  const [leo, setLeo] = useState(false);
  useEffect(() => {
    if (isPhone) void api.leoShare("state").then((s) => setLeo(s !== "none"), () => {});
  }, []);
  useEffect(() => {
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
        {leo && (
          <button className="share-leo" onClick={onLeo}>
            <Nfc size={22} strokeWidth={1.5} />
            <span>
              LeoShare
              <small>Hold two phones together</small>
            </span>
          </button>
        )}
        <div className="import-actions">
          <button className="ghost" onClick={onClose}>
            Close
          </button>
          <button className="primary" onClick={() => void writeText(text).then(() => setCopied("yes"), () => setCopied("no"))}>
            {copied === "yes" ? <Check size={16} strokeWidth={1.5} /> : <Copy size={16} strokeWidth={1.5} />}
            {copied === "yes" ? "Copied" : copied === "no" ? "Couldn't copy" : link ? "Copy link" : "Copy text"}
          </button>
        </div>
      </div>
    </div>
  );
}
