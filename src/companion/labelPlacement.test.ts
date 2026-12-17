import { describe, expect, it } from "vitest";
import { placeLabel } from "./labelPlacement";

const screen = { width: 1920, height: 1080 };

describe("placeLabel", () => {
  it("puts_the_label_beside_and_below_the_target_when_there_is_room", () => {
    expect(placeLabel({ x: 500, y: 400 }, screen)).toEqual({ side: "right", vertical: "below" });
  });

  it("the_label_stays_on_screen_when_the_target_is_near_an_edge", () => {
    expect(placeLabel({ x: 1900, y: 400 }, screen)).toEqual({ side: "left", vertical: "below" });
    expect(placeLabel({ x: 500, y: 1070 }, screen)).toEqual({ side: "right", vertical: "above" });
    expect(placeLabel({ x: 1919, y: 1079 }, screen)).toEqual({ side: "left", vertical: "above" });
  });

  it("a_target_at_the_very_corner_still_gets_a_placement", () => {
    expect(placeLabel({ x: 0, y: 0 }, screen)).toEqual({ side: "right", vertical: "below" });
  });
});
