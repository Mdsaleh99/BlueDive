import { renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  deliverCoreEvent,
  resetFakeCoreEvents,
  settleSubscriptions,
  unlistenSpy,
} from "../lib/testCoreEvents";
import { COMPANION_ACTION_EVENT, COMPANION_FINISH_EVENT } from "./companionAction";
import { useCompanionActions } from "./useCompanionActions";

vi.mock("@tauri-apps/api/event", () => import("../lib/testCoreEvents").then((module) => module.fakeEventModule));

const clickAction = { kind: "click", x: 100, y: 200, label: "Click", framing: "wouldDo" };

beforeEach(() => {
  resetFakeCoreEvents();
  vi.spyOn(console, "error").mockImplementation(() => {});
});

describe("useCompanionActions", () => {
  it("shows_each_action_and_counts_it", async () => {
    const { result } = renderHook(() => useCompanionActions());
    await settleSubscriptions();
    expect(result.current.action).toBeNull();

    deliverCoreEvent(COMPANION_ACTION_EVENT, clickAction);
    expect(result.current.action).toEqual(clickAction);
    const firstSequence = result.current.sequence;

    // The same action again is still a new action.
    deliverCoreEvent(COMPANION_ACTION_EVENT, clickAction);
    expect(result.current.sequence).toBeGreaterThan(firstSequence);
  });

  it("finishing_clears_the_action", async () => {
    const { result } = renderHook(() => useCompanionActions());
    await settleSubscriptions();
    deliverCoreEvent(COMPANION_ACTION_EVENT, clickAction);
    deliverCoreEvent(COMPANION_FINISH_EVENT, null);
    expect(result.current.action).toBeNull();
  });

  it("ignores_a_malformed_action", async () => {
    const { result } = renderHook(() => useCompanionActions());
    await settleSubscriptions();
    deliverCoreEvent(COMPANION_ACTION_EVENT, { kind: "teleport", x: 1, y: 2, label: "x", framing: "wouldDo" });
    expect(result.current.action).toBeNull();
  });

  it("the_hook_cleans_up_its_listeners_on_unmount", async () => {
    const { unmount } = renderHook(() => useCompanionActions());
    await settleSubscriptions();
    unmount();
    expect(unlistenSpy).toHaveBeenCalledTimes(2);
  });
});
