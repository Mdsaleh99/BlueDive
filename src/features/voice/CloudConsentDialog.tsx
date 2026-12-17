import { AlertDialog, Button, Flex } from "@radix-ui/themes";

interface CloudConsentDialogProps {
  /** What the user is turning on, for example "Gemini speech" or "Gemini in hands-free mode". */
  featureName: string;
  onAccept: () => void;
  onDecline: () => void;
}

/**
 * Cloud speech sends the user's voice to another company, so it is only turned on after they
 * have read, in plain words, what is sent and to whom. The answer is saved once.
 */
export function CloudConsentDialog({ featureName, onAccept, onDecline }: CloudConsentDialogProps) {
  return (
    // The dialog is open for exactly as long as it is on screen. Esc counts as "No".
    <AlertDialog.Root open onOpenChange={(isOpen) => !isOpen && onDecline()}>
      <AlertDialog.Content maxWidth="440px">
        <AlertDialog.Title>Turn on {featureName}?</AlertDialog.Title>
        <AlertDialog.Description size="2">
          Your voice recording is sent to Google, using your Gemini key, while you speak. Nothing is
          kept by BlueDive. Choose the models on this computer instead if you want your voice to
          stay here.
        </AlertDialog.Description>
        <Flex gap="3" mt="4" justify="end">
          <AlertDialog.Cancel>
            <Button variant="soft" color="gray">
              No, keep it on this computer
            </Button>
          </AlertDialog.Cancel>
          <AlertDialog.Action>
            <Button onClick={onAccept}>Yes, send my voice to Google</Button>
          </AlertDialog.Action>
        </Flex>
      </AlertDialog.Content>
    </AlertDialog.Root>
  );
}
