import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { isDriveConsented } from "./overlayCommands";
import { useDockRunMode } from "./useDockRunMode";

vi.mock("./overlayCommands", () => ({ isDriveConsented: vi.fn() }));

beforeEach(() => {
  vi.mocked(isDriveConsented).mockReset();
  vi.spyOn(console, "error").mockImplementation(() => {});
});

describe("useDockRunMode", () => {
  it("stays_in_dry_run_when_drive_was_never_agreed_to", async () => {
    vi.mocked(isDriveConsented).mockResolvedValue(false);
    const { result } = renderHook(() => useDockRunMode(true));
    await waitFor(() => expect(isDriveConsented).toHaveBeenCalled());

    act(() => result.current.toggleDrive());
    expect(result.current.isDriveAvailable).toBe(false);
    expect(result.current.mode).toBe("dry-run");
  });

  it("switches_to_drive_only_after_the_agreement_and_a_click", async () => {
    vi.mocked(isDriveConsented).mockResolvedValue(true);
    const { result } = renderHook(() => useDockRunMode(true));
    await waitFor(() => expect(result.current.isDriveAvailable).toBe(true));
    expect(result.current.mode).toBe("dry-run");

    act(() => result.current.toggleDrive());
    expect(result.current.mode).toBe("drive");
    act(() => result.current.toggleDrive());
    expect(result.current.mode).toBe("dry-run");
  });

  it("falls_back_to_dry_run_when_the_agreement_cannot_be_read", async () => {
    vi.mocked(isDriveConsented).mockRejectedValue(new Error("core unavailable"));
    const { result } = renderHook(() => useDockRunMode(true));
    await waitFor(() => expect(isDriveConsented).toHaveBeenCalled());
    act(() => result.current.toggleDrive());
    expect(result.current.mode).toBe("dry-run");
  });

  it("does_not_ask_the_core_while_the_dock_is_busy", () => {
    renderHook(() => useDockRunMode(false));
    expect(isDriveConsented).not.toHaveBeenCalled();
  });
});
