import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { renderWithTheme as render } from "../test-utils";
import { ConsentDialog } from "./ConsentDialog";

describe("ConsentDialog", () => {
  it("cannot be accepted until the checkbox is ticked", async () => {
    const onAccept = vi.fn();
    render(<ConsentDialog onAccept={onAccept} onCancel={() => {}} />);
    const enable = screen.getByRole("button", { name: "Allow BlueDive to act" });
    expect(enable).toBeDisabled();
    await userEvent.click(screen.getByRole("checkbox"));
    await userEvent.click(enable);
    expect(onAccept).toHaveBeenCalledTimes(1);
  });

  it("can be cancelled", async () => {
    const onCancel = vi.fn();
    render(<ConsentDialog onAccept={() => {}} onCancel={onCancel} />);
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalled();
  });
});
