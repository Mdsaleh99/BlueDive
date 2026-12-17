import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { Mode } from "../lib/api";
import { renderWithTheme } from "../test-utils";
import { ModesOverview } from "./ModesOverview";

function renderOverview(options: { selectedMode?: Mode; isActingAllowed?: boolean; problem?: string | null } = {}) {
  const onChoose = vi.fn();
  renderWithTheme(
    <ModesOverview
      selectedMode={options.selectedMode ?? "dry-run"}
      isActingAllowed={options.isActingAllowed ?? false}
      problem={options.problem ?? null}
      onChoose={onChoose}
    />,
  );
  return onChoose;
}

describe("ModesOverview", () => {
  it("shows_the_four_modes_as_buttons_in_order", () => {
    renderOverview();
    const names = screen.getAllByRole("radio").map((button) => button.textContent ?? "");
    expect(names).toHaveLength(4);
    expect(names[0]).toContain("Preview only");
    expect(names[1]).toContain("Show me how");
    expect(names[2]).toContain("One step at a time");
    expect(names[3]).toContain("Do it for me");
  });

  it("marks_the_selected_mode", () => {
    renderOverview({ selectedMode: "guide" });
    expect(screen.getByRole("radio", { name: /Show me how/ })).toBeChecked();
    expect(screen.getByRole("radio", { name: /Preview only/ })).not.toBeChecked();
  });

  it("reports_the_mode_the_user_clicks", async () => {
    const onChoose = renderOverview();
    await userEvent.click(screen.getByRole("radio", { name: /Show me how/ }));
    expect(onChoose).toHaveBeenCalledWith("guide");
  });

  it("keeps_the_two_acting_modes_off_until_the_user_agreed", () => {
    renderOverview({ isActingAllowed: false });
    expect(screen.getByRole("radio", { name: /One step at a time/ })).toBeDisabled();
    expect(screen.getByRole("radio", { name: /Do it for me/ })).toBeDisabled();
    expect(screen.getByRole("radio", { name: /Show me how/ })).toBeEnabled();
  });

  it("turns_the_acting_modes_on_after_the_agreement", () => {
    renderOverview({ isActingAllowed: true });
    expect(screen.getByRole("radio", { name: /Do it for me/ })).toBeEnabled();
  });

  it("shows_why_the_core_refused_a_choice", () => {
    renderOverview({ problem: "Allow BlueDive to click and type in the dashboard first." });
    expect(screen.getByRole("alert")).toHaveTextContent("Allow BlueDive");
  });
});
