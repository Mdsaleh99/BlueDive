import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";

/**
 * Follows one kind of event the Rust core sends to the Dock.
 *
 * The payload crosses a process boundary, so it is checked with `isPayload` before it is trusted;
 * a malformed one is logged and ignored. `onPayload` may change on every render without the
 * subscription being redone: the latest one is always the one called.
 *
 * @param eventName - The Tauri event to listen for.
 * @param isPayload - A type guard that says whether a decoded payload is well formed.
 * @param onPayload - Called with each well-formed payload.
 */
export function useCoreEvent<Payload>(
  eventName: string,
  isPayload: (value: unknown) => value is Payload,
  onPayload: (payload: Payload) => void,
): void {
  const latestOnPayload = useRef(onPayload);
  useEffect(() => {
    latestOnPayload.current = onPayload;
  }, [onPayload]);

  useEffect(() => {
    // Set to false by the cleanup. It covers the Dock closing before `listen` has finished: the
    // late subscription must then be cancelled at once.
    let isSubscribed = true;
    let stopListening: UnlistenFn | undefined;

    async function subscribe(): Promise<void> {
      try {
        const unlisten = await listen<unknown>(eventName, (event) => {
          if (isPayload(event.payload)) {
            latestOnPayload.current(event.payload);
          } else {
            // The payload is left out of the log on purpose: for the transcript event it would be the user's words.
            console.error(`Ignored a malformed "${eventName}" event.`);
          }
        });
        if (isSubscribed) {
          stopListening = unlisten;
        } else {
          unlisten();
        }
      } catch (subscribeError) {
        console.error(`Could not listen for "${eventName}" events:`, subscribeError);
      }
    }

    // `subscribe` handles its own errors, so the returned promise never rejects.
    void subscribe();

    return () => {
      isSubscribed = false;
      stopListening?.();
    };
  }, [eventName, isPayload]);
}
