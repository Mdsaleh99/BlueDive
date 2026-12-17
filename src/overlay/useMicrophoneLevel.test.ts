import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { OVERLAY_LEVEL_EVENT } from "./overlayStatus";
import {
  deliverCoreEvent,
  resetFakeCoreEvents,
  settleSubscriptions,
  unlistenSpy,
} from "../lib/testCoreEvents";
import { clampLevel, smoothLevel, useMicrophoneLevel } from "./useMicrophoneLevel";

vi.mock("@tauri-apps/api/event", () => import("../lib/testCoreEvents").then((module) => module.fakeEventModule));

beforeEach(() => resetFakeCoreEvents());
afterEach(() => vi.useRealTimers());

describe("the level hook", () => {
  it("the_level_hook_smooths_and_clamps_values", async () => {
    const { result } = renderHook(() => useMicrophoneLevel());
    await settleSubscriptions();

    deliverCoreEvent(OVERLAY_LEVEL_EVENT, { level: 5 });
    expect(result.current).toBeGreaterThan(0.5);
    expect(result.current).toBeLessThanOrEqual(1);

    const afterLoud = result.current;
    deliverCoreEvent(OVERLAY_LEVEL_EVENT, { level: 0 });
    expect(result.current).toBeLessThan(afterLoud);
    expect(result.current).toBeGreaterThan(0.5 * afterLoud);
  });

  it("falls_back_to_silence_when_no_level_arrives_any_more", async () => {
    vi.useFakeTimers();
    const { result } = renderHook(() => useMicrophoneLevel());
    await settleSubscriptions();

    deliverCoreEvent(OVERLAY_LEVEL_EVENT, { level: 0.8 });
    expect(result.current).toBeGreaterThan(0);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(500);
    });
    expect(result.current).toBe(0);
  });

  it("ignores_a_malformed_level_event", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const { result } = renderHook(() => useMicrophoneLevel());
    await settleSubscriptions();
    deliverCoreEvent(OVERLAY_LEVEL_EVENT, { level: "loud" });
    expect(result.current).toBe(0);
  });

  it("the_hooks_clean_up_their_timers_and_listeners_on_unmount", async () => {
    vi.useFakeTimers();
    const { result, unmount } = renderHook(() => useMicrophoneLevel());
    await settleSubscriptions();
    deliverCoreEvent(OVERLAY_LEVEL_EVENT, { level: 0.8 });
    expect(result.current).toBeGreaterThan(0);

    unmount();
    expect(unlistenSpy).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe("level maths", () => {
  it("clamps_values_into_zero_to_one_and_treats_garbage_as_silence", () => {
    expect(clampLevel(-3)).toBe(0);
    expect(clampLevel(7)).toBe(1);
    expect(clampLevel(0.4)).toBe(0.4);
    expect(clampLevel(Number.NaN)).toBe(0);
    expect(clampLevel(Number.POSITIVE_INFINITY)).toBe(0);
  });

  it("rises_faster_than_it_falls", () => {
    const rise = smoothLevel(0, 1);
    const fall = 1 - smoothLevel(1, 0);
    expect(rise).toBeGreaterThan(fall);
  });
});
