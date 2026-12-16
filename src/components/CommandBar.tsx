import { type FormEvent, useState } from "react";
import type { Mode } from "../lib/api";

interface Props {
  running: boolean;
  mode: Mode;
  onModeChange: (mode: Mode) => void;
  onRun: (goal: string) => void;
  onStop: () => void;
}

/** Where the user types a goal, picks a mode, and starts or stops a run. */
export function CommandBar({ running, mode, onModeChange, onRun, onStop }: Props) {
  const [goal, setGoal] = useState("");

  function submit(event: FormEvent) {
    event.preventDefault();
    const trimmed = goal.trim();
    if (trimmed && !running) onRun(trimmed);
  }

  return (
    <form className="command-bar" onSubmit={submit}>
      <input
        aria-label="What should BlueDive do?"
        placeholder="What should BlueDive do?"
        value={goal}
        disabled={running}
        onChange={(e) => setGoal(e.target.value)}
      />
      <select
        aria-label="Mode"
        value={mode}
        disabled={running}
        onChange={(e) => onModeChange(e.target.value as Mode)}
      >
        <option value="dry-run">Dry run (safe)</option>
        <option value="drive">Drive (acts for real)</option>
        <option value="guide">Guide</option>
      </select>
      {running ? (
        <button type="button" className="danger" onClick={onStop}>
          Stop
        </button>
      ) : (
        <button type="submit" disabled={!goal.trim()}>
          Run
        </button>
      )}
    </form>
  );
}
