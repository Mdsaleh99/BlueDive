/**
 * The messages the Rust core sends to the status overlay ("the Dock").
 *
 * These types mirror `OverlayStatus` in `src-tauri/src/overlay/status.rs`. The data crosses a
 * process boundary, so it is checked with {@link isOverlayStatus} before it is trusted.
 */

/** The name of the Tauri event that carries status updates to the Dock. */
export const OVERLAY_STATUS_EVENT = "overlay-status";

/** Every state the Dock can be in. */
export const OVERLAY_STATES = [
  "ready",
  "listening",
  "thinking",
  "working",
  "needsYou",
  "needsNext",
  "paused",
  "error",
  "done",
] as const;

export type OverlayState = (typeof OVERLAY_STATES)[number];

/** One update for the Dock. */
export interface OverlayStatus {
  state: OverlayState;
  /** A short line of plain words for the pill, for example "Clicking". May be empty. */
  detail: string;
  /** Seconds the user has left to answer, or `null` when there is no time limit. */
  countdownSeconds: number | null;
}

/** What the Dock shows when it is open and waiting for a goal. */
export const READY_STATUS: OverlayStatus = {
  state: "ready",
  detail: "",
  countdownSeconds: null,
};

/** Narrows an unknown value (a decoded event payload) to a well-formed {@link OverlayStatus}. */
export function isOverlayStatus(value: unknown): value is OverlayStatus {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  const hasKnownState =
    typeof candidate.state === "string" &&
    (OVERLAY_STATES as readonly string[]).includes(candidate.state);
  const hasValidCountdown =
    candidate.countdownSeconds === null ||
    (typeof candidate.countdownSeconds === "number" && candidate.countdownSeconds >= 0);
  return hasKnownState && typeof candidate.detail === "string" && hasValidCountdown;
}

/** The event that carries the words the user just spoke. */
export const OVERLAY_TRANSCRIPT_EVENT = "overlay-transcript";

/** The event that carries how loud the user is speaking. */
export const OVERLAY_LEVEL_EVENT = "overlay-level";

/** The event that says hands-free listening was turned on or off. */
export const OVERLAY_HANDS_FREE_EVENT = "overlay-hands-free";

/** The payload of {@link OVERLAY_TRANSCRIPT_EVENT}. Mirrors `TranscriptPayload` in the core. */
export interface TranscriptPayload {
  text: string;
}

/** The payload of {@link OVERLAY_LEVEL_EVENT}. Mirrors `LevelPayload` in the core. */
export interface LevelPayload {
  /** From 0 (silence) to 1 (loud). */
  level: number;
}

/** The payload of {@link OVERLAY_HANDS_FREE_EVENT}. Mirrors `HandsFreePayload` in the core. */
export interface HandsFreePayload {
  isOn: boolean;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>) : null;
}

export function isTranscriptPayload(value: unknown): value is TranscriptPayload {
  return typeof asRecord(value)?.text === "string";
}

export function isLevelPayload(value: unknown): value is LevelPayload {
  return typeof asRecord(value)?.level === "number";
}

export function isHandsFreePayload(value: unknown): value is HandsFreePayload {
  return typeof asRecord(value)?.isOn === "boolean";
}
