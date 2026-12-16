import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import {
  OVERLAY_STATUS_EVENT,
  READY_STATUS,
  isOverlayStatus,
  type OverlayStatus,
} from "./overlayStatus";
import { dismissDelayMilliseconds } from "./statusModel";

/**
 * Follows the status updates the Rust core sends to the Dock.
 *
 * Returns the current status, or `null` when the Dock has nothing to show. The Dock starts out
 * ready for a goal, because its window may be shown before the first update arrives. A finished state
 * (done, paused, error) clears itself after a short delay so the Dock can leave the screen.
 */
export function useOverlayStatus(): OverlayStatus | null {
  const [status, setStatus] = useState<OverlayStatus | null>(READY_STATUS);

  // Subscribe to updates from the core, and unsubscribe when the Dock goes away.
  useEffect(() => {
    // Set to false by the cleanup. It covers the case where the Dock is closed before
    // `listen` has finished: the late subscription must then be cancelled at once.
    let isSubscribed = true;
    let stopListening: UnlistenFn | undefined;

    async function subscribe(): Promise<void> {
      try {
        const unlisten = await listen<unknown>(OVERLAY_STATUS_EVENT, (event) => {
          if (isOverlayStatus(event.payload)) {
            setStatus(event.payload);
          } else {
            console.error("Ignored a malformed overlay status:", event.payload);
          }
        });
        if (isSubscribed) {
          stopListening = unlisten;
        } else {
          unlisten();
        }
      } catch (subscribeError) {
        console.error("Could not listen for overlay status updates:", subscribeError);
      }
    }

    // `subscribe` handles its own errors, so the returned promise never rejects.
    void subscribe();

    return () => {
      isSubscribed = false;
      stopListening?.();
    };
  }, []);

  // Clear a finished state after its delay. A newer status cancels the pending timer.
  useEffect(() => {
    if (status === null) return;
    const delay = dismissDelayMilliseconds(status.state);
    if (delay === null) return;
    const timerId = window.setTimeout(() => setStatus(null), delay);
    return () => window.clearTimeout(timerId);
  }, [status]);

  return status;
}
