import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { Api, RunEvent } from "../lib/api";
import { LOG_CAPACITY } from "../lib/log";
import { useRun } from "./useRun";

/** A fake core that lets the test push events as if the agent produced them. */
function fakeApi() {
  let emit: (event: RunEvent) => void = () => {};
  const api: Api = {
    startRun: vi.fn(async (_goal, _mode, onEvent) => {
      emit = onEvent;
    }),
    stopRun: vi.fn(async () => {}),
    answerConfirm: vi.fn(async () => {}),
    saveKey: vi.fn(async () => {}),
    hasKey: vi.fn(async () => true),
    deleteKey: vi.fn(async () => {}),
    grantDriveConsent: vi.fn(async () => {}),
  };
  return { api, emit: (event: RunEvent) => emit(event) };
}

describe("useRun", () => {
  it("is running after start and idle after the finished event", async () => {
    const { api, emit } = fakeApi();
    const { result } = renderHook(() => useRun(api));
    await act(() => result.current.start("open notepad", "dry-run"));
    expect(result.current.running).toBe(true);
    act(() => emit({ type: "finished", reason: { kind: "stopped" } }));
    expect(result.current.running).toBe(false);
  });

  it("shows a confirmation request and clears it once answered", async () => {
    const { api, emit } = fakeApi();
    const { result } = renderHook(() => useRun(api));
    await act(() => result.current.start("goal", "drive"));
    act(() => emit({ type: "needsConfirm", command: "press ctrl+w", reason: "closes things" }));
    expect(result.current.confirm).toEqual({ command: "press ctrl+w", reason: "closes things" });
    act(() => result.current.answer(true));
    expect(api.answerConfirm).toHaveBeenCalledWith(true);
    expect(result.current.confirm).toBeNull();
  });

  it("never keeps more than the log capacity", async () => {
    const { api, emit } = fakeApi();
    const { result } = renderHook(() => useRun(api));
    await act(() => result.current.start("goal", "dry-run"));
    act(() => {
      for (let n = 0; n < LOG_CAPACITY + 50; n++) emit({ type: "step", n });
    });
    expect(result.current.entries).toHaveLength(LOG_CAPACITY);
  });

  it("reports a failure to start and is not left running", async () => {
    const { api } = fakeApi();
    api.startRun = vi.fn(async () => {
      throw "no API key";
    });
    const { result } = renderHook(() => useRun(api));
    await act(() => result.current.start("goal", "dry-run"));
    expect(result.current.error).toBe("no API key");
    expect(result.current.running).toBe(false);
  });

  it("stops a run that is still going when the component unmounts", async () => {
    const { api } = fakeApi();
    const { result, unmount } = renderHook(() => useRun(api));
    await act(() => result.current.start("goal", "dry-run"));
    unmount();
    expect(api.stopRun).toHaveBeenCalledTimes(1);
  });

  it("does not call stop on unmount when nothing is running", () => {
    const { api } = fakeApi();
    const { unmount } = renderHook(() => useRun(api));
    unmount();
    expect(api.stopRun).not.toHaveBeenCalled();
  });
});
