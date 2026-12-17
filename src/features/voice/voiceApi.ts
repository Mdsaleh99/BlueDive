/**
 * Typed bridge to the voice commands of the Rust core.
 *
 * These types mirror `src-tauri/src/voice/{settings,commands,doctor,microphone}.rs` and
 * `models/download.rs`. If you change one side, change the other. Like `lib/api.ts`, the
 * interface is injectable so tests can replace the core with a fake.
 */
import { Channel, invoke } from "@tauri-apps/api/core";

/** Where speech is turned into words: on this computer, or in Google's cloud with the user's key. */
export type SpeechEngineChoice = "local" | "cloud";

/** Every voice choice the user can make. Mirrors `VoiceSettings` in the core. */
export interface VoiceSettingsValues {
  engine: SpeechEngineChoice;
  /** The downloaded model to use on this computer, or `null` until one is picked. */
  localModelId: string | null;
  /** The language being spoken (for example "en"), or `null` to detect it. */
  spokenLanguage: string | null;
  /** The word a hands-free request must start with. */
  wakeWord: string;
  /** The microphone to use, or `null` for the Windows default. */
  inputDeviceName: string | null;
  /** Seconds a spoken goal is shown before a run that acts starts. 0 starts it at once. */
  reviewSeconds: number;
  /** The user has accepted that cloud speech sends their voice to Google. */
  hasAcceptedCloudConsent: boolean;
  /** Allow cloud speech in hands-free mode, where it would hear everything said nearby. */
  allowCloudInHandsFree: boolean;
}

/** One speech model the user can download. Mirrors `VoiceModelView` in the core. */
export interface VoiceModel {
  id: string;
  name: string;
  languages: string;
  note: string;
  licence: string;
  sizeBytes: number;
  isInstalled: boolean;
}

/** How far a model download has come. Mirrors `DownloadProgress` in the core. */
export interface DownloadProgress {
  modelId: string;
  downloadedBytes: number;
  totalBytes: number;
}

/** One microphone the user can choose. Mirrors `InputDeviceInfo` in the core. */
export interface InputDevice {
  name: string;
  isDefault: boolean;
}

/** What the microphone check found. Mirrors `MicrophoneReport` in the core. */
export interface MicrophoneReport {
  deviceName: string;
  soundArrives: boolean;
  /** The loudest moment, from 0 (silence) to 1 (loud). */
  peakLevel: number;
  /** One or two plain sentences for the user. */
  verdict: string;
}

/** Everything the voice settings page can ask the core to do. */
export interface VoiceApi {
  getSettings(): Promise<VoiceSettingsValues>;
  saveSettings(settings: VoiceSettingsValues): Promise<void>;
  listModels(): Promise<VoiceModel[]>;
  /** Resolves when the model is installed; rejects if it fails or is cancelled. */
  downloadModel(modelId: string, onProgress: (progress: DownloadProgress) => void): Promise<void>;
  cancelDownload(modelId: string): Promise<void>;
  removeModel(modelId: string): Promise<void>;
  listInputDevices(): Promise<InputDevice[]>;
  /** Listens for about two seconds, reporting the live level, and returns the verdict. */
  testMicrophone(onLevel: (level: number) => void): Promise<MicrophoneReport>;
}

/** The real implementation, backed by Tauri commands. */
export const tauriVoiceApi: VoiceApi = {
  getSettings: () => invoke<VoiceSettingsValues>("get_voice_settings"),
  saveSettings: (settings) => invoke("save_voice_settings", { settings }),
  listModels: () => invoke<VoiceModel[]>("list_voice_models"),
  downloadModel(modelId, onProgress) {
    const progressChannel = new Channel<DownloadProgress>();
    progressChannel.onmessage = onProgress;
    return invoke("download_voice_model", { modelId, onProgress: progressChannel });
  },
  cancelDownload: (modelId) => invoke("cancel_voice_model_download", { modelId }),
  removeModel: (modelId) => invoke("remove_voice_model", { modelId }),
  listInputDevices: () => invoke<InputDevice[]>("list_input_devices"),
  testMicrophone(onLevel) {
    const levelChannel = new Channel<number>();
    levelChannel.onmessage = onLevel;
    return invoke<MicrophoneReport>("test_microphone", { onLevel: levelChannel });
  },
};

/** Turns whatever a command rejected with into a sentence for the user. */
export function describeCoreError(error: unknown): string {
  if (typeof error === "string" && error !== "") return error;
  if (error instanceof Error && error.message !== "") return error.message;
  return "Something went wrong. Please try again.";
}
