import { useState } from "react";
import "./App.css";
import { ActionLog } from "./components/ActionLog";
import { CommandBar } from "./components/CommandBar";
import { ConfirmPrompt } from "./components/ConfirmPrompt";
import { ConsentDialog } from "./components/ConsentDialog";
import { Settings } from "./components/Settings";
import { useRun } from "./hooks/useRun";
import { type Mode, tauriApi } from "./lib/api";

/** The whole window: command bar, action log, and settings. */
export default function App() {
  const run = useRun(tauriApi);
  const [mode, setMode] = useState<Mode>("dry-run");
  const [driveConsented, setDriveConsented] = useState(false);
  const [askingConsent, setAskingConsent] = useState(false);

  /** Drive mode needs explicit consent once per session. */
  function chooseMode(next: Mode) {
    if (next === "drive" && !driveConsented) {
      setAskingConsent(true);
    } else {
      setMode(next);
    }
  }

  return (
    <main className="app">
      <header>
        <h1>BlueDive</h1>
        <p className="muted">Tell it what to do. It looks at your screen and does it. Esc twice stops it.</p>
      </header>

      <CommandBar
        running={run.running}
        mode={mode}
        onModeChange={chooseMode}
        onRun={(goal) => void run.start(goal, mode)}
        onStop={run.stop}
      />
      {run.error && (
        <p role="alert" className="error">
          {run.error}
        </p>
      )}
      <ActionLog entries={run.entries} />
      <Settings api={tauriApi} />

      {askingConsent && (
        <ConsentDialog
          onAccept={() => {
            setDriveConsented(true);
            setMode("drive");
            setAskingConsent(false);
          }}
          onCancel={() => setAskingConsent(false)}
        />
      )}
      {run.confirm && <ConfirmPrompt request={run.confirm} onAnswer={run.answer} />}
    </main>
  );
}
