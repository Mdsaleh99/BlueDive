import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { renderWithTheme as render } from "../test-utils";
import { CommandBar } from "./CommandBar";

const noop = () => {};

describe("CommandBar", () => {
  it("submits the trimmed goal", async () => {
    const onRun = vi.fn();
    render(<CommandBar running={false} mode="dry-run" onModeChange={noop} onRun={onRun} onStop={noop} />);
    await userEvent.type(screen.getByLabelText("What should BlueDive do?"), "  open notepad  ");
    await userEvent.click(screen.getByRole("button", { name: "Run" }));
    expect(onRun).toHaveBeenCalledWith("open notepad");
  });

  it("cannot run an empty goal", () => {
    render(<CommandBar running={false} mode="dry-run" onModeChange={noop} onRun={noop} onStop={noop} />);
    expect(screen.getByRole("button", { name: "Run" })).toBeDisabled();
  });

  it("shows Stop while running and calls onStop", async () => {
    const onStop = vi.fn();
    render(<CommandBar running mode="drive" onModeChange={noop} onRun={noop} onStop={onStop} />);
    await userEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(onStop).toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: "Run" })).not.toBeInTheDocument();
  });

  it("reports mode changes", async () => {
    const onModeChange = vi.fn();
    render(<CommandBar running={false} mode="dry-run" onModeChange={onModeChange} onRun={noop} onStop={noop} />);
    await userEvent.click(screen.getByRole("radio", { name: "Do it for me" }));
    expect(onModeChange).toHaveBeenCalledWith("drive");
  });

  it("says_in_plain_words_what_the_chosen_mode_does", () => {
    render(<CommandBar running={false} mode="guide" onModeChange={noop} onRun={noop} onStop={noop} />);
    expect(screen.getByText("Points at each step and says what to do. You do it, then press Next. Touches nothing.")).toBeInTheDocument();
  });
});
