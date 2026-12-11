import { useEffect } from "react";

interface Props {
  title: string;
  text: string;
  action: string;
  onCancel: () => void;
  onConfirm: () => void;
}

/** Asks before something that can't be undone. */
export default function ConfirmDialog({ title, text, action, onCancel, onConfirm }: Props) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onCancel();
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [onCancel]);

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onCancel()}>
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
            Cancel
          </button>
          <button className="primary danger" onClick={onConfirm}>
            {action}
          </button>
        </div>
      </div>
    </div>
  );
}
