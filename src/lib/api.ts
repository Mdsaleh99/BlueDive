/**
 * Typed bridge to the Rust core.
 *
 * These types mirror the Rust types in `src-tauri/src/agent/run.rs` (events) and
 * `src-tauri/src/safety/mod.rs` (modes). If you change one side, change the other.
 * The interface never sees API keys: it can only save, check for, or delete them.
 */
import { Channel, invoke } from "@tauri-apps/api/core";

/**
 * How BlueDive is allowed to act. `dry-run` only shows what would happen, `guide` points at each
 * step for the user to do, `step` does each step after the user presses Next, `drive` does it all.
 */
export type Mode = "dry-run" | "guide" | "step" | "drive";

/** Why a run ended. */
export type StopReason =
  | { kind: "done"; detail: string }
  | { kind: "needsInput"; detail: string }
  | { kind: "blocked"; detail: string }
  | { kind: "dryRunComplete" }
  | { kind: "stopped" }
  | { kind: "userTookOver" }
  | { kind: "declined" }
  | { kind: "maxSteps" }
  | { kind: "stuck" }
  | { kind: "rateLimited"; detail: number | null }
  | { kind: "modelError" | "captureError" | "inputError"; detail: string };

/** Progress messages streamed from the agent while it works. */
export type RunEvent =
  | { type: "step"; n: number }
  | { type: "planned"; commands: string[] }
  | { type: "executed"; command: string }
  | { type: "simulated"; command: string }
  | { type: "wouldAsk"; command: string; reason: string }
  | { type: "needsConfirm"; command: string; reason: string }
  | { type: "needsStep"; command: string }
  | { type: "denied"; command: string; reason: string }
  | { type: "say"; text: string }
  | {
      type: "timing";
      step: number;
      /** Capturing and encoding the screenshot. */
      seeMs: number;
      /** From sending the request until the first action arrived. Null if none did. */
      firstActionMs: number | null;
      /** Until the model finished its whole answer. */
      planMs: number;
      /** Time spent performing actions. */
      actMs: number;
      /** Time spent waiting for the screen to react and calm down after acting. */
      settleMs: number;
    }
  | {
      type: "summary";
      /** The whole run, not counting how long the last action stays on screen. */
      totalMs: number;
      firstActionMs: number | null;
      turns: number;
      /** One per turn, plus one per progress check. Zero for a quick action. */
      modelCalls: number;
      usedModelForFirstAction: boolean;
    }
  | { type: "finished"; reason: StopReason };

/** Everything the interface can ask the core to do. Injectable so tests can fake it. */
export interface Api {
  startRun(goal: string, mode: Mode, onEvent: (event: RunEvent) => void): Promise<void>;
  stopRun(): Promise<void>;
  answerConfirm(approve: boolean): Promise<void>;
  saveKey(key: string): Promise<void>;
  hasKey(): Promise<boolean>;
  deleteKey(): Promise<void>;
  /** Tells the core the user accepted the Drive mode warning. */
  grantDriveConsent(): Promise<void>;
}

/** The only provider supported so far. */
const PROVIDER = "gemini";

/** The real implementation, backed by Tauri commands. */
export const tauriApi: Api = {
  startRun(goal, mode, onEvent) {
    const channel = new Channel<RunEvent>();
    channel.onmessage = onEvent;
    return invoke("start_run", { goal, mode, model: null, onEvent: channel });
  },
  stopRun: () => invoke("stop_run"),
  answerConfirm: (approve) => invoke("answer_confirm", { approve }),
  saveKey: (key) => invoke("save_key", { provider: PROVIDER, key }),
  hasKey: () => invoke<boolean>("has_key", { provider: PROVIDER }),
  deleteKey: () => invoke("delete_key", { provider: PROVIDER }),
  grantDriveConsent: () => invoke("grant_drive_consent"),
};
