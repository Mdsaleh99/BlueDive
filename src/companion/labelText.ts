import { type CompanionAction, isClickKind } from "./companionAction";

/** Lowercases the first letter, so "Click" can follow "Would" in a sentence. */
function startWithLowercase(phrase: string): string {
  return phrase.charAt(0).toLowerCase() + phrase.slice(1);
}

/**
 * What the label says, in plain words. A preview says what *would* happen, so it can never be
 * mistaken for the real thing; an instruction tells the user what to do; a spoken line (`say`)
 * is shown as it is.
 */
export function describeAction(action: CompanionAction): string {
  if (action.kind === "say") return action.label;
  switch (action.framing) {
    case "wouldDo":
      return `Would ${startWithLowercase(action.label)}`;
    case "instruction":
      // A click needs a place: "Click here". Typing and key presses already say everything.
      return isClickKind(action.kind) ? `${action.label} here` : action.label;
    case "doing":
      return action.label;
  }
}
