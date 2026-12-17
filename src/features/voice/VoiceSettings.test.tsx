import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { renderWithTheme } from "../../test-utils";
import { VoiceSettings } from "./VoiceSettings";
import { defaultSettings, fakeVoiceApi } from "./testVoiceApi";
import { vi } from "vitest";

describe("VoiceSettings consent", () => {
  it("choosing_cloud_asks_for_consent_first", async () => {
    const api = fakeVoiceApi();
    renderWithTheme(<VoiceSettings api={api} />);
    await userEvent.click(await screen.findByRole("radio", { name: "Gemini" }));

    expect(await screen.findByText(/sent to Google, using your Gemini key/)).toBeInTheDocument();
    // Nothing is saved until the user agrees.
    expect(api.saveSettings).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole("button", { name: "Yes, send my voice to Google" }));
    expect(api.saveSettings).toHaveBeenCalledWith({
      ...defaultSettings,
      engine: "cloud",
      hasAcceptedCloudConsent: true,
    });
  });

  it("declining_consent_keeps_the_local_engine", async () => {
    const api = fakeVoiceApi();
    renderWithTheme(<VoiceSettings api={api} />);
    await userEvent.click(await screen.findByRole("radio", { name: "Gemini" }));
    await userEvent.click(await screen.findByRole("button", { name: "No, keep it on this computer" }));

    expect(api.saveSettings).not.toHaveBeenCalled();
    expect(screen.getByRole("radio", { name: "This computer" })).toBeChecked();
  });

  it("choosing_cloud_after_consent_does_not_ask_again", async () => {
    const api = fakeVoiceApi({
      getSettings: vi.fn(async () => ({ ...defaultSettings, hasAcceptedCloudConsent: true })),
    });
    renderWithTheme(<VoiceSettings api={api} />);
    await userEvent.click(await screen.findByRole("radio", { name: "Gemini" }));

    expect(screen.queryByText(/sent to Google, using your Gemini key/)).not.toBeInTheDocument();
    expect(api.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ engine: "cloud", hasAcceptedCloudConsent: true }),
    );
  });

  it("turning_on_cloud_in_hands_free_asks_for_consent_first", async () => {
    const api = fakeVoiceApi();
    renderWithTheme(<VoiceSettings api={api} />);
    await userEvent.click(await screen.findByRole("switch", { name: "Allow Gemini in hands-free mode" }));

    expect(await screen.findByText(/sent to Google, using your Gemini key/)).toBeInTheDocument();
    expect(api.saveSettings).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole("button", { name: "Yes, send my voice to Google" }));
    expect(api.saveSettings).toHaveBeenCalledWith({
      ...defaultSettings,
      allowCloudInHandsFree: true,
      hasAcceptedCloudConsent: true,
    });
  });

  it("a_refused_save_goes_back_to_the_saved_choice_and_says_why", async () => {
    const api = fakeVoiceApi({
      getSettings: vi.fn(async () => ({ ...defaultSettings, hasAcceptedCloudConsent: true })),
      saveSettings: vi.fn(async () => {
        throw "Could not write the settings file.";
      }),
    });
    renderWithTheme(<VoiceSettings api={api} />);
    await userEvent.click(await screen.findByRole("radio", { name: "Gemini" }));

    expect(await screen.findByText("Could not write the settings file.")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "This computer" })).toBeChecked();
  });

  it("explains_the_first_choice_when_nothing_is_set_up", async () => {
    renderWithTheme(<VoiceSettings api={fakeVoiceApi()} />);
    expect(await screen.findByText(/Choose how BlueDive hears you/)).toBeInTheDocument();
  });
});
