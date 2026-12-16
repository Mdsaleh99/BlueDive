import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useCountdown } from "./useCountdown";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("useCountdown", () => {
  it("has no countdown when there is no time limit", () => {
    const { result } = renderHook(() => useCountdown(null, "first"));
    expect(result.current).toBeNull();
  });

  it("starts at the full time and counts down in whole seconds", () => {
    const { result } = renderHook(() => useCountdown(30, "first"));
    expect(result.current).toBe(30);
    act(() => vi.advanceTimersByTime(10_000));
    expect(result.current).toBe(20);
  });

  it("stops at zero instead of going negative", () => {
    const { result } = renderHook(() => useCountdown(3, "first"));
    act(() => vi.advanceTimersByTime(60_000));
    expect(result.current).toBe(0);
  });

  it("starts again when the restart token changes", () => {
    const { result, rerender } = renderHook(({ token }) => useCountdown(30, token), {
      initialProps: { token: "first" },
    });
    act(() => vi.advanceTimersByTime(20_000));
    expect(result.current).toBe(10);
    rerender({ token: "second" });
    expect(result.current).toBe(30);
  });

  it("stops its timer when the component goes away", () => {
    const { unmount } = renderHook(() => useCountdown(30, "first"));
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
