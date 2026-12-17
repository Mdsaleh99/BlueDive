/** A fake core for the tests of the voice settings. Every method is a spy with a sensible answer. */
import { vi } from "vitest";
import type { VoiceApi, VoiceModel, VoiceSettingsValues } from "./voiceApi";

export const defaultSettings: VoiceSettingsValues = {
  engine: "local",
  localModelId: null,
  spokenLanguage: null,
  wakeWord: "BlueDive",
  inputDeviceName: null,
  reviewSeconds: 1.5,
  hasAcceptedCloudConsent: false,
  allowCloudInHandsFree: false,
};

export const whisperBase: VoiceModel = {
  id: "whisper-base",
  name: "Whisper Base",
  languages: "About 99 languages",
  note: "Small and quick.",
  licence: "MIT",
  sizeBytes: 57_000_000,
  isInstalled: false,
};

export const parakeet: VoiceModel = {
  id: "parakeet-v3",
  name: "Parakeet v3",
  languages: "25 European languages",
  note: "Most accurate.",
  licence: "CC-BY-4.0",
  sizeBytes: 667_000_000,
  isInstalled: false,
};

/** Builds a fake core; pass overrides for the methods a test cares about. */
export function fakeVoiceApi(overrides: Partial<VoiceApi> = {}): VoiceApi {
  return {
    getSettings: vi.fn(async () => defaultSettings),
    saveSettings: vi.fn(async () => {}),
    listModels: vi.fn(async () => [whisperBase, parakeet]),
    downloadModel: vi.fn(async () => {}),
    cancelDownload: vi.fn(async () => {}),
    removeModel: vi.fn(async () => {}),
    listInputDevices: vi.fn(async () => []),
    testMicrophone: vi.fn(async () => ({
      deviceName: "Test microphone",
      soundArrives: true,
      peakLevel: 0.5,
      verdict: "Your microphone is working.",
    })),
    ...overrides,
  };
}
