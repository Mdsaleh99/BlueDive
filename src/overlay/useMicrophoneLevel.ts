import { useReducedMotion } from "motion/react";
import { useEffect, useState } from "react";
import { OVERLAY_LEVEL_EVENT, isLevelPayload } from "./overlayStatus";
import { useCoreEvent } from "../lib/useCoreEvent";

/** How quickly the shown level climbs towards a louder sound: most of the way in one step. */
const ATTACK = 0.6;
/** How quickly it falls back after a loud sound: slower, so the logo settles instead of twitching. */
const RELEASE = 0.25;
/** If no level arrives for this long (the microphone closed), the level falls back to silence. */
const SILENCE_AFTER_MILLISECONDS = 400;

/** Keeps a level inside 0 to 1, and treats anything that is not a number as silence. */
export function clampLevel(level: number): number {
  if (!Number.isFinite(level)) return 0;
  return Math.min(1, Math.max(0, level));
}

/**
 * Moves the shown level towards a newly measured one: quickly up, slowly down. Without this the
 * logo would jump with every tiny change in the voice.
 */
export function smoothLevel(previousLevel: number, measuredLevel: number): number {
  const target = clampLevel(measuredLevel);
  const rate = target > previousLevel ? ATTACK : RELEASE;
  return previousLevel + (target - previousLevel) * rate;
}

/**
 * How loudly the user is speaking right now, from 0 to 1, smoothed. The Dock uses it to make the
 * logo grow with the voice while it listens. People who asked their system for less motion get a
 * constant 0, so the logo stays still.
 */
export function useMicrophoneLevel(): number {
  const prefersReducedMotion = useReducedMotion();
  const [level, setLevel] = useState(0);
  const [lastUpdateAt, setLastUpdateAt] = useState(0);

  useCoreEvent(OVERLAY_LEVEL_EVENT, isLevelPayload, (payload) => {
    setLevel((previousLevel) => smoothLevel(previousLevel, payload.level));
    setLastUpdateAt(Date.now());
  });

  // Level events stop when listening ends. Without this the logo would stay as big as the last
  // sound it heard.
  useEffect(() => {
    if (level === 0) return;
    const timerId = window.setTimeout(() => setLevel(0), SILENCE_AFTER_MILLISECONDS);
    return () => window.clearTimeout(timerId);
  }, [level, lastUpdateAt]);

  return prefersReducedMotion ? 0 : level;
}
