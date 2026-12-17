import { MotionConfig } from "motion/react";
import { CompanionCursor } from "./CompanionCursor";
import { useCompanionActions } from "./useCompanionActions";

/**
 * The page inside the companion window: a see-through surface the size of the screen where the
 * cursor flies to each action. It reacts only to what the core sends and holds no choices of its own.
 */
export function CompanionApp() {
  const { action, sequence } = useCompanionActions();

  return (
    <MotionConfig reducedMotion="user">
      <CompanionCursor action={action} sequence={sequence} />
    </MotionConfig>
  );
}
