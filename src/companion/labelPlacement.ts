import type { Point } from "./flight";

export interface ScreenSize {
  width: number;
  height: number;
}

/** Which side of the target the label sits on. */
export interface LabelPlacement {
  side: "right" | "left";
  vertical: "below" | "above";
}

/** The widest a label can be (its text is cut with an ellipsis beyond this), and its height. */
export const LABEL_MAXIMUM_WIDTH = 320;
export const LABEL_HEIGHT = 36;
/** The space kept between the target and the label so the label never covers what is clicked. */
export const LABEL_GAP = 28;

/**
 * Puts the label beside the target where there is room, and on the other side near an edge of the
 * screen, so it is never cut off. Beside the target is preferred over below it: lists and forms
 * run down the screen, so a label to the side covers the least of the app.
 */
export function placeLabel(target: Point, screen: ScreenSize): LabelPlacement {
  const fitsOnRight = target.x + LABEL_GAP + LABEL_MAXIMUM_WIDTH <= screen.width;
  const fitsBelow = target.y + LABEL_GAP + LABEL_HEIGHT <= screen.height;
  return { side: fitsOnRight ? "right" : "left", vertical: fitsBelow ? "below" : "above" };
}
