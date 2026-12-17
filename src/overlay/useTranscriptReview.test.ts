import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { OVERLAY_TRANSCRIPT_EVENT } from "./overlayStatus";
import type { RunMode } from "./overlayCommands";
import {
  deliverCoreEvent,
  resetFakeCoreEvents,
  settleSubscriptions,
  unlistenSpy,
} from "../lib/testCoreEvents";
import { useTranscriptReview } from "./useTranscriptReview";

vi.mock("@tauri-apps/api/event", () => import("../lib/testCoreEvents").then((module) => module.fakeEventModule));

const submitGoal = vi.fn();

async function mountReview(mode: RunMode, reviewSeconds: number) {
  const readReviewSeconds = vi.fn().mockResolvedValue(reviewSeconds);
  const view = renderHook(() => useTranscriptReview({ mode, readReviewSeconds, submitGoal }));
  await settleSubscriptions();
  return { ...view, readReviewSeconds };
}

/** Speaks a goal and lets the (mocked) settings read finish. */
async function speak(text: string) {
  deliverCoreEvent(OVERLAY_TRANSCRIPT_EVENT, { text });
  await act(async () => {});
}

beforeEach(() => {
  vi.useFakeTimers();
  resetFakeCoreEvents();
  submitGoal.mockReset();
  vi.spyOn(console, "error").mockImplementation(() => {});
});

afterEach(() => vi.useRealTimers());

describe("useTranscriptReview", () => {
  it("a_dry_run_goal_runs_without_a_review_wait", async () => {
    const { result, readReviewSeconds } = await mountReview("dry-run", 1.5);
    await speak("open notepad");
    expect(submitGoal).toHaveBeenCalledWith("open notepad");
    expect(result.current.pendingGoal).toBeNull();
    expect(readReviewSeconds).not.toHaveBeenCalled();
  });

  it("a_guide_goal_runs_without_a_review_wait", async () => {
    await mountReview("guide", 1.5);
    await speak("open notepad");
    expect(submitGoal).toHaveBeenCalledWith("open notepad");
  });

  it("an_acting_goal_waits_for_the_review_time", async () => {
    const { result } = await mountReview("drive", 1.5);
    await speak("open notepad");
    expect(submitGoal).not.toHaveBeenCalled();
    expect(result.current.pendingGoal).toBe("open notepad");
    expect(result.current.totalSeconds).toBe(1.5);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_000);
    });
    expect(submitGoal).not.toHaveBeenCalled();

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_000);
    });
    expect(submitGoal).toHaveBeenCalledExactlyOnceWith("open notepad");
    expect(result.current.pendingGoal).toBeNull();
  });

  it("a_review_time_of_zero_runs_an_acting_goal_at_once", async () => {
    const { result } = await mountReview("drive", 0);
    await speak("open notepad");
    expect(submitGoal).toHaveBeenCalledWith("open notepad");
    expect(result.current.pendingGoal).toBeNull();
  });

  it("typing_cancels_the_auto_submit", async () => {
    const { result } = await mountReview("drive", 1.5);
    await speak("open notepad");

    act(() => result.current.edit("open notepad and type hello"));
    expect(result.current.remainingSeconds).toBeNull();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5_000);
    });
    expect(submitGoal).not.toHaveBeenCalled();
    expect(result.current.pendingGoal).toBe("open notepad and type hello");
  });

  it("escape_cancels_the_review_and_keeps_the_text", async () => {
    const { result } = await mountReview("drive", 1.5);
    await speak("open notepad");

    act(() => result.current.cancel());
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5_000);
    });
    expect(submitGoal).not.toHaveBeenCalled();
    expect(result.current.pendingGoal).toBe("open notepad");
    expect(result.current.remainingSeconds).toBeNull();
  });

  it("enter_submits_at_once_and_only_once", async () => {
    const { result } = await mountReview("drive", 1.5);
    await speak("open notepad");

    act(() => result.current.accept());
    expect(submitGoal).toHaveBeenCalledExactlyOnceWith("open notepad");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5_000);
    });
    expect(submitGoal).toHaveBeenCalledTimes(1);
    expect(result.current.pendingGoal).toBeNull();
  });

  it("blank_speech_is_ignored", async () => {
    const { result } = await mountReview("dry-run", 1.5);
    await speak("   ");
    expect(submitGoal).not.toHaveBeenCalled();
    expect(result.current.pendingGoal).toBeNull();
  });

  it("an_unreadable_review_time_falls_back_to_showing_the_goal_first", async () => {
    const readReviewSeconds = vi.fn().mockRejectedValue(new Error("no settings"));
    const { result } = renderHook(() =>
      useTranscriptReview({ mode: "drive", readReviewSeconds, submitGoal }),
    );
    await settleSubscriptions();
    await speak("open notepad");
    expect(submitGoal).not.toHaveBeenCalled();
    expect(result.current.pendingGoal).toBe("open notepad");
  });

  it("the_hooks_clean_up_their_timers_and_listeners_on_unmount", async () => {
    const { unmount } = await mountReview("drive", 1.5);
    await speak("open notepad");
    unmount();
    expect(unlistenSpy).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(0);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5_000);
    });
    expect(submitGoal).not.toHaveBeenCalled();
  });
});
