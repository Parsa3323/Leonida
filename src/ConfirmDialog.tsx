import { useEffect } from "react";

interface Props {
  title: string;
  text: string;
  action: string;
  /** The other button. */
  cancel?: string;
  /** A red button, for something that can't be undone. */
  danger?: boolean;
  onCancel: () => void;
  onConfirm: () => void;
  /** Takes the place of another dialog, so the dim behind doesn't flicker. */
  swap?: boolean;
}

/** Asks before something that can't be undone, or what to do next. */
export default function ConfirmDialog({ title, text, action, cancel = "Cancel", danger = true, onCancel, onConfirm, swap }: Props) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onCancel();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onCancel]);

  return (
    <div className={`backdrop ${swap ? "swap" : ""}`} onMouseDown={(e) => e.target === e.currentTarget && onCancel()}>
      <div className="dialog" role="alertdialog" aria-modal="true" aria-labelledby="confirm-title" aria-describedby="confirm-text">
        <h2 id="confirm-title">
          <bdi>{title}</bdi>
        </h2>
        <p id="confirm-text" className="dialog-text">
          {text}
        </p>
        <div className="import-actions">
          {/* Focused, so Enter doesn't delete. */}
          <button className="ghost" onClick={onCancel} autoFocus>
            {cancel}
          </button>
          <button className={`primary ${danger ? "danger" : ""}`} onClick={onConfirm}>
            {action}
          </button>
        </div>
      </div>
    </div>
  );
}
