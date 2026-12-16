import type { RunEvent } from "./api";

/** Most entries kept in the action log. Older ones are dropped so memory stays bounded. */
export const LOG_CAPACITY = 500;

/** Returns a new list with `item` added, keeping only the newest `capacity` entries. */
export function appendCapped<T>(list: readonly T[], item: T, capacity: number = LOG_CAPACITY): T[] {
  const next = [...list, item];
  return next.length > capacity ? next.slice(next.length - capacity) : next;
}

/** A short, human-readable line for one event, or `null` if it is not worth showing. */
export function describeEvent(event: RunEvent): string | null {
  switch (event.type) {
    case "step":
      return `Step ${event.n}`;
    case "planned":
      return null; // Each command is shown as it is executed or simulated.
    case "executed":
      return `Did: ${event.command}`;
    case "simulated":
      return `Would do: ${event.command}`;
    case "wouldAsk":
      return `Would ask first (${event.reason}): ${event.command}`;
    case "needsConfirm":
      return `Waiting for your approval (${event.reason}): ${event.command}`;
    case "denied":
      return `Blocked (${event.reason}): ${event.command}`;
    case "say":
      return event.text;
    case "finished":
      return describeStop(event.reason);
  }
}

function describeStop(reason: Extract<RunEvent, { type: "finished" }>["reason"]): string {
  switch (reason.kind) {
    case "done":
      return reason.detail ? `Finished: ${reason.detail}` : "Finished.";
    case "dryRunComplete":
      return "Dry run complete. Nothing was clicked or typed.";
    case "stopped":
      return "Stopped.";
    case "declined":
      return "Stopped because the action was not approved.";
    case "maxSteps":
      return "Stopped: reached the step limit.";
    case "stuck":
      return "Stopped: the screen stopped changing.";
    case "modelError":
      return `The AI model failed: ${reason.detail}`;
    case "captureError":
      return `Screen capture failed: ${reason.detail}`;
    case "inputError":
      return `Mouse or keyboard input failed: ${reason.detail}`;
  }
}
