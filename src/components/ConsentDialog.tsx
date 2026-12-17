import { Button, Checkbox, Dialog, Flex, Text } from "@radix-ui/themes";
import { useState } from "react";

interface ConsentDialogProps {
  onAccept: () => void;
  onCancel: () => void;
}

/**
 * The acting modes let BlueDive move the mouse and type for real, so the user must agree explicitly.
 * Consent lasts only for the current session of the app.
 */
export function ConsentDialog({ onAccept, onCancel }: ConsentDialogProps) {
  const [understood, setUnderstood] = useState(false);

  return (
    // The dialog is open for exactly as long as it is on screen. Esc and Cancel both cancel.
    <Dialog.Root open onOpenChange={(isOpen) => !isOpen && onCancel()}>
      <Dialog.Content maxWidth="440px">
        <Dialog.Title>Let BlueDive control this computer?</Dialog.Title>
        <Dialog.Description size="2" color="gray">
          Please read this before you continue.
        </Dialog.Description>
        <ul>
          <li>BlueDive will move the mouse, click and type on your screen.</li>
          <li>Screenshots are sent to the AI provider you configured.</li>
          <li>Press Esc twice at any time to stop immediately.</li>
          <li>Risky actions (delete, send, close) still ask you first.</li>
        </ul>
        <Text as="label" size="2">
          <Flex gap="2" align="center">
            <Checkbox checked={understood} onCheckedChange={(checked) => setUnderstood(checked === true)} />
            I understand and accept this
          </Flex>
        </Text>
        <Flex gap="3" mt="4" justify="end">
          <Dialog.Close>
            <Button variant="soft" color="gray">
              Cancel
            </Button>
          </Dialog.Close>
          <Button disabled={!understood} onClick={onAccept}>
            Allow BlueDive to act
          </Button>
        </Flex>
      </Dialog.Content>
    </Dialog.Root>
  );
}
