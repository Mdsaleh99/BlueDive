import { useCallback, useEffect, useRef, useState } from "react";
import type { RunMode } from "./overlayCommands";
import { OVERLAY_TRANSCRIPT_EVENT, isTranscriptPayload } from "./overlayStatus";
import { ACTING_MODES } from "../lib/modeNames";
import { useCoreEvent } from "../lib/useCoreEvent";
import { useCountdown } from "./useCountdown";

/** Used when Settings cannot be read: showing the goal briefly is the safer way to fail. */
const FALLBACK_REVIEW_SECONDS = 1.5;

interface TranscriptReviewOptions {
  /** The mode runs started from the Dock use. "step" and "drive" really click and type. */
  mode: RunMode;
  /** Reads how long a spoken goal is shown first, when the mode acts; 0 means "start at once". */
  readReviewSeconds: () => Promise<number>;
  /** Starts a run for the goal. */
  submitGoal: (goal: string) => void;
}

export interface TranscriptReview {
  /** The spoken words being reviewed (or kept for editing), or `null`. */
  pendingGoal: string | null;
  /** Whole seconds until the goal starts by itself, or `null` when no countdown is running. */
  remainingSeconds: number | null;
  /** How long the countdown started from, for drawing the line, or `null`. */
  totalSeconds: number | null;
  /** Starts the goal now (Enter). */
  accept: () => void;
  /** Stops the countdown but keeps the words in the field (Esc). */
  cancel: () => void;
  /** Replaces the words; typing always stops the countdown. */
  edit: (text: string) => void;
}

/** The spoken goal, and the countdown towards starting it (`null` once it is no longer counting). */
interface PendingGoal {
  text: string;
  countdownSeconds: number | null;
}

/**
 * Decides what happens to words the user just spoke.
 *
 * Speaking is only a way of typing: the words go through exactly the same path as typed ones. If
 * the run really clicks and types (Drive), the user first gets a short moment to see what was
 * heard and stop it; the review time comes from Settings. If the run only simulates (dry-run,
 * guide) there is nothing to protect, so it starts at once.
 */
export function useTranscriptReview({
  mode,
  readReviewSeconds,
  submitGoal,
}: TranscriptReviewOptions): TranscriptReview {
  const [pending, setPending] = useState<PendingGoal | null>(null);

  // The latest callbacks are always the ones used, without redoing the subscription.
  const latest = useRef({ mode, readReviewSeconds, submitGoal });
  useEffect(() => {
    latest.current = { mode, readReviewSeconds, submitGoal };
  }, [mode, readReviewSeconds, submitGoal]);

  const handleSpokenGoal = useCallback(async (spokenText: string) => {
    const goal = spokenText.trim();
    if (goal === "") return;
    const { mode: currentMode, readReviewSeconds: read, submitGoal: submit } = latest.current;
    if (!ACTING_MODES.has(currentMode)) {
      submit(goal);
      return;
    }
    let reviewSeconds = FALLBACK_REVIEW_SECONDS;
    try {
      reviewSeconds = await read();
    } catch (readError) {
      console.error("Could not read the review time; using the default:", readError);
    }
    if (reviewSeconds > 0) {
      setPending({ text: goal, countdownSeconds: reviewSeconds });
    } else {
      submit(goal);
    }
  }, []);

  useCoreEvent(OVERLAY_TRANSCRIPT_EVENT, isTranscriptPayload, (payload) => {
    void handleSpokenGoal(payload.text);
  });

  const remainingSeconds = useCountdown(pending?.countdownSeconds ?? null, pending);

  // The countdown reached zero: start the goal.
  useEffect(() => {
    if (pending === null || pending.countdownSeconds === null || remainingSeconds !== 0) return;
    latest.current.submitGoal(pending.text);
    setPending(null);
  }, [pending, remainingSeconds]);

  const accept = useCallback(() => {
    if (pending === null) return;
    latest.current.submitGoal(pending.text);
    setPending(null);
  }, [pending]);

  const cancel = useCallback(() => {
    setPending((current) => (current === null ? null : { ...current, countdownSeconds: null }));
  }, []);

  const edit = useCallback((text: string) => {
    setPending({ text, countdownSeconds: null });
  }, []);

  return {
    pendingGoal: pending?.text ?? null,
    remainingSeconds: pending?.countdownSeconds === null ? null : remainingSeconds,
    totalSeconds: pending?.countdownSeconds ?? null,
    accept,
    cancel,
    edit,
  };
}
