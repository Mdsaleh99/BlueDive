import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { renderWithTheme } from "../test-utils";
import { NextStepControls } from "./NextStepControls";

describe("NextStepControls", () => {
  it("next_continues_and_stop_ends_the_run", async () => {
    const onNext = vi.fn();
    const onStop = vi.fn();
    renderWithTheme(<NextStepControls onNext={onNext} onStop={onStop} />);

    await userEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(onNext).toHaveBeenCalledTimes(1);
    expect(onStop).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(onStop).toHaveBeenCalledTimes(1);
  });
});
