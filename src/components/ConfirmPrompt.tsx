import type { ConfirmRequest } from "../hooks/useRun";

interface Props {
  request: ConfirmRequest;
  onAnswer: (approve: boolean) => void;
}

/** Asks the user to approve or decline one risky action. Declining stops the run. */
export function ConfirmPrompt({ request, onAnswer }: Props) {
  return (
    <div className="overlay">
      <div role="alertdialog" aria-modal="true" aria-labelledby="confirm-title" className="dialog">
        <h2 id="confirm-title">Approve this action?</h2>
        <p>{request.reason}</p>
        <code>{request.command}</code>
        <p className="muted">No answer within 30 seconds counts as "no".</p>
        <div className="dialog-actions">
          <button type="button" className="danger" onClick={() => onAnswer(false)}>
            Decline and stop
          </button>
          <button type="button" onClick={() => onAnswer(true)}>
            Approve
          </button>
        </div>
      </div>
    </div>
  );
}
