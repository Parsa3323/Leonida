import { getCurrentWindow } from "@tauri-apps/api/window";
import UpdateButton from "./UpdateButton";
import { ChevronDown, Minus, Square, X } from "lucide-react";

export type Platform = "macos" | "windows" | "linux" | "android";

export function detectPlatform(): Platform {
  const ua = navigator.userAgent;
  if (/Android/i.test(ua)) return "android";
  if (/Mac/i.test(ua)) return "macos";
  if (/Windows/i.test(ua)) return "windows";
  return "linux";
}

const win = () => getCurrentWindow();

/**
 * Custom title bar. macOS keeps its native traffic lights (the window uses an
 * overlay title bar), so we only leave room for them. Windows and Linux get
 * their own controls in each platform's style.
 */
interface Props {
  platform: Platform;
  settingsOpen: boolean;
  onSettings: () => void;
  /** Shown before the update button, like the link to another device. */
  extra?: React.ReactNode;
}

export default function TitleBar({ platform, settingsOpen, onSettings, extra }: Props) {
  return (
    <header className={`titlebar ${platform}`} data-tauri-drag-region>
      <span className="titlebar-title" data-tauri-drag-region>
        <svg width="16" height="16" viewBox="24 20 208 208" fill="currentColor" aria-hidden="true">
          <path d="M48 112a80 80 0 0 1 160 0v54a16 16 0 0 1-4.7 11.3l-39.64 39.66A8 8 0 0 1 150 211.3V164h22a12 12 0 0 0 12-12v-6a18 18 0 0 0-18-18H90a18 18 0 0 0-18 18v6a12 12 0 0 0 12 12h22v47.3a8 8 0 0 1-13.66 5.66L52.7 177.3A16 16 0 0 1 48 166z" />
        </svg>
        Leonida
        {/* Phones have a Settings page in the bar at the bottom instead. */}
        {platform !== "android" && (
          <button className="expand" aria-label="Settings" aria-expanded={settingsOpen} onClick={onSettings}>
            <ChevronDown size={16} strokeWidth={1.5} className={`chev ${settingsOpen ? "up" : ""}`} />
          </button>
        )}
      </span>
      {extra}
      <UpdateButton phone={platform === "android"} />
      {platform === "windows" && (
        <div className="win-controls">
          <button aria-label="Minimize" onClick={() => win().minimize()}>
            <Minus size={16} strokeWidth={1.25} />
          </button>
          <button aria-label="Maximize" onClick={() => win().toggleMaximize()}>
            <Square size={12} strokeWidth={1.25} />
          </button>
          <button className="close" aria-label="Close" onClick={() => win().close()}>
            <X size={16} strokeWidth={1.25} />
          </button>
        </div>
      )}
      {platform === "linux" && (
        <div className="gtk-controls">
          <button aria-label="Minimize" onClick={() => win().minimize()}>
            <Minus size={14} strokeWidth={2} />
          </button>
          <button aria-label="Maximize" onClick={() => win().toggleMaximize()}>
            <Square size={10} strokeWidth={2} />
          </button>
          <button aria-label="Close" onClick={() => win().close()}>
            <X size={14} strokeWidth={2} />
          </button>
        </div>
      )}
    </header>
  );
}
