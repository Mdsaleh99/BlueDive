import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startHandsFree, stopHandsFree } from "./overlayCommands";
import { OVERLAY_HANDS_FREE_EVENT } from "./overlayStatus";
import {
  deliverCoreEvent,
  resetFakeCoreEvents,
  settleSubscriptions,
  unlistenSpy,
} from "../lib/testCoreEvents";
import { useHandsFreeMode } from "./useHandsFreeMode";

vi.mock("@tauri-apps/api/event", () => import("../lib/testCoreEvents").then((module) => module.fakeEventModule));
vi.mock("./overlayCommands", () => ({
  startHandsFree: vi.fn(),
  stopHandsFree: vi.fn(),
}));

beforeEach(() => {
  resetFakeCoreEvents();
  vi.mocked(startHandsFree).mockReset().mockResolvedValue();
  vi.mocked(stopHandsFree).mockReset().mockResolvedValue();
  vi.spyOn(console, "error").mockImplementation(() => {});
});

describe("useHandsFreeMode", () => {
  it("starts_off_and_follows_the_cores_event", async () => {
    const { result } = renderHook(() => useHandsFreeMode());
    await settleSubscriptions();
    expect(result.current.isHandsFreeOn).toBe(false);

    deliverCoreEvent(OVERLAY_HANDS_FREE_EVENT, { isOn: true });
    expect(result.current.isHandsFreeOn).toBe(true);

    // The core turns it off by itself after a minute of silence.
    deliverCoreEvent(OVERLAY_HANDS_FREE_EVENT, { isOn: false });
    expect(result.current.isHandsFreeOn).toBe(false);
  });

  it("asks_the_core_to_start_and_to_stop", async () => {
    const { result } = renderHook(() => useHandsFreeMode());
    await settleSubscriptions();

    await act(() => result.current.startHandsFree());
    expect(startHandsFree).toHaveBeenCalledTimes(1);
    await act(() => result.current.stopHandsFree());
    expect(stopHandsFree).toHaveBeenCalledTimes(1);
    expect(result.current.problem).toBeNull();
  });

  it("reports_a_problem_in_plain_words_when_starting_fails", async () => {
    vi.mocked(startHandsFree).mockRejectedValue(new Error("refused"));
    const { result } = renderHook(() => useHandsFreeMode());
    await settleSubscriptions();

    await act(() => result.current.startHandsFree());
    expect(result.current.problem).toBe("Could not start hands-free listening.");
    expect(result.current.isHandsFreeOn).toBe(false);
  });

  it("clears_an_old_problem_on_the_next_attempt", async () => {
    vi.mocked(startHandsFree).mockRejectedValueOnce(new Error("refused"));
    const { result } = renderHook(() => useHandsFreeMode());
    await settleSubscriptions();

    await act(() => result.current.startHandsFree());
    expect(result.current.problem).not.toBeNull();
    await act(() => result.current.startHandsFree());
    expect(result.current.problem).toBeNull();
  });

  it("the_hooks_clean_up_their_listeners_on_unmount", async () => {
    const { unmount } = renderHook(() => useHandsFreeMode());
    await settleSubscriptions();
    unmount();
    expect(unlistenSpy).toHaveBeenCalledTimes(1);
  });
});
