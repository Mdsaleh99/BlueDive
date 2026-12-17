import { IconButton, Tooltip } from "@radix-ui/themes";
import { Mic } from "lucide-react";
import { type MouseEvent, useEffect, useState } from "react";

/** How long the "Double-click" hint stays after a single click, in milliseconds. */
const HINT_VISIBLE_MILLISECONDS = 2_500;

interface HandsFreeButtonProps {
  /** True while hands-free listening is on. */
  isOn: boolean;
  onStart: () => void;
  onStop: () => void;
}

/**
 * The microphone button. Hands-free keeps the microphone open, so turning it on takes a
 * deliberate double-click: a single click only shows a hint, and cannot open the microphone by
 * accident. One click while it is on turns it off.
 */
export function HandsFreeButton({ isOn, onStart, onStop }: HandsFreeButtonProps) {
  const [isHintOpen, setIsHintOpen] = useState(false);

  // The hint goes away by itself.
  useEffect(() => {
    if (!isHintOpen) return;
    const timerId = window.setTimeout(() => setIsHintOpen(false), HINT_VISIBLE_MILLISECONDS);
    return () => window.clearTimeout(timerId);
  }, [isHintOpen]);

  function handleClick(event: MouseEvent) {
    if (isOn) {
      onStop();
    } else if (event.detail >= 2) {
      setIsHintOpen(false);
      onStart();
    } else {
      setIsHintOpen(true);
    }
  }

  return (
    <Tooltip
      content={isOn ? "Stop hands-free" : "Double-click for hands-free"}
      open={isHintOpen || undefined}
    >
      <IconButton
        className="control-button hands-free-button"
        variant={isOn ? "solid" : "ghost"}
        color="gray"
        highContrast={isOn}
        radius="large"
        size="1"
        aria-label={isOn ? "Stop hands-free listening" : "Start hands-free listening"}
        aria-pressed={isOn}
        onClick={handleClick}
      >
        <Mic size={15} aria-hidden="true" />
      </IconButton>
    </Tooltip>
  );
}
