/**
 * The calls the Dock makes to the Rust core. Each one rejects if the core refuses, so callers
 * decide how to tell the user (see `OverlayApp`).
 */
import { Channel, invoke } from "@tauri-apps/api/core";

/** How a run behaves: "dry-run" and "guide" touch nothing, "drive" really clicks and types. */
export type RunMode = "dry-run" | "guide" | "drive";

/**
 * The mode runs started from the Dock use. Drive mode needs the user's explicit consent, which
 * is asked for in the dashboard, so the Dock only ever starts safe dry runs for now.
 */
export const DOCK_RUN_MODE: RunMode = "dry-run";

/** Starts a run for `goal`. The core reports progress to the Dock through status updates. */
export async function startRunFromDock(goal: string): Promise<void> {
  // The command requires a channel for run events. The Dock does not need them, because the
  // core already turns each event into a status update.
  const ignoredEvents = new Channel<unknown>();
  await invoke("start_run", { goal, mode: DOCK_RUN_MODE, model: null, onEvent: ignoredEvents });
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
