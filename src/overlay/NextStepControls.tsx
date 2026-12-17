import { Button } from "@radix-ui/themes";

interface NextStepControlsProps {
  onNext: () => void;
  onStop: () => void;
}

/** The two answers to "show the next step?", written as words so there is nothing to decode. */
export function NextStepControls({ onNext, onStop }: NextStepControlsProps) {
  return (
    <>
      <Button className="control-button" variant="ghost" color="gray" radius="large" size="1" onClick={onStop}>
        Stop
      </Button>
      <Button className="control-button" variant="solid" color="gray" highContrast radius="large" size="1" onClick={onNext}>
        Next
      </Button>
    </>
  );
}
