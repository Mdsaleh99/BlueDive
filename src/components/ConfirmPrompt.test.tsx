import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { renderWithTheme as render } from "../test-utils";
import { ConfirmPrompt } from "./ConfirmPrompt";

const request = { command: "press ctrl+w", reason: "closes the window" };

describe("ConfirmPrompt", () => {
  it("shows what is being asked", () => {
    render(<ConfirmPrompt request={request} onAnswer={() => {}} />);
    expect(screen.getByText("closes the window")).toBeInTheDocument();
    expect(screen.getByText("press ctrl+w")).toBeInTheDocument();
  });

  it("reports approve and decline", async () => {
    const onAnswer = vi.fn();
    render(<ConfirmPrompt request={request} onAnswer={onAnswer} />);
    await userEvent.click(screen.getByRole("button", { name: "Approve" }));
    await userEvent.click(screen.getByRole("button", { name: "Decline and stop" }));
    expect(onAnswer).toHaveBeenNthCalledWith(1, true);
    expect(onAnswer).toHaveBeenNthCalledWith(2, false);
  });
});
