import { useState } from "react";
import { useCoreEvent } from "../lib/useCoreEvent";
import {
  COMPANION_ACTION_EVENT,
  COMPANION_FINISH_EVENT,
  type CompanionAction,
  isCompanionAction,
} from "./companionAction";

export interface CompanionActions {
  /** The action being shown now, or `null` when the run is over. */
  action: CompanionAction | null;
  /** Counts every change, so two identical actions in a row are still two actions. */
  sequence: number;
}

function isFinishPayload(value: unknown): value is null {
  return value === null;
}

/** Follows the actions the core sends to the companion window, and the end of the run. */
export function useCompanionActions(): CompanionActions {
  const [current, setCurrent] = useState<CompanionActions>({ action: null, sequence: 0 });

  useCoreEvent(COMPANION_ACTION_EVENT, isCompanionAction, (action) => {
    setCurrent((previous) => ({ action, sequence: previous.sequence + 1 }));
  });
  useCoreEvent(COMPANION_FINISH_EVENT, isFinishPayload, () => {
    setCurrent((previous) => ({ action: null, sequence: previous.sequence + 1 }));
  });

  return current;
}
