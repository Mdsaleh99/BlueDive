import { act, renderHook, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { renderWithTheme } from "../../test-utils";
import { ModelManager } from "./ModelManager";
import { parakeet, whisperBase, fakeVoiceApi } from "./testVoiceApi";
import { useVoiceModels } from "./useVoiceModels";
import type { DownloadProgress } from "./voiceApi";

/** Renders the manager together with the hook that feeds it, as the settings page does. */
function ModelManagerWithHook({ api }: { api: ReturnType<typeof fakeVoiceApi> }) {
  const voiceModels = useVoiceModels(api);
  return <ModelManager voiceModels={voiceModels} />;
}

describe("ModelManager", () => {
  it("the_model_list_shows_size_languages_and_licence", async () => {
    renderWithTheme(<ModelManagerWithHook api={fakeVoiceApi()} />);
    expect(await screen.findByText("Parakeet v3")).toBeInTheDocument();
    expect(screen.getByText(/25 European languages/)).toBeInTheDocument();
    expect(screen.getByText(/667 MB/)).toBeInTheDocument();
    expect(screen.getByText(/Licence: CC-BY-4.0/)).toBeInTheDocument();
  });

  it("download_shows_progress_and_cancel", async () => {
    let reportProgress: (progress: DownloadProgress) => void = () => {};
    let finishDownload: () => void = () => {};
    const api = fakeVoiceApi({
      downloadModel: vi.fn(
        (_modelId, onProgress) =>
          new Promise<void>((resolve) => {
            reportProgress = onProgress;
            finishDownload = resolve;
          }),
      ),
    });
    renderWithTheme(<ModelManagerWithHook api={api} />);
    const downloadButtons = await screen.findAllByRole("button", { name: "Download" });
    await userEvent.click(downloadButtons[0]);

    const progressBar = await screen.findByRole("progressbar", { name: "Downloading Whisper Base" });
    act(() => reportProgress({ modelId: "whisper-base", downloadedBytes: 28_500_000, totalBytes: 57_000_000 }));
    await waitFor(() => expect(progressBar).toHaveAttribute("aria-valuenow", "50"));

    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(api.cancelDownload).toHaveBeenCalledWith("whisper-base");
    act(() => finishDownload());
  });

  it("a_cancelled_download_shows_no_error", async () => {
    let failDownload: (reason: unknown) => void = () => {};
    const api = fakeVoiceApi({
      downloadModel: vi.fn(
        () =>
          new Promise<void>((_resolve, reject) => {
            failDownload = reject;
          }),
      ),
    });
    const { result } = renderHook(() => useVoiceModels(api));
    await waitFor(() => expect(result.current.models).toHaveLength(2));

    act(() => void result.current.startDownload("whisper-base"));
    await act(() => result.current.cancelDownload("whisper-base"));
    await act(async () => failDownload("Download cancelled."));
    expect(result.current.error).toBeNull();
  });

  it("a_failed_download_shows_why", async () => {
    const api = fakeVoiceApi({
      downloadModel: vi.fn(async () => {
        throw "No internet connection.";
      }),
    });
    renderWithTheme(<ModelManagerWithHook api={api} />);
    await userEvent.click((await screen.findAllByRole("button", { name: "Download" }))[0]);
    expect(await screen.findByRole("alert")).toHaveTextContent("No internet connection.");
  });

  it("remove_updates_the_list", async () => {
    let isInstalled = true;
    const api = fakeVoiceApi({
      listModels: vi.fn(async () => [{ ...whisperBase, isInstalled }, parakeet]),
      removeModel: vi.fn(async () => {
        isInstalled = false;
      }),
    });
    renderWithTheme(<ModelManagerWithHook api={api} />);
    await userEvent.click(await screen.findByRole("button", { name: "Remove" }));

    expect(api.removeModel).toHaveBeenCalledWith("whisper-base");
    await waitFor(() => expect(screen.queryByRole("button", { name: "Remove" })).not.toBeInTheDocument());
    expect(screen.getAllByRole("button", { name: "Download" })).toHaveLength(2);
  });
});
