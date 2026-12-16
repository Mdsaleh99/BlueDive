import { useEffect, useRef } from "react";
import type { LogEntry } from "../hooks/useRun";
import { describeEvent } from "../lib/log";

interface Props {
  entries: readonly LogEntry[];
}

/** A scrolling list of what the agent planned, did, or refused to do. */
export function ActionLog({ entries }: Props) {
  const container = useRef<HTMLOListElement>(null);

  // Keep the newest line in view.
  useEffect(() => {
    const element = container.current;
    if (element) element.scrollTop = element.scrollHeight;
  }, [entries]);

  const lines = entries.flatMap(({ id, event }) => {
    const text = describeEvent(event);
    return text === null ? [] : [{ id, text, kind: event.type }];
  });

  return (
    <ol className="action-log" role="log" aria-live="polite" ref={container}>
      {lines.length === 0 && <li className="muted">Nothing yet. Enter a goal above.</li>}
      {lines.map(({ id, text, kind }) => (
        <li key={id} className={`log-${kind}`}>
          {text}
        </li>
      ))}
    </ol>
  );
}
