import { useCallback, useEffect, useState } from "react";
import { type RunMode, isDriveConsented } from "./overlayCommands";

export interface DockRunMode {
  /** The mode runs started from the Dock use right now. */
  mode: RunMode;
  /** True once the user has agreed to Drive mode in the dashboard. */
  isDriveAvailable: boolean;
  toggleDrive: () => void;
}

/**
 * Chooses between Preview only (nothing is touched) and Do it for me (BlueDive really clicks and types).
 *
 * The Dock never asks for the agreement itself: its window is small and cannot take the keyboard,
 * and the warning deserves a full dialog. It only offers Drive after the dashboard recorded the
 * agreement in the core, and it goes back to dry-run if that is ever not the case. The core checks
 * the agreement again for every run.
 */
export function useDockRunMode(isReady: boolean): DockRunMode {
  const [isDriveAvailable, setIsDriveAvailable] = useState(false);
  const [isDriveSelected, setIsDriveSelected] = useState(false);

  // Ask each time the Dock opens, because the user may have agreed in the dashboard since.
  useEffect(() => {
    if (!isReady) return;
    let isCurrent = true;
    async function readConsent(): Promise<void> {
      try {
        const isConsented = await isDriveConsented();
        if (isCurrent) setIsDriveAvailable(isConsented);
      } catch (consentError) {
        console.error("Could not read the Drive mode agreement:", consentError);
        if (isCurrent) setIsDriveAvailable(false);
      }
    }
    void readConsent();
    return () => {
      isCurrent = false;
    };
  }, [isReady]);

  const toggleDrive = useCallback(() => setIsDriveSelected((isSelected) => !isSelected), []);

  return {
    mode: isDriveAvailable && isDriveSelected ? "drive" : "dry-run",
    isDriveAvailable,
    toggleDrive,
  };
}
