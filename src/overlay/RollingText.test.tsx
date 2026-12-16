import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { RollingText } from "./RollingText";

describe("RollingText", () => {
  it("shows the text it is given", () => {
    const { container } = render(<RollingText text="Needs you" />);
    expect(container.textContent).toBe("Needs you");
  });

  it("replaces the text when it changes", () => {
    const { container, rerender } = render(<RollingText text="Thinking" />);
    rerender(<RollingText text="Working" />);
    expect(container.textContent).toContain("Working");
  });

  it("is hidden from screen readers, which hear the Dock's live region instead", () => {
    const { container } = render(<RollingText text="Working" />);
    expect(container.firstElementChild).toHaveAttribute("aria-hidden", "true");
  });
});
