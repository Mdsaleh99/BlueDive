/**
 * A stand-in for Tauri's event system, shared by the tests of every hook that follows the core's events.
 *
 * A test file mounts it with:
 *
 *     vi.mock("@tauri-apps/api/event", () => import("../lib/testCoreEvents").then((m) => m.fakeEventModule));
 */
import { act } from "@testing-library/react";
import { vi } from "vitest";

type EventHandler = (event: { payload: unknown }) => void;

const handlersByEventName = new Map<string, EventHandler>();

/** Called when a hook stops listening, so tests can check that nothing is left behind. */
export const unlistenSpy = vi.fn();

export const fakeEventModule = {
  listen: (eventName: string, handler: EventHandler) => {
    handlersByEventName.set(eventName, handler);
    return Promise.resolve(unlistenSpy);
  },
};

/** Delivers an event to whichever hook is listening for it. */
export function deliverCoreEvent(eventName: string, payload: unknown): void {
  act(() => handlersByEventName.get(eventName)?.({ payload }));
}

/** Lets pending `listen` promises resolve, as they do when Tauri answers. */
export async function settleSubscriptions(): Promise<void> {
  await act(async () => {});
}

/** Forgets every subscription. Call it before each test. */
export function resetFakeCoreEvents(): void {
  handlersByEventName.clear();
  unlistenSpy.mockClear();
}
