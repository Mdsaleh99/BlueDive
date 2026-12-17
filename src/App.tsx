import { Callout, Container, Flex, Heading, Text } from "@radix-ui/themes";
import { useState } from "react";
import { ActionLog } from "./components/ActionLog";
import { CommandBar } from "./components/CommandBar";
import { ConfirmPrompt } from "./components/ConfirmPrompt";
import { ConsentDialog } from "./components/ConsentDialog";
import { Settings } from "./components/Settings";
import { VoiceSettings } from "./features/voice/VoiceSettings";
import { tauriVoiceApi } from "./features/voice/voiceApi";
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
    <Container asChild size="2" p="4">
      <main>
        <Flex direction="column" gap="3">
          <header>
            <Heading size="6">BlueDive</Heading>
            <Text as="p" size="2" color="gray">
              Tell it what to do. It looks at your screen and does it. Esc twice stops it.
            </Text>
          </header>

          <CommandBar
            running={run.running}
            mode={mode}
            onModeChange={chooseMode}
            onRun={(goal) => void run.start(goal, mode)}
            onStop={run.stop}
          />
          {run.error && (
            <Callout.Root color="red" role="alert">
              <Callout.Text>{run.error}</Callout.Text>
            </Callout.Root>
          )}
          <ActionLog entries={run.entries} />
          <Settings api={tauriApi} />
          <VoiceSettings api={tauriVoiceApi} />
        </Flex>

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
    </Container>
  );
}
