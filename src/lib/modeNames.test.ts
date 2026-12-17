import { describe, expect, it } from "vitest";
import { MODES_IN_ORDER, MODE_PRESENTATION } from "./modeNames";

describe("mode names", () => {
  it("the_mode_names_in_the_interface_match_what_they_do", () => {
    expect(MODES_IN_ORDER.map((mode) => MODE_PRESENTATION[mode].name)).toEqual([
      "Preview only",
      "One step at a time",
      "Do it for me",
    ]);
  });

  it("only_the_real_mode_says_it_acts_and_the_others_say_they_touch_nothing", () => {
    expect(MODE_PRESENTATION.drive.explanation).toContain("clicks and types for real");
    expect(MODE_PRESENTATION["dry-run"].explanation).toContain("Touches nothing");
    expect(MODE_PRESENTATION.guide.explanation).toContain("Touches nothing");
  });

  it("every_mode_has_a_name_and_a_sentence", () => {
    for (const mode of MODES_IN_ORDER) {
      expect(MODE_PRESENTATION[mode].name.length).toBeGreaterThan(0);
      expect(MODE_PRESENTATION[mode].explanation.endsWith(".")).toBe(true);
    }
  });
});
