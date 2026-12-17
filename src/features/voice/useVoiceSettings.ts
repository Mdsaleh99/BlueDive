import { useCallback, useEffect, useRef, useState } from "react";
import { type VoiceApi, type VoiceSettingsValues, describeCoreError } from "./voiceApi";

export interface VoiceSettingsState {
  /** The saved settings, or `null` until they have been read. */
  settings: VoiceSettingsValues | null;
  /** Saves the given changes on top of the current settings. */
  saveChanges: (changes: Partial<VoiceSettingsValues>) => Promise<void>;
  error: string | null;
}

/**
 * Reads the voice settings and saves changes to them.
 *
 * A change shows at once; if the core refuses it, the page goes back to what is really saved and
 * says why, so the screen never shows a choice that was not kept.
 */
export function useVoiceSettings(api: VoiceApi): VoiceSettingsState {
  const [settings, setSettings] = useState<VoiceSettingsValues | null>(null);
  const [error, setError] = useState<string | null>(null);
  const isMountedRef = useRef(true);
  // The settings last confirmed by the core, so a failed save can go back to them.
  const savedSettingsRef = useRef<VoiceSettingsValues | null>(null);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    async function readSettings(): Promise<void> {
      try {
        const savedSettings = await api.getSettings();
        savedSettingsRef.current = savedSettings;
        if (isMountedRef.current) setSettings(savedSettings);
      } catch (readError) {
        if (isMountedRef.current) setError(describeCoreError(readError));
      }
    }
    void readSettings();
  }, [api]);

  const saveChanges = useCallback(
    async (changes: Partial<VoiceSettingsValues>): Promise<void> => {
      const baseSettings = savedSettingsRef.current;
      if (baseSettings === null) return;
      const changedSettings = { ...baseSettings, ...changes };
      setError(null);
      setSettings(changedSettings);
      try {
        await api.saveSettings(changedSettings);
        savedSettingsRef.current = changedSettings;
      } catch (saveError) {
        if (isMountedRef.current) {
          setSettings(baseSettings);
          setError(describeCoreError(saveError));
        }
      }
    },
    [api],
  );

  return { settings, saveChanges, error };
}
