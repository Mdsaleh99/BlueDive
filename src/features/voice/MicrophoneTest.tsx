import { Button, Callout, Flex, Progress, Text } from "@radix-ui/themes";
import type { MicrophoneTest as MicrophoneTestState } from "./useMicrophoneTest";

interface MicrophoneTestProps {
  microphoneTest: MicrophoneTestState;
}

/** A button that listens for two seconds, shows the live level, and says whether it worked. */
export function MicrophoneTest({ microphoneTest }: MicrophoneTestProps) {
  const { level, report, isTesting, runTest, error } = microphoneTest;

  return (
    <Flex direction="column" gap="2">
      <Flex align="center" gap="3">
        <Button variant="soft" disabled={isTesting} onClick={() => void runTest()}>
          {isTesting ? "Listening…" : "Test microphone"}
        </Button>
        <Progress
          value={Math.round(level * 100)}
          max={100}
          aria-label="Microphone level"
          style={{ flex: 1 }}
        />
      </Flex>
      {report !== null && (
        <Callout.Root color={report.soundArrives ? "green" : "amber"} role="status">
          <Callout.Text>{report.verdict}</Callout.Text>
        </Callout.Root>
      )}
      {error !== null && (
        <Callout.Root color="red" role="alert">
          <Callout.Text>{error}</Callout.Text>
        </Callout.Root>
      )}
      {report === null && error === null && !isTesting && (
        <Text size="1" color="gray">
          Say a few words after pressing the button. Nothing is recorded or kept.
        </Text>
      )}
    </Flex>
  );
}
