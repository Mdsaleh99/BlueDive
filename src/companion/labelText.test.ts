import { describe, expect, it } from "vitest";
import type { CompanionAction } from "./companionAction";
import { describeAction } from "./labelText";

const action = (
  kind: CompanionAction["kind"],
  label: string,
  framing: CompanionAction["framing"],
): CompanionAction => ({
  kind,
  x: 1,
  y: 1,
  label,
  framing,
});

describe("describeAction", () => {
  it("the_label_says_what_will_happen_in_plain_words", () => {
    expect(describeAction(action("click", "Click", "doing"))).toBe("Click");
    expect(describeAction(action("doubleClick", "Double-click", "doing"))).toBe("Double-click");
    expect(describeAction(action("type", 'Type "hello"', "doing"))).toBe('Type "hello"');
    expect(describeAction(action("press", "Press ctrl+t", "doing"))).toBe("Press ctrl+t");
    expect(describeAction(action("scroll", "Scroll down", "doing"))).toBe("Scroll down");
  });

  it("a_simulated_action_says_would_before_the_verb", () => {
    expect(describeAction(action("click", "Click", "wouldDo"))).toBe("Would click");
    expect(describeAction(action("openApp", "Open Notepad", "wouldDo"))).toBe("Would open Notepad");
    expect(describeAction(action("press", "Press ctrl+t", "wouldDo"))).toBe("Would press ctrl+t");
  });

  it("an_instruction_tells_the_user_what_to_do", () => {
    expect(describeAction(action("click", "Click", "instruction"))).toBe("Click here");
    expect(describeAction(action("type", 'Type "hello"', "instruction"))).toBe('Type "hello"');
    expect(describeAction(action("press", "Press win", "instruction"))).toBe("Press win");
  });

  it("a_spoken_line_is_shown_as_it_is", () => {
    expect(describeAction(action("say", "I found the button.", "wouldDo"))).toBe("I found the button.");
  });
});
