import { AnimatePresence, MotionConfig, motion } from "motion/react";
import { Text } from "@radix-ui/themes";
import { VisuallyHidden } from "radix-ui";
import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import { ConfirmControls, CountdownLine } from "./ConfirmControls";
import { NextStepControls } from "./NextStepControls";
import { Logo } from "./Logo";
import { PromptPill } from "./PromptPill";
import { StatusPill } from "./StatusPill";
import { StopButton } from "./StopButton";
import {
  answerConfirmation,
  answerStep,
  hideOverlayWindow,
  openDashboard,
  readReviewSeconds,
  startRunFromDock,
  stopRun,
} from "./overlayCommands";
import type { OverlayStatus } from "./overlayStatus";
import { announcementFor, dismissDelayMilliseconds, isStoppable } from "./statusModel";
import { useCountdown } from "./useCountdown";
import { useDockRunMode } from "./useDockRunMode";
import { useElapsedSeconds } from "./useElapsedSeconds";
import { useHandsFreeMode } from "./useHandsFreeMode";
import { useMicrophoneLevel } from "./useMicrophoneLevel";
import { useOverlayStatus } from "./useOverlayStatus";
import { useTranscriptReview } from "./useTranscriptReview";

/**
 * The status overlay ("the Dock"): the animated BlueDive logo with a status pill under it.
 * It appears while BlueDive works, shows what is happening, and lets the user stop it or answer
 * a question without going back to the main window.
 */
