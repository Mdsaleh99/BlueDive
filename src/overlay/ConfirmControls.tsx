import { Button, Progress } from "@radix-ui/themes";

interface ConfirmControlsProps {
  onApprove: () => void;
  onDecline: () => void;
}

/** The two answers to a confirmation, written as words so there is nothing to decode. */
export function ConfirmControls({ onApprove, onDecline }: ConfirmControlsProps) {
  return (
    <>
      <Button className="control-button" variant="ghost" color="gray" radius="large" size="1" onClick={onDecline}>
        Decline
      </Button>
      <Button className="control-button" variant="solid" color="gray" highContrast radius="large" size="1" onClick={onApprove}>
        Approve
      </Button>
    </>
  );
}

interface CountdownLineProps {
  /** Seconds left to answer. */
  remainingSeconds: number;
  /** The time limit the countdown started from. */
  totalSeconds: number;
}

/** A thin line along the bottom edge of the pill that shortens as the time to answer runs out. */
export function CountdownLine({ remainingSeconds, totalSeconds }: CountdownLineProps) {
  return (
    <Progress
      className="pill-countdown"
      size="1"
      color="amber"
      radius="none"
      value={remainingSeconds}
      max={totalSeconds}
      aria-label="Time left to answer"
    />
  );
}
