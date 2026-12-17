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
    case "needsStep":
      return `Waiting for you to press Next: ${event.command}`;
    case "denied":
      return `Blocked (${event.reason}): ${event.command}`;
    case "say":
      return event.text;
    case "timing":
      return describeTiming(event);
    case "summary":
      return describeSummary(event);
    case "finished":
      return describeStop(event.reason);
  }
}

/** Formats milliseconds as "250 ms" or "1.4 s". */
function formatMs(ms: number): string {
  return ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1)} s`;
}

function describeTiming(event: Extract<RunEvent, { type: "timing" }>): string {
  const first = event.firstActionMs === null ? "no action" : formatMs(event.firstActionMs);
  return (
    `Time: see ${formatMs(event.seeMs)} · first action ${first} · ` +
    `model done ${formatMs(event.planMs)} · acting ${formatMs(event.actMs)} · ` +
    `settle ${formatMs(event.settleMs)}`
  );
}

function describeSummary(event: Extract<RunEvent, { type: "summary" }>): string {
  const first = event.firstActionMs === null ? "no action" : formatMs(event.firstActionMs);
  const via = event.usedModelForFirstAction ? "model" : "no model";
  return (
    `Last run: total ${formatMs(event.totalMs)} · first action ${first} (${via}) · ` +
    `${event.turns} ${event.turns === 1 ? "turn" : "turns"} · ` +
    `${event.modelCalls} model ${event.modelCalls === 1 ? "call" : "calls"}`
  );
}

function describeStop(reason: Extract<RunEvent, { type: "finished" }>["reason"]): string {
  switch (reason.kind) {
    case "done":
      return reason.detail ? `Finished: ${reason.detail}` : "Finished.";
    case "dryRunComplete":
      return "Preview complete. Nothing was clicked or typed.";
    case "stopped":
      return "Stopped.";
    case "needsInput":
      return `BlueDive needs you: ${reason.detail}`;
    case "blocked":
      return `Blocked by the model's safety system: ${reason.detail}`;
    case "userTookOver":
      return "Stopped: you used the mouse or keyboard, so BlueDive handed control back.";
    case "declined":
      return "Stopped because the action was not approved.";
    case "maxSteps":
      return "Stopped: reached the step limit.";
    case "stuck":
      return "Stopped: the screen stopped changing.";
    case "rateLimited":
      return reason.detail === null
        ? "Stopped: the API key's request limit was reached. Try again later."
        : `Stopped: the API key's request limit was reached. Try again in about ${reason.detail} s.`;
    case "modelError":
      return `The AI model failed: ${reason.detail}`;
    case "captureError":
      return `Screen capture failed: ${reason.detail}`;
    case "inputError":
      return `Mouse or keyboard input failed: ${reason.detail}`;
  }
}
