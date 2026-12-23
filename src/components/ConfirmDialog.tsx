import { useEffect, type ReactNode } from "react";

interface Props {
  title: string;
  message: ReactNode;
  okLabel?: string;
  onOk: () => void;
  onCancel: () => void;
}

export function ConfirmDialog({ title, message, okLabel = "继续", onOk, onCancel }: Props) {
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") onCancel();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onCancel]);

  return (
    <div className="modal-backdrop">
      <div className="modal small">
        <h2>{title}</h2>
        <pre className="confirm-message">{message}</pre>
        <div className="form-actions">
          <button className="btn" onClick={onCancel} autoFocus>
            取消
          </button>
          <button className="btn primary" onClick={onOk}>
            {okLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
