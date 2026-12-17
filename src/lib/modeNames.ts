import type { Mode } from "./api";

/**
 * What each mode is called in the interface, and what it does, in plain words. The values on the
 * wire (`dry-run`, `guide`, `drive`) stay as they are; only the words people read live here.
 */
export interface ModePresentation {
  /** The name on the mode selector. */
  name: string;
  /** One sentence: what BlueDive touches in this mode. */
  explanation: string;
}

export const MODE_PRESENTATION: Readonly<Record<Mode, ModePresentation>> = {
  "dry-run": {
    name: "Preview only",
    explanation: "Shows what BlueDive would do. Touches nothing.",
  },
  guide: {
    name: "Show me how",
    explanation: "Points at each step and says what to do. You do it, then press Next. Touches nothing.",
  },
  step: {
    name: "One step at a time",
    explanation: "Shows each step and does it when you press Next. Asks your agreement first.",
  },
  drive: {
    name: "Do it for me",
    explanation: "BlueDive clicks and types for real. Asks your agreement first.",
  },
};

/** The modes in the order the selector shows them: the safest first. */
export const MODES_IN_ORDER: readonly Mode[] = ["dry-run", "guide", "step", "drive"];
