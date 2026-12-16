import { useEffect, useState } from "react";

/** How often the remaining time is recalculated, in milliseconds. */
const TICK_MILLISECONDS = 250;

/**
 * Counts down whole seconds from `totalSeconds`, or returns `null` when there is no time limit.
 *
 * The remaining time is derived from a fixed deadline, not by subtracting one on every tick, so
 * a delayed timer can never make the countdown drift.
 *
 * @param totalSeconds - The time limit, or `null` for none.
 * @param restartToken - Any value; when it changes, the countdown starts again from the top.
 *   This lets a second question with the same time limit restart the clock.
 */
export function useCountdown(totalSeconds: number | null, restartToken: unknown): number | null {
  const [remainingSeconds, setRemainingSeconds] = useState<number | null>(totalSeconds);

  useEffect(() => {
    setRemainingSeconds(totalSeconds);
    if (totalSeconds === null) return;

    const deadline = Date.now() + totalSeconds * 1000;
    const timerId = window.setInterval(() => {
      setRemainingSeconds(Math.max(0, Math.ceil((deadline - Date.now()) / 1000)));
    }, TICK_MILLISECONDS);
    return () => window.clearInterval(timerId);
  }, [totalSeconds, restartToken]);

  return remainingSeconds;
}
