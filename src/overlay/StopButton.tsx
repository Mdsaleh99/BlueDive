import { Button, Tooltip } from "@radix-ui/themes";
import { Square } from "lucide-react";

interface StopButtonProps {
  onStop: () => void;
}

/** The Stop button at the right end of the pill. Esc pressed twice does the same. */
export function StopButton({ onStop }: StopButtonProps) {
  return (
    <Tooltip content="Stop (Esc twice)">
      <Button className="control-button stop-button" variant="soft" color="gray" radius="large" size="1" onClick={onStop}>
        <Square size={9} strokeWidth={0} fill="currentColor" aria-hidden="true" />
        Stop
      </Button>
    </Tooltip>
  );
}
