import { getCurrentWindow } from "@tauri-apps/api/window";
import UpdateButton from "./UpdateButton";
import { Minus, Square, X } from "lucide-react";

export type Platform = "macos" | "windows" | "linux";

export function detectPlatform(): Platform {
  const ua = navigator.userAgent;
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
export default function TitleBar({ platform }: { platform: Platform }) {
  return (
    <header className={`titlebar ${platform}`} data-tauri-drag-region>
      <span className="titlebar-title" data-tauri-drag-region>
        Leonida
      </span>
      <UpdateButton />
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
