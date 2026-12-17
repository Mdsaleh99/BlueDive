import { useCallback, useEffect, useState } from "react";
import type { Mode } from "../lib/api";
import { MODES_IN_ORDER } from "../lib/modeNames";
import { MODE_SELECTED_EVENT, getSelectedMode, selectMode } from "../lib/modeCommands";
import { useCoreEvent } from "../lib/useCoreEvent";

function isMode(value: unknown): value is Mode {
  return MODES_IN_ORDER.some((mode) => mode === value);
}

/**
 * The mode goals use, shared by the dashboard and the Dock. The core owns the choice, so a change
 * made in one window shows up in the other. `choose` fails with a readable message when the core
 * refuses (for example an acting mode before the user agreed); the mode then stays as it was.
 */
export function useSelectedMode() {
  const [mode, setMode] = useState<Mode>("dry-run");
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    let isCurrent = true;
    async function readMode(): Promise<void> {
      try {
        const current = await getSelectedMode();
        if (isCurrent) setMode(current);
      } catch (readError) {
        console.error("Could not read the selected mode:", readError);
      }
    }
    void readMode();
    return () => {
      isCurrent = false;
    };
  }, []);

  useCoreEvent(MODE_SELECTED_EVENT, isMode, setMode);

  const choose = useCallback(async (next: Mode) => {
    try {
      await selectMode(next);
      setProblem(null);
    } catch (chooseError) {
      setProblem(String(chooseError));
    }
  }, []);

  return { mode, problem, choose };
}
