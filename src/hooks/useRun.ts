import { useCallback, useRef, useState } from "react";
import { type Api, type RunEvent, tauriApi } from "../lib/api";
import { useCoreEvent } from "../lib/useCoreEvent";
import { LOG_CAPACITY, appendCapped } from "../lib/log";

/** The event the core sends to the dashboard for every step of every run, whoever started it. */
export const RUN_EVENT = "run-event";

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

/** Narrows an unknown event payload to something that at least names its kind. */
function isRunEvent(value: unknown): value is RunEvent {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as Record<string, unknown>).type === "string"
  );
}

/**
 * Follows the current run for the dashboard: its log, whether it is going, and any pending
 * confirmation. Runs are started from the Dock, so this only listens: the first event after a
 * run ended starts a fresh log, and the log is capped so it can never grow without bound.
 */
export function useRun(api: Pick<Api, "stopRun" | "answerConfirm"> = tauriApi) {
  const [entries, setEntries] = useState<LogEntry[]>([]);
  const [running, setRunning] = useState(false);
  const [confirm, setConfirm] = useState<ConfirmRequest | null>(null);
  const [error, setError] = useState<string | null>(null);

  const nextId = useRef(0);
  const runningRef = useRef(false);

  useCoreEvent(RUN_EVENT, isRunEvent, (event) => {
    if (!runningRef.current) {
      // The first event of a new run: forget the last one.
      runningRef.current = true;
      setRunning(true);
      setEntries([]);
      setError(null);
      setConfirm(null);
    }
    const entry = { id: nextId.current++, event };
    setEntries((current) => appendCapped(current, entry, LOG_CAPACITY));
    if (event.type === "needsConfirm") {
      setConfirm({ command: event.command, reason: event.reason });
    } else if (event.type === "finished") {
      runningRef.current = false;
      setRunning(false);
      setConfirm(null);
    }
  });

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

  return { entries, running, confirm, error, stop, answer };
}
