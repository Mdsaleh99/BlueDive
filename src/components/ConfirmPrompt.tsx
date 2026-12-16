import { AlertDialog, Button, Code, Flex, Text } from "@radix-ui/themes";
import type { ConfirmRequest } from "../hooks/useRun";

interface ConfirmPromptProps {
  request: ConfirmRequest;
  onAnswer: (approve: boolean) => void;
}

/** Asks the user to approve or decline one risky action. Declining stops the run. */
export function ConfirmPrompt({ request, onAnswer }: ConfirmPromptProps) {
  return (
    // The prompt is open for exactly as long as it is on screen, so `open` is always true.
    // Esc is ignored on purpose: the user must choose, and Esc twice already stops the run.
    <AlertDialog.Root open>
      <AlertDialog.Content maxWidth="440px" onEscapeKeyDown={(event) => event.preventDefault()}>
        <AlertDialog.Title>Approve this action?</AlertDialog.Title>
        <AlertDialog.Description>{request.reason}</AlertDialog.Description>
        <Flex direction="column" gap="2" mt="3">
          <Code>{request.command}</Code>
          <Text size="2" color="gray">
            No answer within 30 seconds counts as "no".
          </Text>
        </Flex>
        <Flex gap="3" mt="4" justify="end">
          <AlertDialog.Cancel>
            <Button color="red" variant="soft" onClick={() => onAnswer(false)}>
              Decline and stop
            </Button>
          </AlertDialog.Cancel>
          <AlertDialog.Action>
            <Button onClick={() => onAnswer(true)}>Approve</Button>
          </AlertDialog.Action>
        </Flex>
      </AlertDialog.Content>
    </AlertDialog.Root>
  );
}
