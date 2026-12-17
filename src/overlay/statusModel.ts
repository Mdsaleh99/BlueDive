/**
 * Everything the Dock decides from a status, kept as plain functions so it is easy to read and
 * to test: which word to show, which colour family to use, how long to stay, what to announce.
 */
import type { OverlayState, OverlayStatus } from "./overlayStatus";

/**
 * The colour family of a state. Colour is reserved for meaning: the accent while BlueDive is
 * active, amber while it waits for the user, rose for trouble, green for success.
 */
export type StateTone = "accent" | "hold" | "error" | "done";

/** The word the pill shows for each state, and its colour family. */
const STATE_PRESENTATION: Record<OverlayState, { label: string; tone: StateTone }> = {
  ready: { label: "Ready", tone: "accent" },
  listening: { label: "Listening", tone: "accent" },
  thinking: { label: "Thinking", tone: "accent" },
  working: { label: "Working", tone: "accent" },
  needsYou: { label: "Needs you", tone: "hold" },
  needsNext: { label: "Next step?", tone: "hold" },
  paused: { label: "Paused", tone: "hold" },
  error: { label: "Problem", tone: "error" },
  done: { label: "Done", tone: "done" },
};

/** How long a finished state stays on screen before the Dock leaves, in milliseconds. */
const DISMISS_DELAY_MILLISECONDS: Partial<Record<OverlayState, number>> = {
  done: 3_000,
  paused: 3_000,
  error: 6_000,
};

/** The short word for a state, for example "Working". */
export function labelForState(state: OverlayState): string {
  return STATE_PRESENTATION[state].label;
}

/** The colour family for a state. */
export function toneForState(state: OverlayState): StateTone {
  return STATE_PRESENTATION[state].tone;
}

/**
 * How long the Dock should stay visible after entering `state`, or `null` if it should stay
 * until the next update (for example while BlueDive is still working or waiting for an answer).
 */
export function dismissDelayMilliseconds(state: OverlayState): number | null {
  return DISMISS_DELAY_MILLISECONDS[state] ?? null;
}

/** Formats a number of seconds as minutes and seconds, for example 7 as "0:07" and 75 as "1:15". */
export function formatElapsed(totalSeconds: number): string {
  const wholeSeconds = Math.max(0, Math.floor(totalSeconds));
  const minutes = Math.floor(wholeSeconds / 60);
  const seconds = String(wholeSeconds % 60).padStart(2, "0");
  return `${minutes}:${seconds}`;
}

/** States in which a run is still going, so a Stop button makes sense. */
const STOPPABLE_STATES: ReadonlySet<OverlayState> = new Set([
  "listening",
  "thinking",
  "working",
  "needsYou",
  "needsNext",
]);

/** True while there is something to stop. */
export function isStoppable(state: OverlayState): boolean {
  return STOPPABLE_STATES.has(state);
}

/**
 * The detail worth showing next to the state word, or an empty string. A detail that only repeats
 * the word ("Thinking" after "Thinking") adds nothing, so it is dropped.
 */
export function visibleDetail(status: OverlayStatus): string {
  const detail = status.detail.trim();
  return detail.toLowerCase() === labelForState(status.state).toLowerCase() ? "" : detail;
}

/**
 * The sentence a screen reader announces when the Dock changes, for example
 * "Working. Clicking". The detail is left out when it only repeats the label.
 */
export function announcementFor(status: OverlayStatus): string {
  const label = labelForState(status.state);
  const detail = visibleDetail(status);
  return detail === "" ? label : `${label}. ${detail}`;
}
