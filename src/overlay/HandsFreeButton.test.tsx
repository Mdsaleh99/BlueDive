import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { renderWithTheme } from "../test-utils";
import { HandsFreeButton } from "./HandsFreeButton";

function renderButton(isOn: boolean) {
  const onStart = vi.fn();
  const onStop = vi.fn();
  renderWithTheme(<HandsFreeButton isOn={isOn} onStart={onStart} onStop={onStop} />);
  return { onStart, onStop, user: userEvent.setup() };
}

describe("HandsFreeButton", () => {
  it("a_single_click_while_off_does_not_start_hands_free", async () => {
    const { onStart, onStop, user } = renderButton(false);
    await user.click(screen.getByRole("button", { name: "Start hands-free listening" }));
    expect(onStart).not.toHaveBeenCalled();
    expect(onStop).not.toHaveBeenCalled();
  });

  it("a_single_click_while_off_shows_the_double_click_hint", async () => {
    const { user } = renderButton(false);
    await user.click(screen.getByRole("button", { name: "Start hands-free listening" }));
    expect((await screen.findAllByText("Double-click for hands-free")).length).toBeGreaterThan(0);
  });

  it("a_double_click_while_off_starts_hands_free", async () => {
    const { onStart, user } = renderButton(false);
    await user.dblClick(screen.getByRole("button", { name: "Start hands-free listening" }));
    expect(onStart).toHaveBeenCalledTimes(1);
  });

  it("one_click_while_on_stops_hands_free", async () => {
    const { onStart, onStop, user } = renderButton(true);
    await user.click(screen.getByRole("button", { name: "Stop hands-free listening" }));
    expect(onStop).toHaveBeenCalledTimes(1);
    expect(onStart).not.toHaveBeenCalled();
  });

  it("tells_assistive_technology_whether_it_is_on", () => {
    renderButton(true);
    expect(screen.getByRole("button", { name: "Stop hands-free listening" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });
});
