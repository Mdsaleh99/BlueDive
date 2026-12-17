import type { Mode } from "./api";

/**
 * What each mode is called in the interface, and what it does, in plain words. The values on the
 * wire (`dry-run`, `guide`, `step`, `drive`) are what the core understands; only the words people
 * read live here.
 */
export interface ModePresentation {
  /** The name shown for the mode. */
  name: string;
  /** One sentence: what BlueDive touches in this mode. */
  explanation: string;
  /** True for the modes that really click and type, which need the user's agreement first. */
  actsForReal: boolean;
}

export const MODE_PRESENTATION: Readonly<Record<Mode, ModePresentation>> = {
  "dry-run": {
    name: "Preview only",
    explanation: "Shows what BlueDive would do. Touches nothing.",
    actsForReal: false,
  },
  guide: {
    name: "Show me how",
    explanation: "Points at each step and says what to do. You do it, then press Next. Touches nothing.",
    actsForReal: false,
  },
  step: {
    name: "One step at a time",
    explanation: "Shows each step and does it when you press Next. Asks your agreement first.",
    actsForReal: true,
  },
  drive: {
    name: "Do it for me",
    explanation: "BlueDive clicks and types for real. Asks your agreement first.",
    actsForReal: true,
  },
};

/** The modes in the order the Dock cycles through them: the safest first. */
export const MODES_IN_ORDER: readonly Mode[] = ["dry-run", "guide", "step", "drive"];

/** The modes that really click and type, so they need the user's agreement first. */
export const ACTING_MODES: ReadonlySet<Mode> = new Set(MODES_IN_ORDER.filter((mode) => MODE_PRESENTATION[mode].actsForReal));
