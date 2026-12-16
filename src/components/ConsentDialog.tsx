import { useState } from "react";

interface Props {
  onAccept: () => void;
  onCancel: () => void;
}

/**
 * Drive mode lets BlueDive move the mouse and type for real, so the user must agree explicitly.
 * Consent lasts only for the current session of the app.
 */
export function ConsentDialog({ onAccept, onCancel }: Props) {
  const [understood, setUnderstood] = useState(false);

  return (
    <div className="overlay">
      <div role="dialog" aria-modal="true" aria-labelledby="consent-title" className="dialog">
        <h2 id="consent-title">Let BlueDive control this computer?</h2>
        <ul>
          <li>BlueDive will move the mouse, click and type on your screen.</li>
          <li>Screenshots are sent to the AI provider you configured.</li>
          <li>Press Esc twice at any time to stop immediately.</li>
          <li>Risky actions (delete, send, close) still ask you first.</li>
        </ul>
        <label>
          <input type="checkbox" checked={understood} onChange={(e) => setUnderstood(e.target.checked)} />I
          understand and accept this
        </label>
        <div className="dialog-actions">
          <button type="button" onClick={onCancel}>
            Cancel
          </button>
          <button type="button" disabled={!understood} onClick={onAccept}>
            Enable drive mode
          </button>
        </div>
      </div>
    </div>
  );
}
