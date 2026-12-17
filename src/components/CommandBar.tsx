import { Button, SegmentedControl, Text, TextField } from "@radix-ui/themes";
import { Form } from "radix-ui";
import { type FormEvent, useState } from "react";
import type { Mode } from "../lib/api";
import { MODES_IN_ORDER, MODE_PRESENTATION } from "../lib/modeNames";

interface CommandBarProps {
  running: boolean;
  mode: Mode;
  onModeChange: (mode: Mode) => void;
  onRun: (goal: string) => void;
  onStop: () => void;
}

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
    const chosen = MODES_IN_ORDER.find((candidate) => candidate === value);
    if (chosen && !running) onModeChange(chosen);
  }

  return (
    <Form.Root onSubmit={submitGoal} style={{ display: "flex", flexWrap: "wrap", gap: "var(--space-2)" }}>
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
        {MODES_IN_ORDER.map((candidate) => (
          <SegmentedControl.Item key={candidate} value={candidate}>
            {MODE_PRESENTATION[candidate].name}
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
      <Text size="2" color="gray" style={{ flexBasis: "100%" }}>
        {MODE_PRESENTATION[mode].explanation}
      </Text>
    </Form.Root>
  );
}
