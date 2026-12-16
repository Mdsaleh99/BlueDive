import { useCallback, useEffect, useRef, useState } from "react";
import { type Api, type Mode, type RunEvent, tauriApi } from "../lib/api";
import { LOG_CAPACITY, appendCapped } from "../lib/log";

/** One line of the action log. The id is stable so React can track entries as old ones drop off. */
export interface LogEntry {
  id: number;
  event: RunEvent;
}

/** A question waiting for the user's yes or no. */
export interface ConfirmRequest {
  command: string;
  reason: string;
}

/**
 * Owns everything about the current run: its log, whether it is running, and any pending
 * confirmation. The log is capped, and a run still in progress is stopped when the component
 * unmounts, so nothing keeps running (or growing) in the background.
 */
export function useRun(api: Api = tauriApi) {
  const [entries, setEntries] = useState<LogEntry[]>([]);
  const [running, setRunning] = useState(false);
  const [confirm, setConfirm] = useState<ConfirmRequest | null>(null);
  const [error, setError] = useState<string | null>(null);

  const nextId = useRef(0);
  /** Identifies the current run, so events that arrive late from an older run are ignored. */
  const currentRun = useRef(0);
  const runningRef = useRef(false);
  const setRunningBoth = useCallback((value: boolean) => {
    runningRef.current = value;
    setRunning(value);
  }, []);

  const handleEvent = useCallback(
    (event: RunEvent) => {
      const entry = { id: nextId.current++, event };
      setEntries((current) => appendCapped(current, entry, LOG_CAPACITY));
      if (event.type === "needsConfirm") {
        setConfirm({ command: event.command, reason: event.reason });
      } else if (event.type === "finished") {
        setConfirm(null);
        setRunningBoth(false);
      }
    },
    [setRunningBoth],
  );

  const start = useCallback(
    async (goal: string, mode: Mode) => {
      setEntries([]);
      setError(null);
      setConfirm(null);
      setRunningBoth(true);
      const run = ++currentRun.current;
      try {
        await api.startRun(goal, mode, (event) => {
          if (run === currentRun.current) handleEvent(event);
        });
      } catch (e) {
        setError(String(e));
        setRunningBoth(false);
      }
    },
    [api, handleEvent, setRunningBoth],
  );

  /** Asks the core to stop the current run. A failure is shown to the user, never swallowed. */
  const stop = useCallback(async () => {
    try {
      await api.stopRun();
    } catch (stopError) {
      setError(`Could not stop the run: ${String(stopError)}`);
    }
  }, [api]);

  /** Sends the user's answer to a pending confirmation. */
  const answer = useCallback(
    async (approve: boolean) => {
      setConfirm(null);
      try {
        await api.answerConfirm(approve);
      } catch (answerError) {
        setError(`Could not send your answer: ${String(answerError)}`);
      }
    },
    [api],
  );

  // Stop a run that is still going when the interface goes away. The component is already gone,
  // so there is no state left to update: a failure can only be logged.
  useEffect(
    () => () => {
      if (!runningRef.current) return;
      api.stopRun().catch((stopError: unknown) => {
        console.error("Could not stop the run while closing the interface:", stopError);
      });
    },
    [api],
  );

  return { entries, running, confirm, error, start, stop, answer };
}
