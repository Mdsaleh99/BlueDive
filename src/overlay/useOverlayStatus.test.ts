import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { OverlayStatus } from "./overlayStatus";
import { useOverlayStatus } from "./useOverlayStatus";

type StatusHandler = (event: { payload: unknown }) => void;

// A stand-in for Tauri's event system that lets a test deliver events and watch unsubscribing.
const eventSystem = vi.hoisted(() => ({
  handler: undefined as StatusHandler | undefined,
  unlisten: vi.fn(),
  finishSubscribing: undefined as (() => void) | undefined,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (_eventName: string, handler: StatusHandler) =>
    new Promise((resolve) => {
      eventSystem.handler = handler;
      eventSystem.finishSubscribing = () => resolve(eventSystem.unlisten);
    }),
}));

const workingStatus: OverlayStatus = {
  state: "working",
  detail: "Clicking",
  countdownSeconds: null,
 
};

/** Lets the pending `listen` promise resolve, as it does when Tauri answers. */
async function finishSubscribing(): Promise<void> {
  await act(async () => {
    eventSystem.finishSubscribing?.();
  });
}

function deliver(payload: unknown): void {
  act(() => eventSystem.handler?.({ payload }));
}

beforeEach(() => {
  eventSystem.handler = undefined;
  eventSystem.finishSubscribing = undefined;
  eventSystem.unlisten.mockClear();
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("useOverlayStatus", () => {
  it("starts out ready for a goal", () => {
    const { result } = renderHook(() => useOverlayStatus());
    expect(result.current?.state).toBe("ready");
  });

  it("shows the status the core sends", async () => {
    const { result } = renderHook(() => useOverlayStatus());
    await finishSubscribing();
    deliver(workingStatus);
    expect(result.current).toEqual(workingStatus);
  });

  it("ignores a malformed payload and reports it", async () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const { result } = renderHook(() => useOverlayStatus());
    await finishSubscribing();
    deliver({ state: "flying" });
    expect(result.current?.state).toBe("ready");
    expect(consoleError).toHaveBeenCalled();
  });

  it("stops listening when the Dock goes away", async () => {
    const { unmount } = renderHook(() => useOverlayStatus());
    await finishSubscribing();
    unmount();
    expect(eventSystem.unlisten).toHaveBeenCalledTimes(1);
  });

  it("cancels a subscription that finishes after the Dock has gone away", async () => {
    const { unmount } = renderHook(() => useOverlayStatus());
    unmount();
    await finishSubscribing();
    expect(eventSystem.unlisten).toHaveBeenCalledTimes(1);
  });

  it("clears a finished state after its delay", async () => {
    vi.useFakeTimers();
    const { result } = renderHook(() => useOverlayStatus());
    await finishSubscribing();
    deliver({ state: "done", detail: "Done", countdownSeconds: null });
    expect(result.current?.state).toBe("done");
    act(() => vi.advanceTimersByTime(3_000));
    expect(result.current).toBeNull();
  });

  it("keeps an active state on screen until something newer arrives", async () => {
    vi.useFakeTimers();
    const { result } = renderHook(() => useOverlayStatus());
    await finishSubscribing();
    deliver(workingStatus);
    act(() => vi.advanceTimersByTime(60_000));
    expect(result.current).toEqual(workingStatus);
  });
});