export function OverlayApp() {
  const status = useOverlayStatus();
  const runMode = useDockRunMode(status?.state === "ready");
  const [commandProblem, setCommandProblem] = useState<string | null>(null);

  // A new status from the core replaces any earlier "could not do that" message.
  useEffect(() => setCommandProblem(null), [status]);

  // The Dock hides its window only after its farewell animation, and only if nothing new has
  // appeared in the meantime. This ref lets the animation callback read the latest answer.
  const isShowingRef = useRef(false);
  useEffect(() => {
    isShowingRef.current = status !== null;
  }, [status]);

  // The timer runs for as long as a run is going, and starts again with the next run.
  const isRunActive = status !== null && isStoppable(status.state);
  const elapsedSeconds = useElapsedSeconds(isRunActive);

  const remainingSeconds = useCountdown(status?.countdownSeconds ?? null, status);

  /** Runs a command for the core. If it fails, the pill tells the user, in plain words. */
  const runCoreCommand = useCallback(async (command: () => Promise<void>, failureMessage: string) => {
    try {
      await command();
    } catch (commandError) {
      console.error(failureMessage, commandError);
      setCommandProblem(failureMessage);
    }
  }, []);

  // A problem message clears itself, so the Dock returns to what it was showing.
  useEffect(() => {
    if (commandProblem === null) return;
    const timerId = window.setTimeout(
      () => setCommandProblem(null),
      dismissDelayMilliseconds("error") ?? 0,
    );
    return () => window.clearTimeout(timerId);
  }, [commandProblem]);

  /** Starts a run. Unlike other commands, its failure message comes from the core, because it is
   *  written for the user ("Type what you want first", or a missing API key). */
  const handleGoalSubmit = async (goal: string) => {
    try {
      await startRunFromDock(goal, runMode.mode);
    } catch (startError) {
      console.error("Could not start the run:", startError);
      setCommandProblem(typeof startError === "string" ? startError : "Could not start the run.");
    }
  };

  // Spoken words are reviewed (Drive only) and then started exactly like typed ones.
  const review = useTranscriptReview({
    mode: runMode.mode,
    readReviewSeconds,
    submitGoal: (goal) => void handleGoalSubmit(goal),
  });
  const handsFree = useHandsFreeMode();
  const voiceLevel = useMicrophoneLevel();

  // A failed hands-free command is told to the user like any other failed command.
  useEffect(() => {
    if (handsFree.problem !== null) setCommandProblem(handsFree.problem);
  }, [handsFree.problem]);

  const handleDashboardClick = () =>
    runCoreCommand(openDashboard, "Could not open the dashboard.");

  const handleDismiss = () =>
    runCoreCommand(hideOverlayWindow, "Could not hide the Dock.");

  const handleStopClick = () => void runCoreCommand(stopRun, "Could not stop. Press Esc twice.");
  const handleApproveClick = () =>
    void runCoreCommand(() => answerConfirmation(true), "Could not send your answer.");
  const handleDeclineClick = () =>
    void runCoreCommand(() => answerConfirmation(false), "Could not send your answer.");

  const handleNextClick = () =>
    void runCoreCommand(() => answerStep(true), "Could not send your answer.");
  const handleStopStepsClick = () =>
    void runCoreCommand(() => answerStep(false), "Could not send your answer.");

  const handleFarewellFinished = useCallback(() => {
    if (isShowingRef.current) return;
    hideOverlayWindow().catch((hideError: unknown) => {
      console.error("Could not hide the overlay window:", hideError);
    });
  }, []);

  // While the Dock waits for a goal, a problem is shown under the field so the typed goal is
  // kept. In every other state a failed command is shown as a problem, in place of the status.
  const isReady = status?.state === "ready";
  const shownStatus: OverlayStatus | null =
    status !== null && commandProblem !== null && !isReady
      ? { state: "error", detail: commandProblem, countdownSeconds: null }
      : status;

  const isAskingForConfirmation =
    shownStatus?.state === "needsYou" && shownStatus.countdownSeconds !== null;
  const isWaitingForNextStep =
    shownStatus?.state === "needsNext" && shownStatus.countdownSeconds !== null;
  const isCountingDown = isAskingForConfirmation || isWaitingForNextStep;

  return (
    <MotionConfig reducedMotion="user">
        {/* Always present, so screen readers hear every change of state. */}
        <VisuallyHidden.Root role="status" aria-live="polite">
          {shownStatus ? announcementFor(shownStatus) : ""}
        </VisuallyHidden.Root>

        <AnimatePresence onExitComplete={handleFarewellFinished}>
          {shownStatus && (
            <motion.main
              key="dock"
              className="dock"
              data-listening={shownStatus.state === "listening"}
              style={{ "--dock-voice-level": voiceLevel } as CSSProperties}
              initial={{ opacity: 0, scale: 0.92, y: -8 }}
              animate={{ opacity: 1, scale: 1, y: 0 }}
              exit={{ opacity: 0, scale: 0.94, y: -6 }}
              transition={{ type: "spring", stiffness: 320, damping: 26 }}
            >
              <Logo state={shownStatus.state} />
              {shownStatus.state === "ready" ? (
                <>
                  <PromptPill
                    onSubmitGoal={(goal) => void handleGoalSubmit(goal)}
                    onOpenDashboard={() => void handleDashboardClick()}
                    onDismiss={() => void handleDismiss()}
                    review={review}
                    runMode={runMode}
                    isHandsFreeOn={handsFree.isHandsFreeOn}
                    onStartHandsFree={() => void handsFree.startHandsFree()}
                    onStopHandsFree={() => void handsFree.stopHandsFree()}
                  />
                  {commandProblem !== null && (
                    <Text role="alert" size="1" color="red" className="dock-problem">
                      {commandProblem}
                    </Text>
                  )}
                </>
              ) : (
                <StatusPill
                  status={shownStatus}
                  remainingSeconds={remainingSeconds}
                  elapsedSeconds={isRunActive ? elapsedSeconds : null}
                >
                  {isAskingForConfirmation && (
                    <ConfirmControls onApprove={handleApproveClick} onDecline={handleDeclineClick} />
                  )}
                  {isWaitingForNextStep && (
                    <NextStepControls onNext={handleNextClick} onStop={handleStopStepsClick} />
                  )}
                  {isCountingDown &&
                    remainingSeconds !== null &&
                    shownStatus.countdownSeconds !== null && (
                      <CountdownLine
                        remainingSeconds={remainingSeconds}
                        totalSeconds={shownStatus.countdownSeconds}
                      />
                    )}
                  {isStoppable(shownStatus.state) && !isCountingDown && (
                    <StopButton onStop={handleStopClick} />
                  )}
                </StatusPill>
              )}
            </motion.main>
          )}
        </AnimatePresence>
    </MotionConfig>
  );
}
