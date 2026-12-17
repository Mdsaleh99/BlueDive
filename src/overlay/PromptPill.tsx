import { IconButton, TextField, Tooltip } from "@radix-ui/themes";
import { ArrowUp, LayoutDashboard, MousePointerClick } from "lucide-react";
import { Form } from "radix-ui";
import { motion } from "motion/react";
import { type FormEvent, type KeyboardEvent, useState } from "react";
import { CountdownLine } from "./ConfirmControls";
import { HandsFreeButton } from "./HandsFreeButton";
import type { DockRunMode } from "./useDockRunMode";
import type { TranscriptReview } from "./useTranscriptReview";

interface PromptPillProps {
  /** Called with the trimmed goal when the user presses Enter or the send button. */
  onSubmitGoal: (goal: string) => void;
  onOpenDashboard: () => void;
  /** Called when the user presses Esc to put the Dock away. */
  onDismiss: () => void;
  /** Words the user spoke, waiting to be reviewed. While they wait, they fill the field. */
  review: TranscriptReview;
  runMode: DockRunMode;
  isHandsFreeOn: boolean;
  onStartHandsFree: () => void;
  onStopHandsFree: () => void;
}

/**
 * The pill shown while BlueDive is idle: a text field for a goal, a microphone button for
 * hands-free listening, and a dashboard button. Spoken words appear in the same field as typed
 * ones, because speaking is only another way of typing.
 */
export function PromptPill({
  onSubmitGoal,
  onOpenDashboard,
  onDismiss,
  review,
  runMode,
  isHandsFreeOn,
  onStartHandsFree,
  onStopHandsFree,
}: PromptPillProps) {
  const [typedGoal, setTypedGoal] = useState("");
  const isReviewingSpokenGoal = review.pendingGoal !== null;
  const shownGoal = review.pendingGoal ?? typedGoal;

  function handleSubmit(event: FormEvent) {
    event.preventDefault();
    const trimmedGoal = shownGoal.trim();
    if (trimmedGoal === "") return;
    if (isReviewingSpokenGoal) {
      review.accept();
    } else {
      onSubmitGoal(trimmedGoal);
    }
  }

  function handleKeyDown(event: KeyboardEvent) {
    if (event.key !== "Escape") return;
    // The first Esc stops the countdown and keeps the words; only then does Esc put the Dock away.
    if (isReviewingSpokenGoal && review.remainingSeconds !== null) {
      review.cancel();
    } else {
      onDismiss();
    }
  }

  return (
    <motion.div layout className="status-pill prompt-pill" data-tone="accent">
      <Form.Root onSubmit={handleSubmit} className="prompt-form">
        <Form.Field name="goal" className="prompt-field">
          <Form.Control asChild>
            <TextField.Root
              autoFocus
              variant="surface"
              color="gray"
              radius="large"
              size="2"
              aria-label="What should BlueDive do?"
              placeholder="What should BlueDive do?"
              value={shownGoal}
              onChange={(event) =>
                isReviewingSpokenGoal ? review.edit(event.target.value) : setTypedGoal(event.target.value)
              }
              onKeyDown={handleKeyDown}
            >
              <TextField.Slot side="right">
                <Form.Submit asChild>
                  <IconButton
                    className="control-button"
                    size="1"
                    radius="large"
                    color="gray"
                    highContrast
                    aria-label="Start"
                    disabled={shownGoal.trim() === ""}
                  >
                    <ArrowUp size={14} strokeWidth={2.4} aria-hidden="true" />
                  </IconButton>
                </Form.Submit>
              </TextField.Slot>
            </TextField.Root>
          </Form.Control>
        </Form.Field>
      </Form.Root>
      <Tooltip content={driveTooltip(runMode)}>
        {/* A span keeps the tooltip working while the button is disabled. */}
        <span>
          <IconButton
            className="control-button"
            variant={runMode.mode === "drive" ? "solid" : "ghost"}
            color={runMode.mode === "drive" ? "amber" : "gray"}
            radius="large"
            size="1"
            aria-label="Drive mode"
            aria-pressed={runMode.mode === "drive"}
            disabled={!runMode.isDriveAvailable}
            onClick={runMode.toggleDrive}
          >
            <MousePointerClick size={15} aria-hidden="true" />
          </IconButton>
        </span>
      </Tooltip>
      <HandsFreeButton isOn={isHandsFreeOn} onStart={onStartHandsFree} onStop={onStopHandsFree} />
      <Tooltip content="Open dashboard">
        <IconButton
          className="control-button"
          variant="ghost"
          color="gray"
          radius="large"
          size="1"
          aria-label="Open dashboard"
          onClick={onOpenDashboard}
        >
          <LayoutDashboard size={15} aria-hidden="true" />
        </IconButton>
      </Tooltip>
      {review.remainingSeconds !== null && review.totalSeconds !== null && (
        <CountdownLine remainingSeconds={review.remainingSeconds} totalSeconds={review.totalSeconds} />
      )}
    </motion.div>
  );
}

/** Says what the Drive button does right now, in words. */
function driveTooltip(runMode: DockRunMode): string {
  if (!runMode.isDriveAvailable) return "Do it for me is off. Turn it on in the dashboard first.";
  return runMode.mode === "drive"
    ? "Do it for me: BlueDive will click and type. Click to go back to Preview only."
    : "Preview only: nothing is touched. Click for Do it for me.";
}
