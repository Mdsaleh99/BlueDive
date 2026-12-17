import { invoke } from "@tauri-apps/api/core";
import type { Mode } from "./api";

/** Sent by the core to every window when the selected mode changes. The payload is the new mode. */
export const MODE_SELECTED_EVENT = "mode-selected";

/** The mode goals use right now. */
export function getSelectedMode(): Promise<Mode> {
  return invoke<Mode>("get_selected_mode");
}

/** Chooses the mode goals use. The core refuses a mode that acts until the user has agreed. */
export function selectMode(mode: Mode): Promise<void> {
  return invoke("select_mode", { mode });
}
