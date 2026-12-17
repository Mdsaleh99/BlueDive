import { MotionConfig } from "motion/react";
import { useRef } from "react";
import { CompanionCursor } from "./CompanionCursor";
import { CompanionLabel } from "./CompanionLabel";
import type { Point } from "./flight";
import { useCompanionActions } from "./useCompanionActions";

/**
 * The page inside the companion window: a see-through surface the size of the screen where the
 * cursor flies to each action and a label says what it is. It reacts only to what the core
 * sends and holds no choices of its own.
 */
export function CompanionApp() {
  const { action, sequence } = useCompanionActions();
  // An action with no place on screen (typing, a key press) is labelled where the cursor last was.
  const lastPlaceRef = useRef<Point>({ x: window.innerWidth / 2, y: window.innerHeight / 2 });
  if (action !== null && action.x !== null && action.y !== null) {
    lastPlaceRef.current = { x: action.x, y: action.y };
  }

  return (
    <MotionConfig reducedMotion="user">
      <CompanionCursor action={action} sequence={sequence} />
      {action !== null && (
        <CompanionLabel
          action={action}
          target={lastPlaceRef.current}
          screen={{ width: window.innerWidth, height: window.innerHeight }}
        />
      )}
    </MotionConfig>
  );
}
