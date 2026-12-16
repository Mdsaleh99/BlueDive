import { Card, ScrollArea, Text } from "@radix-ui/themes";
import { useEffect, useRef } from "react";
import type { LogEntry } from "../hooks/useRun";
import { describeEvent } from "../lib/log";

interface ActionLogProps {
  entries: readonly LogEntry[];
}

/** A scrolling list of what the agent planned, did, or refused to do. */
export function ActionLog({ entries }: ActionLogProps) {
  const scrollViewport = useRef<HTMLDivElement>(null);

  // Keep the newest line in view.
  useEffect(() => {
    const viewportElement = scrollViewport.current;
    if (viewportElement) viewportElement.scrollTop = viewportElement.scrollHeight;
  }, [entries]);

  const visibleLines = entries.flatMap(({ id, event }) => {
    const text = describeEvent(event);
    return text === null ? [] : [{ id, text, kind: event.type }];
  });

  return (
    <Card size="1">
      <ScrollArea ref={scrollViewport} scrollbars="vertical" style={{ height: 280 }}>
        <ol className="action-log-lines" role="log" aria-live="polite">
          {visibleLines.length === 0 && (
            <li>
              <Text size="2" color="gray">
                Nothing yet. Enter a goal above.
              </Text>
            </li>
          )}
          {visibleLines.map(({ id, text, kind }) => (
            <li key={id} className={`log-${kind}`}>
              <Text size="2">{text}</Text>
            </li>
          ))}
        </ol>
      </ScrollArea>
    </Card>
  );
}
