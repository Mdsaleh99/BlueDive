import { describe, expect, it } from "vitest";
import { OVERLAY_STATES, isOverlayStatus, type OverlayStatus } from "./overlayStatus";
import {
  announcementFor,
  dismissDelayMilliseconds,
  formatElapsed,
  isStoppable,
  labelForState,
  toneForState,
  visibleDetail,
} from "./statusModel";

function statusWith(overrides: Partial<OverlayStatus>): OverlayStatus {
  return { state: "working", detail: "", countdownSeconds: null, ...overrides };
}

describe("isOverlayStatus", () => {
  it("accepts a well-formed status", () => {
    expect(isOverlayStatus(statusWith({ detail: "Clicking" }))).toBe(true);
    expect(isOverlayStatus(statusWith({ state: "needsYou", countdownSeconds: 30 }))).toBe(true);
  });

  it("rejects a state the interface does not know", () => {
    expect(
      isOverlayStatus({ state: "flying", detail: "", countdownSeconds: null }),
    ).toBe(false);
  });

  it("rejects values that are not objects", () => {
    for (const value of [null, undefined, "working", 42, []]) {
      expect(isOverlayStatus(value)).toBe(false);
    }
  });

  it("rejects a missing detail or a negative countdown", () => {
    expect(isOverlayStatus({ state: "working", countdownSeconds: null })).toBe(false);
    expect(isOverlayStatus(statusWith({ countdownSeconds: -1 }))).toBe(false);
  });
});

describe("state presentation", () => {
  it("has a label and a tone for every state", () => {
    for (const state of OVERLAY_STATES) {
      expect(labelForState(state)).not.toBe("");
      expect(["accent", "hold", "error", "done"]).toContain(toneForState(state));
    }
  });

  it("uses colour only for meaning", () => {
    expect(toneForState("working")).toBe("accent");
    expect(toneForState("needsYou")).toBe("hold");
    expect(toneForState("paused")).toBe("hold");
    expect(toneForState("error")).toBe("error");
    expect(toneForState("done")).toBe("done");
  });
});

describe("dismissDelayMilliseconds", () => {
  it("keeps the Dock while BlueDive is active or waiting", () => {
    for (const state of ["ready", "listening", "thinking", "working", "needsYou"] as const) {
      expect(dismissDelayMilliseconds(state)).toBeNull();
    }
  });

  it("lets the Dock leave after a finished state, and lingers longer on errors", () => {
    expect(dismissDelayMilliseconds("done")).toBe(3_000);
    expect(dismissDelayMilliseconds("paused")).toBe(3_000);
    expect(dismissDelayMilliseconds("error")).toBeGreaterThan(3_000);
  });
});

describe("formatElapsed", () => {
  it("shows minutes and zero-padded seconds", () => {
    expect(formatElapsed(0)).toBe("0:00");
    expect(formatElapsed(7)).toBe("0:07");
    expect(formatElapsed(75)).toBe("1:15");
    expect(formatElapsed(3_605)).toBe("60:05");
  });

  it("never shows a negative time", () => {
    expect(formatElapsed(-4)).toBe("0:00");
  });
});

describe("isStoppable", () => {
  it("offers Stop only while a run is going", () => {
    for (const state of ["listening", "thinking", "working", "needsYou"] as const) {
      expect(isStoppable(state)).toBe(true);
    }
    for (const state of ["ready", "paused", "error", "done"] as const) {
      expect(isStoppable(state)).toBe(false);
    }
  });
});

describe("visibleDetail", () => {
  it("drops a detail that only repeats the state word", () => {
    expect(visibleDetail(statusWith({ state: "thinking", detail: "Thinking" }))).toBe("");
    expect(visibleDetail(statusWith({ state: "thinking", detail: " thinking " }))).toBe("");
  });

  it("keeps a detail that says something more", () => {
    expect(visibleDetail(statusWith({ state: "thinking", detail: "Starting" }))).toBe("Starting");
    expect(visibleDetail(statusWith({ detail: "Clicking" }))).toBe("Clicking");
  });
});

describe("announcementFor", () => {
  it("reads the label and the detail", () => {
    expect(announcementFor(statusWith({ detail: "Clicking" }))).toBe("Working. Clicking");
  });

  it("does not repeat a detail that equals the label", () => {
    expect(announcementFor(statusWith({ state: "thinking", detail: "Thinking" }))).toBe("Thinking");
  });

  it("reads only the label when there is no detail", () => {
    expect(announcementFor(statusWith({ detail: "   " }))).toBe("Working");
  });
});
