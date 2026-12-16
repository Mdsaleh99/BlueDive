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
