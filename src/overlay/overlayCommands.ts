/**
 * The calls the Dock makes to the Rust core. Each one rejects if the core refuses, so callers
 * decide how to tell the user (see `OverlayApp`).
 */
import { Channel, invoke } from "@tauri-apps/api/core";

/** How a run behaves: "dry-run" and "guide" touch nothing, "drive" really clicks and types. */
export type RunMode = "dry-run" | "guide" | "drive";

/** Starts a run for `goal` in `mode`. The core reports progress to the Dock through status updates. */
export async function startRunFromDock(goal: string, mode: RunMode): Promise<void> {
  // The command requires a channel for run events. The Dock does not need them, because the
  // core already turns each event into a status update.
  const ignoredEvents = new Channel<unknown>();
  await invoke("start_run", { goal, mode, model: null, onEvent: ignoredEvents });
}

/** Opens the main window, which holds settings and, later, history. */
export async function openDashboard(): Promise<void> {
  await invoke("open_dashboard");
}

/** Stops the current run. */
export async function stopRun(): Promise<void> {
  await invoke("stop_run");
}

/** Gives the core the user's yes (`true`) or no (`false`) to the question being asked. */
export async function answerConfirmation(isApproved: boolean): Promise<void> {
  await invoke("answer_confirm", { approve: isApproved });
}

/** Tells the core to show the next step (`true`) or to stop the run (`false`). */
export async function answerStep(shouldContinue: boolean): Promise<void> {
  await invoke("answer_step", { next: shouldContinue });
}

/** Hides the Dock's window once its farewell animation has finished. */
export async function hideOverlayWindow(): Promise<void> {
  await invoke("hide_overlay");
}

/** Turns hands-free listening on. The core reports the change through the hands-free event. */
export async function startHandsFree(): Promise<void> {
  await invoke("start_hands_free");
}

/** Turns hands-free listening off. */
export async function stopHandsFree(): Promise<void> {
  await invoke("stop_hands_free");
}

/**
 * How many seconds a spoken goal is shown before a Drive run starts, from Settings > Voice.
 * It is read each time a goal is spoken, so a change in Settings applies at once.
 */
export async function readReviewSeconds(): Promise<number> {
  const settings = await invoke<{ reviewSeconds?: unknown }>("get_voice_settings");
  const seconds = settings.reviewSeconds;
  return typeof seconds === "number" && Number.isFinite(seconds) && seconds > 0 ? seconds : 0;
}

/** Whether the user has agreed to Drive mode (asked for in the dashboard). */
export async function isDriveConsented(): Promise<boolean> {
  return invoke<boolean>("is_drive_consented");
}
