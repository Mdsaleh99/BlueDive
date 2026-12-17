import { act, renderHook, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { renderWithTheme } from "../../test-utils";
import { MicrophoneTest } from "./MicrophoneTest";
import { fakeVoiceApi } from "./testVoiceApi";
import { useMicrophoneTest } from "./useMicrophoneTest";
import type { MicrophoneReport } from "./voiceApi";
import { deviceChoices } from "./voiceChoices";

function MicrophoneTestWithHook({ api }: { api: ReturnType<typeof fakeVoiceApi> }) {
  const microphoneTest = useMicrophoneTest(api);
  return <MicrophoneTest microphoneTest={microphoneTest} />;
}

describe("MicrophoneTest", () => {
  it("the_microphone_test_shows_the_level_and_the_verdict", async () => {
    let reportLevel: (level: number) => void = () => {};
    let finishTest: (report: MicrophoneReport) => void = () => {};
    const api = fakeVoiceApi({
      testMicrophone: vi.fn(
        (onLevel) =>
          new Promise<MicrophoneReport>((resolve) => {
            reportLevel = onLevel;
            finishTest = resolve;
          }),
      ),
    });
    renderWithTheme(<MicrophoneTestWithHook api={api} />);
    await userEvent.click(screen.getByRole("button", { name: "Test microphone" }));

    act(() => reportLevel(0.4));
    await waitFor(() =>
      expect(screen.getByRole("progressbar", { name: "Microphone level" })).toHaveAttribute("aria-valuenow", "40"),
    );

    act(() =>
      finishTest({
        deviceName: "Test microphone",
        soundArrives: true,
        peakLevel: 0.4,
        verdict: "Your microphone is working.",
      }),
    );
    expect(await screen.findByText("Your microphone is working.")).toBeInTheDocument();
  });

  it("the_microphone_test_stops_listening_when_the_page_closes", async () => {
    let reportLevel: (level: number) => void = () => {};
    let finishTest: (report: MicrophoneReport) => void = () => {};
    const api = fakeVoiceApi({
      testMicrophone: vi.fn(
        (onLevel) =>
          new Promise<MicrophoneReport>((resolve) => {
            reportLevel = onLevel;
            finishTest = resolve;
          }),
      ),
    });
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const { result, unmount } = renderHook(() => useMicrophoneTest(api));
    act(() => void result.current.runTest());
    unmount();

    // Late results from the core must not touch the page that is gone.
    reportLevel(0.9);
    await act(async () =>
      finishTest({ deviceName: "x", soundArrives: true, peakLevel: 0.9, verdict: "late" }),
    );
    expect(consoleError).not.toHaveBeenCalled();
    consoleError.mockRestore();
  });

  it("shows_a_failed_test_as_an_error", async () => {
    const api = fakeVoiceApi({
      testMicrophone: vi.fn(async () => {
        throw "No microphone was found.";
      }),
    });
    renderWithTheme(<MicrophoneTestWithHook api={api} />);
    await userEvent.click(screen.getByRole("button", { name: "Test microphone" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("No microphone was found.");
  });
});

describe("deviceChoices", () => {
  it("the_device_list_always_offers_the_system_default", () => {
    expect(deviceChoices([], null)[0]).toEqual({ value: "system-default", label: "System default" });
    const withDevices = deviceChoices([{ name: "USB Mic", isDefault: false }], null);
    expect(withDevices.map((choice) => choice.label)).toEqual(["System default", "USB Mic"]);
  });

  it("keeps_a_saved_microphone_that_is_not_plugged_in_and_marks_it", () => {
    const choices = deviceChoices([{ name: "Laptop Mic", isDefault: true }], "USB Mic");
    expect(choices[choices.length - 1]).toEqual({ value: "USB Mic", label: "USB Mic (not connected)" });
  });
});
