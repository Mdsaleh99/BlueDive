import { motion, type Variants } from "motion/react";
import { useId } from "react";
import type { OverlayState } from "./overlayStatus";

/**
 * The BlueDive mark, animated for each state of the Dock.
 *
 * The mark is two shapes: a sky-blue slab and a dark cursor. The slab stays still while the
 * cursor moves on its own, so every state can be told apart by how the cursor behaves:
 *
 * - ready, listening, thinking: the cursor breathes (thinking also sweeps a shimmer over the slab)
 * - working: the cursor "dives" along a short arc, leaving a fading trail
 * - needsYou, needsNext: the cursor holds still, waiting for the user
 * - paused: the cursor dims
 * - error: the cursor shakes once
 * - done: the cursor lands with a small bounce and a check mark draws itself
 *
 * Reduced motion is handled once, by `<MotionConfig reducedMotion="user">` around the Dock.
 */

/** The logo's drawing area. The two paths below are drawn inside it. */
export const LOGO_VIEW_BOX = "0 0 322.213 237.788";

/** Outline of the sky-blue slab. */
const SLAB_PATH =
  "M50.232 82.503 L236.152 4.312 C263.894 -7.355 286.384 5.469 286.384 32.955 L286.384 78.75 C286.384 106.237 263.894 137.977 236.152 149.645 L50.232 227.836 C22.49 239.503 0 226.679 0 199.192 L0 153.398 C0 125.911 22.49 94.17 50.232 82.503 Z";

/** Outline of the dark cursor. */
export const CURSOR_PATH =
  "M179.592 114.709 C171.056 89.338 190.754 75.026 213.078 84.784 L299.091 121.865 C322.071 131.623 322.728 158.295 299.091 166.752 L274.14 175.859 C265.605 179.112 261.665 184.316 258.382 192.773 L247.877 218.144 C239.341 239.612 209.795 235.058 203.229 213.59 Z";

/** The check mark that draws itself when a run is done. */
const CHECK_PATH = "M243 197 L257 211 L283 182";

/** How far the cursor travels in one dive, in logo units (the logo is about 320 units wide). */
const DIVE_DISTANCE = { x: 36, y: 30, rotation: 10 };

/** How many fading copies follow the cursor during a dive, and how far apart they trail. */
const TRAIL_LENGTH = 3;
const TRAIL_DELAY_SECONDS = 0.07;

/** One dive: the cursor swoops out along an arc and returns. */
const diveKeyframes = {
  x: [0, DIVE_DISTANCE.x, 0],
  y: [0, DIVE_DISTANCE.y, 0],
  rotate: [0, DIVE_DISTANCE.rotation, 0],
};

const diveTransition = {
  duration: 1.1,
  times: [0, 0.5, 1],
  ease: "easeInOut" as const,
  repeat: Infinity,
  repeatDelay: 0.5,
};

/** The slow floating motion of an idle cursor. */
const breathing = {
  y: [0, -12, 0],
  scale: [1, 1.03, 1],
  transition: { duration: 3.6, ease: "easeInOut" as const, repeat: Infinity },
};

/** A cursor at rest: back at its starting place, full size and full strength. */
const atRest = { x: 0, y: 0, rotate: 0, scale: 1, opacity: 1 };

const cursorVariants: Variants = {
  ready: breathing,
  listening: breathing,
  thinking: {
    ...breathing,
    transition: { ...breathing.transition, duration: 2 },
  },
  working: { ...diveKeyframes, opacity: 1, scale: 1, transition: diveTransition },
  needsYou: { ...atRest, transition: { type: "spring", stiffness: 260, damping: 22 } },
  needsNext: { ...atRest, transition: { type: "spring", stiffness: 260, damping: 22 } },
  paused: { ...atRest, opacity: 0.6, transition: { duration: 0.3 } },
  error: {
    ...atRest,
    x: [0, -10, 10, -8, 8, -4, 0],
    transition: { duration: 0.36, ease: "easeOut" },
  },
  done: {
    ...atRest,
    scale: [1.18, 1],
    transition: { type: "spring", stiffness: 380, damping: 14 },
  },
};

/** Keeps the cursor turning and scaling around its own centre instead of the logo's corner. */
const aroundOwnCentre = { transformBox: "fill-box", transformOrigin: "center" } as const;

interface LogoProps {
  /** The state to show, or `null` for the resting logo. */
  state: OverlayState | null;
}

/** The animated BlueDive mark. It is decorative: the status text carries the meaning. */
export function Logo({ state }: LogoProps) {
  const uniqueId = useId();
  const slabClipId = `${uniqueId}-slab`;
  const shimmerId = `${uniqueId}-shimmer`;
  const currentState = state ?? "ready";

  return (
    <svg className="dock-logo" viewBox={LOGO_VIEW_BOX} aria-hidden="true" focusable="false">
      <defs>
        <clipPath id={slabClipId}>
          <path d={SLAB_PATH} />
        </clipPath>
        <linearGradient id={shimmerId} x1="0" x2="1" y1="0" y2="0">
          <stop offset="0" stopColor="#fff" stopOpacity="0" />
          <stop offset="0.5" stopColor="#fff" stopOpacity="0.55" />
          <stop offset="1" stopColor="#fff" stopOpacity="0" />
        </linearGradient>
      </defs>

      <path className="logo-slab" d={SLAB_PATH} />

      {currentState === "thinking" && (
        <g clipPath={`url(#${slabClipId})`}>
          <motion.rect
            y={-20}
            width={110}
            height={280}
            fill={`url(#${shimmerId})`}
            transform="skewX(-20)"
            initial={{ x: -140 }}
            animate={{ x: 340 }}
            transition={{ duration: 1.4, ease: "easeInOut", repeat: Infinity, repeatDelay: 0.3 }}
          />
        </g>
      )}

      {currentState === "working" &&
        Array.from({ length: TRAIL_LENGTH }, (_, index) => (
          <motion.path
            key={index}
            className="logo-cursor-ghost"
            d={CURSOR_PATH}
            style={aroundOwnCentre}
            initial={{ opacity: 0 }}
            animate={{ ...diveKeyframes, opacity: 0.32 - index * 0.1 }}
            transition={{
              ...diveTransition,
              delay: (index + 1) * TRAIL_DELAY_SECONDS,
              // Fade in once, then follow the dive.
              opacity: { duration: 0.2 },
            }}
          />
        ))}

      <motion.path
        className="logo-cursor"
        d={CURSOR_PATH}
        style={aroundOwnCentre}
        variants={cursorVariants}
        initial={false}
        animate={currentState}
      />

      {currentState === "done" && (
        <g>
          <motion.circle
            className="logo-badge"
            cx={262}
            cy={196}
            r={42}
            initial={{ scale: 0 }}
            animate={{ scale: 1 }}
            transition={{ type: "spring", stiffness: 420, damping: 18, delay: 0.12 }}
            style={aroundOwnCentre}
          />
          <motion.path
            className="logo-check"
            d={CHECK_PATH}
            initial={{ pathLength: 0 }}
            animate={{ pathLength: 1 }}
            transition={{ duration: 0.3, ease: "easeOut", delay: 0.3 }}
          />
        </g>
      )}
    </svg>
  );
}
