import { useEffect, useState } from "react";

/**
 * Counts the whole seconds since `isRunning` last became true, and resets to zero when it
 * becomes false. The count comes from a fixed start time, so a delayed timer cannot make it drift.
 */
export function useElapsedSeconds(isRunning: boolean): number {
  const [elapsedSeconds, setElapsedSeconds] = useState(0);

  useEffect(() => {
    setElapsedSeconds(0);
    if (!isRunning) return;

    const startedAt = Date.now();
    const timerId = window.setInterval(() => {
      setElapsedSeconds(Math.floor((Date.now() - startedAt) / 1000));
    }, 1000);
    return () => window.clearInterval(timerId);
  }, [isRunning]);

  return elapsedSeconds;
}
