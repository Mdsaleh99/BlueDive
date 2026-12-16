import { motion } from "motion/react";
import type { ReactNode } from "react";
import { RollingText } from "./RollingText";
import type { OverlayStatus } from "./overlayStatus";
import { formatElapsed, labelForState, toneForState, visibleDetail } from "./statusModel";

/** States in which BlueDive is busy, so the text in the bar shimmers. */
const BUSY_STATES: ReadonlySet<OverlayStatus["state"]> = new Set([
  "listening",
  "thinking",
  "working",
]);

/** States in which BlueDive is waiting for something, so the word is followed by stepping dots. */
const WAITING_STATES: ReadonlySet<OverlayStatus["state"]> = new Set(["listening", "thinking"]);

interface StatusPillProps {
  status: OverlayStatus;
  /** Seconds left to answer, shown after the detail. `null` shows nothing. */
  remainingSeconds: number | null;
  /** Seconds since the run started, shown on the right while it is going. `null` shows nothing. */
  elapsedSeconds: number | null;
  /** Buttons and other controls at the right end of the pill. */
  children?: ReactNode;
}

/**
 * The bar under the logo. It says what BlueDive is doing in words and keeps everything else
 * quiet: the logo above already shows the state with its movement, so the bar adds no icon.
 * Only the state word takes the state's colour.
 */
export function StatusPill({ status, remainingSeconds, elapsedSeconds, children }: StatusPillProps) {
  const detail = visibleDetail(status);
  const isBusy = BUSY_STATES.has(status.state);

  return (
    <motion.div
      layout
      className="status-pill"
      data-tone={toneForState(status.state)}
      data-state={status.state}
    >
      <span className="status-text">
        <RollingText
          className="status-label"
          text={labelForState(status.state)}
          isShimmering={isBusy}
        />
        {WAITING_STATES.has(status.state) && <span className="waiting-dots" aria-hidden="true" />}
        {detail !== "" && <RollingText className="status-detail" text={detail} isShimmering={isBusy} />}
        {remainingSeconds !== null && <span className="status-detail">{remainingSeconds} s</span>}
      </span>
      {elapsedSeconds !== null && <span className="status-elapsed">{formatElapsed(elapsedSeconds)}</span>}
      {children}
    </motion.div>
  );
}
