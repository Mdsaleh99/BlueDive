import { Badge } from "@radix-ui/themes";
import { motion } from "motion/react";
import type { CSSProperties } from "react";
import type { CompanionAction } from "./companionAction";
import type { Point } from "./flight";
import { describeAction } from "./labelText";
import { LABEL_GAP, LABEL_MAXIMUM_WIDTH, placeLabel } from "./labelPlacement";

const FRAMING_COLOR = { wouldDo: "amber", instruction: "green", doing: "sky" } as const;

interface CompanionLabelProps {
  action: CompanionAction;
  /** Where the label points to: the action's place, or where the cursor last was. */
  target: Point;
  screen: { width: number; height: number };
}

/** The words next to the cursor: "Would click", "Type \"hello\"", "Press ctrl+t". */
export function CompanionLabel({ action, target, screen }: CompanionLabelProps) {
  const placement = placeLabel(target, screen);
  // The label's own box is moved with its size, so it stays beside the target whatever its width.
  const position: CSSProperties = {
    left: target.x,
    top: target.y,
    transform: `translate(${placement.side === "right" ? `${LABEL_GAP}px` : `calc(-100% - ${LABEL_GAP}px)`}, ${
      placement.vertical === "below" ? "8px" : "calc(-100% - 8px)"
    })`,
    maxWidth: LABEL_MAXIMUM_WIDTH,
  };

  return (
    <div className="companion-label" style={position}>
      <motion.div
        key={`${action.kind}-${action.label}-${action.framing}`}
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        transition={{ duration: 0.15 }}
      >
        {/* Amber means "only a preview", green means "you do this", and the sky blue of BlueDive
            means it is really happening. */}
        <Badge
          size="3"
          variant="solid"
          color={FRAMING_COLOR[action.framing]}
          highContrast
          radius="large"
          className="companion-label-text"
        >
          {describeAction(action)}
        </Badge>
      </motion.div>
    </div>
  );
}
