import type { CompanionAction } from "./companionAction";

/** Lowercases the first letter, so "Click" can follow "Would" in a sentence. */
function startWithLowercase(phrase: string): string {
  return phrase.charAt(0).toLowerCase() + phrase.slice(1);
}

/**
 * What the label says, in plain words. When nothing will be touched, it says what *would*
 * happen, so a preview can never be mistaken for the real thing. A spoken line (`say`) is shown
 * as it is.
 */
export function describeAction(action: CompanionAction): string {
  if (action.kind === "say") return action.label;
  return action.isSimulated ? `Would ${startWithLowercase(action.label)}` : action.label;
}
