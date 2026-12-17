/**
 * The lists the voice settings offer in their drop-downs, kept as plain functions so they are
 * easy to read and to test.
 */
import type { InputDevice } from "./voiceApi";

/**
 * Radix Select cannot use an empty string as a value, so "no choice" (detect the language, use
 * the Windows default microphone) travels as these words and is turned back into `null` on save.
 */
export const AUTOMATIC_LANGUAGE_VALUE = "automatic";
export const SYSTEM_DEFAULT_DEVICE_VALUE = "system-default";

export interface Choice {
  value: string;
  label: string;
}

/** Languages people most often ask for. The model decides what it can really understand. */
const SPOKEN_LANGUAGES: readonly Choice[] = [
  { value: "en", label: "English" },
  { value: "es", label: "Spanish" },
  { value: "fr", label: "French" },
  { value: "de", label: "German" },
  { value: "it", label: "Italian" },
  { value: "pt", label: "Portuguese" },
  { value: "nl", label: "Dutch" },
  { value: "pl", label: "Polish" },
  { value: "ru", label: "Russian" },
  { value: "uk", label: "Ukrainian" },
  { value: "tr", label: "Turkish" },
  { value: "ar", label: "Arabic" },
  { value: "hi", label: "Hindi" },
  { value: "ja", label: "Japanese" },
  { value: "ko", label: "Korean" },
  { value: "zh", label: "Chinese" },
];

/** "Detect automatically" first, then the languages. */
export function languageChoices(): Choice[] {
  return [{ value: AUTOMATIC_LANGUAGE_VALUE, label: "Detect automatically" }, ...SPOKEN_LANGUAGES];
}

/**
 * The microphones to offer. The Windows default is always first, so there is always a way back to
 * it. A microphone the user chose earlier that is not plugged in now stays in the list, marked, so
 * the setting is never silently replaced.
 */
export function deviceChoices(devices: readonly InputDevice[], savedDeviceName: string | null): Choice[] {
  const choices: Choice[] = [{ value: SYSTEM_DEFAULT_DEVICE_VALUE, label: "System default" }];
  for (const device of devices) {
    choices.push({ value: device.name, label: device.name });
  }
  const isSavedDeviceMissing =
    savedDeviceName !== null && !devices.some((device) => device.name === savedDeviceName);
  if (isSavedDeviceMissing) {
    choices.push({ value: savedDeviceName, label: `${savedDeviceName} (not connected)` });
  }
  return choices;
}

/** Formats a download size for people: "142 MB" or "1.6 GB". */
export function formatBytes(byteCount: number): string {
  const megabytes = byteCount / 1_000_000;
  if (megabytes >= 1000) return `${(megabytes / 1000).toFixed(1)} GB`;
  return `${Math.max(1, Math.round(megabytes))} MB`;
}
