import { IconButton, TextField, Tooltip } from "@radix-ui/themes";
import { ArrowUp, LayoutDashboard } from "lucide-react";
import { Form } from "radix-ui";
import { motion } from "motion/react";
import { type FormEvent, type KeyboardEvent, useState } from "react";

interface PromptPillProps {
  /** Called with the trimmed goal when the user presses Enter or the send button. */
  onSubmitGoal: (goal: string) => void;
  onOpenDashboard: () => void;
  /** Called when the user presses Esc to put the Dock away. */
  onDismiss: () => void;
}

/** The pill shown while BlueDive is idle: a text field for a goal, and a dashboard button. */
export function PromptPill({ onSubmitGoal, onOpenDashboard, onDismiss }: PromptPillProps) {
  const [goal, setGoal] = useState("");

  function handleSubmit(event: FormEvent) {
    event.preventDefault();
    const trimmedGoal = goal.trim();
    if (trimmedGoal !== "") onSubmitGoal(trimmedGoal);
  }

  function handleKeyDown(event: KeyboardEvent) {
    if (event.key === "Escape") onDismiss();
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
              value={goal}
              onChange={(event) => setGoal(event.target.value)}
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
                    disabled={goal.trim() === ""}
                  >
                    <ArrowUp size={14} strokeWidth={2.4} aria-hidden="true" />
                  </IconButton>
                </Form.Submit>
              </TextField.Slot>
            </TextField.Root>
          </Form.Control>
        </Form.Field>
      </Form.Root>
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
    </motion.div>
  );
}
