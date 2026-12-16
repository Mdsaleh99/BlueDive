import { screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { LogEntry } from "../hooks/useRun";
import { renderWithTheme as render } from "../test-utils";
import { ActionLog } from "./ActionLog";

describe("ActionLog", () => {
  it("shows a hint when empty", () => {
    render(<ActionLog entries={[]} />);
    expect(screen.getByText(/Nothing yet/)).toBeInTheDocument();
  });

  it("renders readable lines and skips events that are not worth showing", () => {
    const entries: LogEntry[] = [
      { id: 0, event: { type: "planned", commands: ["click 1 1"] } },
      { id: 1, event: { type: "simulated", command: "click 1 1" } },
      { id: 2, event: { type: "denied", command: "type \"rm -rf /\"", reason: "destructive" } },
    ];
    render(<ActionLog entries={entries} />);
    expect(screen.getAllByRole("listitem")).toHaveLength(2);
    expect(screen.getByText("Would do: click 1 1")).toBeInTheDocument();
    expect(screen.getByText(/Blocked \(destructive\)/)).toBeInTheDocument();
  });
});
