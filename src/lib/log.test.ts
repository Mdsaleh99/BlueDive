import { describe, expect, it } from "vitest";
import { appendCapped, describeEvent } from "./log";

describe("appendCapped", () => {
  it("keeps only the newest entries when the cap is exceeded", () => {
    let list: number[] = [];
    for (let i = 1; i <= 7; i++) list = appendCapped(list, i, 5);
    expect(list).toEqual([3, 4, 5, 6, 7]);
  });

  it("does not modify the original list", () => {
    const original = [1, 2];
    appendCapped(original, 3, 5);
    expect(original).toEqual([1, 2]);
  });
});

describe("describeEvent", () => {
  it("explains a simulated action", () => {
    expect(describeEvent({ type: "simulated", command: "click 5 5" })).toBe("Would do: click 5 5");
  });

  it("shows where the time of a turn went in readable units", () => {
    const line = describeEvent({
      type: "timing",
      step: 1,
      seeMs: 42,
      firstActionMs: 3700,
      planMs: 5700,
      actMs: 120,
      settleMs: 240,
    });
    expect(line).toBe(
      "Time: see 42 ms · first action 3.7 s · model done 5.7 s · acting 120 ms · settle 240 ms",
    );
  });

  it("sums a whole run up in one line", () => {
    expect(
      describeEvent({
        type: "summary",
        totalMs: 12000,
        firstActionMs: 4200,
        turns: 2,
        modelCalls: 3,
        usedModelForFirstAction: true,
      }),
    ).toBe("Last run: total 12.0 s · first action 4.2 s (model) · 2 turns · 3 model calls");
  });

  it("says a quick action used no model", () => {
    const line = describeEvent({
      type: "summary",
      totalMs: 320,
      firstActionMs: 300,
      turns: 0,
      modelCalls: 0,
      usedModelForFirstAction: false,
    });
    expect(line).toBe("Last run: total 320 ms · first action 300 ms (no model) · 0 turns · 0 model calls");
  });

  it("says so when a turn produced no action", () => {
    const line = describeEvent({ type: "timing", step: 2, seeMs: 10, firstActionMs: null, planMs: 900, actMs: 0, settleMs: 0 });
    expect(line).toContain("no action");
  });

  it("hides the planned list because each command is shown separately", () => {
    expect(describeEvent({ type: "planned", commands: ["click 1 1"] })).toBeNull();
  });

  it("describes why a run finished, including errors", () => {
    expect(describeEvent({ type: "finished", reason: { kind: "stopped" } })).toBe("Stopped.");
    expect(describeEvent({ type: "finished", reason: { kind: "modelError", detail: "HTTP 429" } })).toContain(
      "HTTP 429",
    );
  });
});
