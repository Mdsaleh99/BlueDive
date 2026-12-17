import { Button, Callout, Container, Flex, Heading, Text } from "@radix-ui/themes";
import { ActingPermission } from "./components/ActingPermission";
import { ActionLog } from "./components/ActionLog";
import { ConfirmPrompt } from "./components/ConfirmPrompt";
import { ModesOverview } from "./components/ModesOverview";
import { Settings } from "./components/Settings";
import { VoiceSettings } from "./features/voice/VoiceSettings";
import { tauriVoiceApi } from "./features/voice/voiceApi";
import { useActingConsent } from "./hooks/useActingConsent";
import { useRun } from "./hooks/useRun";
import { useSelectedMode } from "./hooks/useSelectedMode";
import { tauriApi } from "./lib/api";

/**
 * The whole window: the log of the current run, and settings. Goals are not typed here: the Dock
 * (Ctrl+Alt+Space) is where BlueDive is told what to do, by typing or by voice.
 */
export default function App() {
  const run = useRun(tauriApi);
  const actingConsent = useActingConsent(tauriApi);
  const selectedMode = useSelectedMode();

  return (
    <Container asChild size="2" p="4">
      <main>
        <Flex direction="column" gap="3">
          <header>
            <Heading size="6">BlueDive</Heading>
            <Text as="p" size="2" color="gray">
              Press Ctrl+Alt+Space to open the Dock and tell BlueDive what to do. Esc twice stops it.
            </Text>
          </header>

          <ModesOverview
            selectedMode={selectedMode.mode}
            isActingAllowed={actingConsent.isAllowed}
            problem={selectedMode.problem}
            onChoose={(mode) => void selectedMode.choose(mode)}
          />
          <ActingPermission
            isAllowed={actingConsent.isAllowed}
            problem={actingConsent.problem}
            onGrant={actingConsent.grant}
          />
          {run.running && (
            <Flex justify="end">
              <Button color="red" onClick={() => void run.stop()}>
                Stop
              </Button>
            </Flex>
          )}
          {run.error && (
            <Callout.Root color="red" role="alert">
              <Callout.Text>{run.error}</Callout.Text>
            </Callout.Root>
          )}
          <ActionLog entries={run.entries} />
          <Settings api={tauriApi} />
          <VoiceSettings api={tauriVoiceApi} />
        </Flex>

        {run.confirm && <ConfirmPrompt request={run.confirm} onAnswer={run.answer} />}
      </main>
    </Container>
  );
}
