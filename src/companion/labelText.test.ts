import { describe, expect, it } from "vitest";
import type { CompanionAction } from "./companionAction";
import { describeAction } from "./labelText";

const action = (kind: CompanionAction["kind"], label: string, isSimulated: boolean): CompanionAction => ({
  kind,
  x: 1,
  y: 1,
  label,
  isSimulated,
});

describe("describeAction", () => {
  it("the_label_says_what_will_happen_in_plain_words", () => {
    expect(describeAction(action("click", "Click", false))).toBe("Click");
    expect(describeAction(action("doubleClick", "Double-click", false))).toBe("Double-click");
    expect(describeAction(action("type", 'Type "hello"', false))).toBe('Type "hello"');
    expect(describeAction(action("press", "Press ctrl+t", false))).toBe("Press ctrl+t");
    expect(describeAction(action("scroll", "Scroll down", false))).toBe("Scroll down");
  });

  it("a_simulated_action_says_would_before_the_verb", () => {
    expect(describeAction(action("click", "Click", true))).toBe("Would click");
    expect(describeAction(action("openApp", "Open Notepad", true))).toBe("Would open Notepad");
    expect(describeAction(action("press", "Press ctrl+t", true))).toBe("Would press ctrl+t");
  });

  it("a_spoken_line_is_shown_as_it_is", () => {
    expect(describeAction(action("say", "I found the button.", true))).toBe("I found the button.");
  });
});
