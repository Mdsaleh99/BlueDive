import { Badge, Button, Callout, Flex, Text } from "@radix-ui/themes";
import { useState } from "react";
import { ConsentDialog } from "./ConsentDialog";

interface ActingPermissionProps {
  isAllowed: boolean;
  /** Set when saving the agreement failed. */
  problem: string | null;
  /** Records the agreement in the core. */
  onGrant: () => Promise<void>;
}

/**
 * Where the user agrees, once per session, to let BlueDive click and type for real. The two
 * modes that act ("One step at a time" and "Do it for me") can be chosen only after this, and
 * the core checks the agreement again for every run.
 */
export function ActingPermission({ isAllowed, problem, onGrant }: ActingPermissionProps) {
  const [isAsking, setIsAsking] = useState(false);

  async function acceptAndClose(): Promise<void> {
    await onGrant();
    setIsAsking(false);
  }

  return (
    <Flex direction="column" gap="2">
      <Flex align="center" justify="between" gap="3">
        <Text size="2">Clicking and typing for real ("One step at a time" and "Do it for me")</Text>
        {isAllowed ? (
          <Badge color="green">Allowed for this session</Badge>
        ) : (
          <Button variant="soft" onClick={() => setIsAsking(true)}>
            Allow
          </Button>
        )}
      </Flex>
      {problem !== null && (
        <Callout.Root color="red" role="alert">
          <Callout.Text>{problem}</Callout.Text>
        </Callout.Root>
      )}
      {isAsking && <ConsentDialog onAccept={() => void acceptAndClose()} onCancel={() => setIsAsking(false)} />}
    </Flex>
  );
}
