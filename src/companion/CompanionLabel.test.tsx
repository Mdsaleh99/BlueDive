import { screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { renderWithTheme } from "../test-utils";
import { CompanionLabel } from "./CompanionLabel";
import type { CompanionAction } from "./companionAction";

const screenSize = { width: 1920, height: 1080 };
const target = { x: 500, y: 400 };

function renderLabel(action: CompanionAction) {
  return renderWithTheme(<CompanionLabel action={action} target={target} screen={screenSize} />);
}

describe("CompanionLabel", () => {
  it("shows_a_preview_with_would", () => {
    renderLabel({ kind: "click", x: 500, y: 400, label: "Click", isSimulated: true });
    expect(screen.getByText("Would click")).toBeInTheDocument();
  });

  it("shows_a_real_action_without_would", () => {
    renderLabel({ kind: "press", x: null, y: null, label: "Press ctrl+t", isSimulated: false });
    expect(screen.getByText("Press ctrl+t")).toBeInTheDocument();
  });
});
