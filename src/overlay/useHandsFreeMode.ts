import { useCallback, useState } from "react";
import { startHandsFree, stopHandsFree } from "./overlayCommands";
import { OVERLAY_HANDS_FREE_EVENT, isHandsFreePayload } from "./overlayStatus";
import { useCoreEvent } from "../lib/useCoreEvent";

export interface HandsFreeMode {
  /** True while the microphone is open and waiting for the wake word. */
  isHandsFreeOn: boolean;
  startHandsFree: () => Promise<void>;
  stopHandsFree: () => Promise<void>;
  /** Why the last attempt to start or stop failed, in plain words, or `null`. */
  problem: string | null;
}

/**
 * Follows hands-free listening. The core is the source of truth: it also turns hands-free off by
 * itself (after a minute of silence, or when the microphone is lost), so the button follows the
 * core's event instead of guessing from clicks.
 */
export function useHandsFreeMode(): HandsFreeMode {
  const [isHandsFreeOn, setIsHandsFreeOn] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  useCoreEvent(OVERLAY_HANDS_FREE_EVENT, isHandsFreePayload, (payload) => {
    setIsHandsFreeOn(payload.isOn);
  });

  const start = useCallback(async () => {
    try {
      setProblem(null);
      await startHandsFree();
    } catch (startError) {
      console.error("Could not start hands-free listening:", startError);
      setProblem("Could not start hands-free listening.");
    }
  }, []);

  const stop = useCallback(async () => {
    try {
      setProblem(null);
      await stopHandsFree();
    } catch (stopError) {
      console.error("Could not stop hands-free listening:", stopError);
      setProblem("Could not stop hands-free listening. Press Esc twice.");
    }
  }, []);

  return { isHandsFreeOn, startHandsFree: start, stopHandsFree: stop, problem };
}
