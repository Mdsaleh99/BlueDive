/**
 * What the Rust core tells the companion window to draw.
 *
 * Mirrors `CompanionActionPayload` in `src-tauri/src/overlay/companion.rs`. The data crosses a
 * process boundary, so it is checked with {@link isCompanionAction} before it is trusted.
 */

export const COMPANION_ACTION_EVENT = "companion-action";
export const COMPANION_FINISH_EVENT = "companion-finish";

export const COMPANION_ACTION_KINDS = [
  "click",
  "doubleClick",
  "rightClick",
  "type",
  "press",
  "scroll",
  "drag",
  "say",
  "openApp",
] as const;

export type CompanionActionKind = (typeof COMPANION_ACTION_KINDS)[number];

export const COMPANION_FRAMINGS = ["wouldDo", "instruction", "doing"] as const;

export type CompanionFraming = (typeof COMPANION_FRAMINGS)[number];

export interface CompanionAction {
  kind: CompanionActionKind;
  /** Pixels from the screen's top-left corner, or `null` for actions with no place on screen. */
  x: number | null;
  y: number | null;
  /** A short phrase in plain words, such as "Click" or "Press ctrl+t". */
  label: string;
  /**
   * How the label is worded: something that "would" happen, something for the user to do, or
   * something happening now.
   */
  framing: CompanionFraming;
}

/** The kinds that land on a spot with a mouse button, so they get a ripple. */
const CLICK_KINDS: ReadonlySet<CompanionActionKind> = new Set(["click", "doubleClick", "rightClick"]);

export function isClickKind(kind: CompanionActionKind): boolean {
  return CLICK_KINDS.has(kind);
}

function isCoordinate(value: unknown): value is number | null {
  return value === null || (typeof value === "number" && Number.isFinite(value));
}

export function isCompanionAction(value: unknown): value is CompanionAction {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.kind === "string" &&
    (COMPANION_ACTION_KINDS as readonly string[]).includes(candidate.kind) &&
    isCoordinate(candidate.x) &&
    isCoordinate(candidate.y) &&
    typeof candidate.label === "string" &&
    typeof candidate.framing === "string" &&
    (COMPANION_FRAMINGS as readonly string[]).includes(candidate.framing)
  );
}
