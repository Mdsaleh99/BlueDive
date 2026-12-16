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

  const stop = useCallback(() => {
    void api.stopRun();
  }, [api]);

  const answer = useCallback(
    (approve: boolean) => {
      setConfirm(null);
      void api.answerConfirm(approve);
    },
    [api],
  );

  // Stop a run that is still going when the interface goes away.
  useEffect(
    () => () => {
      if (runningRef.current) void api.stopRun();
    },
    [api],
  );

  return { entries, running, confirm, error, start, stop, answer };
}
