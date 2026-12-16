import { Button, SegmentedControl, TextField } from "@radix-ui/themes";
import { Form } from "radix-ui";
import { type FormEvent, useState } from "react";
import type { Mode } from "../lib/api";

interface CommandBarProps {
  running: boolean;
  mode: Mode;
  onModeChange: (mode: Mode) => void;
  onRun: (goal: string) => void;
  onStop: () => void;
}

/** The modes the user can pick, in the order they are shown. */
const MODE_OPTIONS: readonly { value: Mode; label: string }[] = [
  { value: "dry-run", label: "Dry run (safe)" },
  { value: "drive", label: "Drive (acts for real)" },
  { value: "guide", label: "Guide" },
];

/** Where the user types a goal, picks a mode, and starts or stops a run. */
export function CommandBar({ running, mode, onModeChange, onRun, onStop }: CommandBarProps) {
  const [goal, setGoal] = useState("");

  function submitGoal(event: FormEvent) {
    event.preventDefault();
    const trimmed = goal.trim();
    if (trimmed && !running) onRun(trimmed);
  }

  /** The mode cannot change mid-run, and an empty value means the chosen mode was clicked again. */
  function changeModeFromValue(value: string) {
    const chosen = MODE_OPTIONS.find((option) => option.value === value);
    if (chosen && !running) onModeChange(chosen.value);
  }

  return (
    <Form.Root onSubmit={submitGoal} style={{ display: "flex", gap: "var(--space-2)" }}>
      <Form.Field name="goal" style={{ flex: 1, display: "flex" }}>
        <Form.Control asChild>
          <TextField.Root
            style={{ flex: 1 }}
            aria-label="What should BlueDive do?"
            placeholder="What should BlueDive do?"
            value={goal}
            disabled={running}
            onChange={(event) => setGoal(event.target.value)}
          />
        </Form.Control>
      </Form.Field>
      <SegmentedControl.Root aria-label="Mode" value={mode} onValueChange={changeModeFromValue}>
        {MODE_OPTIONS.map(({ value, label }) => (
          <SegmentedControl.Item key={value} value={value}>
            {label}
          </SegmentedControl.Item>
        ))}
      </SegmentedControl.Root>
      {running ? (
        <Button color="red" onClick={onStop}>
          Stop
        </Button>
      ) : (
        <Form.Submit asChild>
          <Button disabled={!goal.trim()}>Run</Button>
        </Form.Submit>
      )}
    </Form.Root>
  );
}
