import { render, screen } from "@testing-library/react";
import { animate, useReducedMotion } from "motion/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CompanionCursor } from "./CompanionCursor";
import type { CompanionAction } from "./companionAction";

// The real animation clock is not what is being tested: what matters is when the cursor starts
// a flight, from where, and that it stops the old one.
vi.mock("motion/react", async (importOriginal) => ({
  ...(await importOriginal<typeof import("motion/react")>()),
  animate: vi.fn(),
  useReducedMotion: vi.fn(),
}));

const stopFlight = vi.fn();

const clickAt = (x: number, y: number): CompanionAction => ({
  kind: "click",
  x,
  y,
  label: "Click",
  framing: "wouldDo",
});

beforeEach(() => {
  stopFlight.mockReset();
  vi.mocked(animate).mockReset().mockReturnValue({ stop: stopFlight } as never);
  vi.mocked(useReducedMotion).mockReturnValue(false);
});

describe("CompanionCursor", () => {
  it("shows_nothing_before_the_first_action", () => {
    render(<CompanionCursor action={null} sequence={0} />);
    expect(screen.queryByTestId("companion-cursor")).not.toBeInTheDocument();
  });

  it("flies_to_the_place_of_an_action", () => {
    render(<CompanionCursor action={clickAt(300, 400)} sequence={1} />);
    expect(screen.getByTestId("companion-cursor")).toBeInTheDocument();
    expect(animate).toHaveBeenCalledTimes(1);
  });

  it("a_new_action_stops_the_flight_that_is_still_going", () => {
    const { rerender } = render(<CompanionCursor action={clickAt(300, 400)} sequence={1} />);
    rerender(<CompanionCursor action={clickAt(900, 100)} sequence={2} />);
    expect(stopFlight).toHaveBeenCalledTimes(1);
    expect(animate).toHaveBeenCalledTimes(2);
  });

  it("finishing_clears_the_cursor_and_stops_the_flight", () => {
    const { rerender } = render(<CompanionCursor action={clickAt(300, 400)} sequence={1} />);
    rerender(<CompanionCursor action={null} sequence={2} />);
    expect(screen.queryByTestId("companion-cursor")).not.toBeInTheDocument();
    expect(stopFlight).toHaveBeenCalledTimes(1);
  });

  it("reduced_motion_jumps_without_a_trail", () => {
    vi.mocked(useReducedMotion).mockReturnValue(true);
    const { container } = render(<CompanionCursor action={clickAt(300, 400)} sequence={1} />);
    expect(animate).not.toHaveBeenCalled();
    expect(container.querySelector(".companion-trail-dot")).toBeNull();
    expect(screen.getByTestId("companion-cursor")).toBeInTheDocument();
  });

  it("an_action_without_a_place_leaves_the_cursor_where_it_is", () => {
    const keyPress: CompanionAction = { kind: "press", x: null, y: null, label: "Press ctrl+t", framing: "wouldDo" };
    render(<CompanionCursor action={keyPress} sequence={1} />);
    expect(animate).not.toHaveBeenCalled();
    expect(screen.getByTestId("companion-cursor")).toBeInTheDocument();
  });

  it("only_clicks_get_a_ripple", () => {
    const click = render(<CompanionCursor action={clickAt(10, 10)} sequence={1} />);
    expect(click.container.querySelector(".companion-ripple")).not.toBeNull();
    click.unmount();

    const scroll = render(<CompanionCursor action={{ ...clickAt(10, 10), kind: "scroll" }} sequence={1} />);
    expect(scroll.container.querySelector(".companion-ripple")).toBeNull();
  });
});
