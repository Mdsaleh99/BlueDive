import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { Api } from "../lib/api";
import { renderWithTheme as render } from "../test-utils";
import { Settings } from "./Settings";

function fakeApi(hasKey: boolean): Api {
  return {
    stopRun: vi.fn(),
    answerConfirm: vi.fn(),
    saveKey: vi.fn(async () => {}),
    hasKey: vi.fn(async () => hasKey),
    deleteKey: vi.fn(async () => {}),
    grantActingConsent: vi.fn(async () => {}),
    isActingConsented: vi.fn(async () => false),
  };
}

describe("Settings", () => {
  it("says when no key is saved", async () => {
    render(<Settings api={fakeApi(false)} />);
    expect(await screen.findByText("No key saved yet.")).toBeInTheDocument();
  });

  it("saves a key, clears the field, and never shows the key again", async () => {
    const api = fakeApi(false);
    render(<Settings api={api} />);
    const field = screen.getByLabelText("Gemini API key");
    await userEvent.type(field, "secret-key-123");
    await userEvent.click(screen.getByRole("button", { name: "Save key" }));
    expect(api.saveKey).toHaveBeenCalledWith("secret-key-123");
    expect(field).toHaveValue("");
    expect(screen.queryByText(/secret-key-123/)).not.toBeInTheDocument();
    expect(await screen.findByText("A key is saved.")).toBeInTheDocument();
  });

  it("cannot save an empty key", async () => {
    render(<Settings api={fakeApi(false)} />);
    expect(screen.getByRole("button", { name: "Save key" })).toBeDisabled();
  });

  it("lets the user remove a saved key", async () => {
    const api = fakeApi(true);
    render(<Settings api={api} />);
    await userEvent.click(await screen.findByRole("button", { name: "Remove key" }));
    expect(api.deleteKey).toHaveBeenCalled();
    expect(await screen.findByText("No key saved yet.")).toBeInTheDocument();
  });

  it("shows an error from the core instead of crashing", async () => {
    const api = fakeApi(false);
    api.saveKey = vi.fn(async () => {
      throw "Credential Manager unavailable";
    });
    render(<Settings api={api} />);
    await userEvent.type(screen.getByLabelText("Gemini API key"), "abc");
    await userEvent.click(screen.getByRole("button", { name: "Save key" }));
    expect(await screen.findByText("Credential Manager unavailable")).toBeInTheDocument();
  });
});
