import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Api } from "../lib/api";
import { LOG_CAPACITY } from "../lib/log";
import { deliverCoreEvent, resetFakeCoreEvents, settleSubscriptions } from "../lib/testCoreEvents";
import { RUN_EVENT, useRun } from "./useRun";

vi.mock("@tauri-apps/api/event", () => import("../lib/testCoreEvents").then((module) => module.fakeEventModule));

function fakeApi(): Pick<Api, "stopRun" | "answerConfirm"> {
  return {
    stopRun: vi.fn(async () => {}),
    answerConfirm: vi.fn(async () => {}),
  };
}

async function mountRun(api = fakeApi()) {
  const mounted = renderHook(() => useRun(api));
  await settleSubscriptions();
  return { ...mounted, api };
}

beforeEach(() => {
  resetFakeCoreEvents();
  vi.spyOn(console, "error").mockImplementation(() => {});
});

describe("useRun", () => {
  it("is running from the first event and idle after the finished event", async () => {
    const { result } = await mountRun();
    expect(result.current.running).toBe(false);
    act(() => deliverCoreEvent(RUN_EVENT, { type: "step", n: 1 }));
    expect(result.current.running).toBe(true);
    act(() => deliverCoreEvent(RUN_EVENT, { type: "finished", reason: { kind: "stopped" } }));
    expect(result.current.running).toBe(false);
  });

  it("starts a fresh log when a new run begins", async () => {
    const { result } = await mountRun();
    act(() => deliverCoreEvent(RUN_EVENT, { type: "step", n: 1 }));
    act(() => deliverCoreEvent(RUN_EVENT, { type: "finished", reason: { kind: "stopped" } }));
    expect(result.current.entries).toHaveLength(2);
    act(() => deliverCoreEvent(RUN_EVENT, { type: "step", n: 1 }));
    expect(result.current.entries).toHaveLength(1);
  });

  it("shows a confirmation request and clears it once answered", async () => {
    const { result, api } = await mountRun();
    act(() =>
      deliverCoreEvent(RUN_EVENT, { type: "needsConfirm", command: "press ctrl+w", reason: "closes things" }),
    );
    expect(result.current.confirm).toEqual({ command: "press ctrl+w", reason: "closes things" });
    await act(() => result.current.answer(true));
    expect(api.answerConfirm).toHaveBeenCalledWith(true);
    expect(result.current.confirm).toBeNull();
  });

  it("never keeps more than the log capacity", async () => {
    const { result } = await mountRun();
    act(() => {
      for (let n = 0; n < LOG_CAPACITY + 50; n++) deliverCoreEvent(RUN_EVENT, { type: "step", n });
    });
    expect(result.current.entries).toHaveLength(LOG_CAPACITY);
  });

  it("ignores a payload that is not a run event", async () => {
    const { result } = await mountRun();
    act(() => deliverCoreEvent(RUN_EVENT, { nothing: "useful" }));
    expect(result.current.entries).toHaveLength(0);
    expect(result.current.running).toBe(false);
  });

  it("shows a failure to stop instead of swallowing it", async () => {
    const api = fakeApi();
    api.stopRun = vi.fn(async () => {
      throw new Error("core unavailable");
    });
    const { result } = await mountRun(api);
    await act(() => result.current.stop());
    expect(result.current.error).toContain("Could not stop the run");
  });

  it("leaves a run going when the dashboard closes, because the Dock owns it", async () => {
    const { unmount, api } = await mountRun();
    act(() => deliverCoreEvent(RUN_EVENT, { type: "step", n: 1 }));
    unmount();
    expect(api.stopRun).not.toHaveBeenCalled();
  });
});
