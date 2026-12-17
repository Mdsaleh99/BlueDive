import { type MotionValue, animate, motion, useMotionValue, useReducedMotion, useSpring } from "motion/react";
import { useEffect, useState } from "react";
import { CURSOR_PATH } from "../overlay/Logo";
import { type CompanionAction, isClickKind } from "./companionAction";
import { easeInOutCubic, planFlight, poseAt } from "./flight";

/** The part of the logo's drawing that holds the cursor, cropped so the cursor fills its box. */
const CURSOR_VIEW_BOX = "170 70 160 175";
/** Where the cursor's tip sits inside that box, in pixels at the size below. */
const CURSOR_TIP_OFFSET = { x: 3.4, y: 3.3 };
/** How strongly each trailing dot lags behind the cursor; softer springs trail further back. */
const TRAIL_STIFFNESS = [420, 260, 160];
const RIPPLE_SECONDS = 0.5;

interface Ripple {
  key: number;
  x: number;
  y: number;
  /** Seconds to wait so the ripple starts when the cursor lands. */
  delaySeconds: number;
}

interface CompanionCursorProps {
  action: CompanionAction | null;
  /** Changes with every action, so the cursor flies again even to the same spot. */
  sequence: number;
}

function TrailDot({ x, y, stiffness }: { x: MotionValue<number>; y: MotionValue<number>; stiffness: number }) {
  const followX = useSpring(x, { stiffness, damping: 30 });
  const followY = useSpring(y, { stiffness, damping: 30 });
  return <motion.span className="companion-trail-dot" style={{ x: followX, y: followY }} />;
}

/**
 * The BlueDive cursor. It flies to the place of each action along a curve, leaves a short trail,
 * and ripples where a click lands. People who asked for less motion see it jump with no trail.
 */
export function CompanionCursor({ action, sequence }: CompanionCursorProps) {
  const isReducedMotion = useReducedMotion() ?? false;
  const x = useMotionValue(window.innerWidth / 2);
  const y = useMotionValue(window.innerHeight / 2);
  const tiltDegrees = useMotionValue(0);
  const scale = useMotionValue(1);
  const [ripple, setRipple] = useState<Ripple | null>(null);

  useEffect(() => {
    if (action === null || action.x === null || action.y === null) return;
    const target = { x: action.x, y: action.y };
    // A new action starts from wherever the cursor is now, so it never jumps back.
    const flight = planFlight({ x: x.get(), y: y.get() }, target);
    const flightSeconds = isReducedMotion ? 0 : flight.durationMilliseconds / 1000;
    if (isClickKind(action.kind)) {
      setRipple({ key: sequence, x: target.x, y: target.y, delaySeconds: flightSeconds });
    }
    if (isReducedMotion) {
      x.set(target.x);
      y.set(target.y);
      return;
    }
    const controls = animate(0, 1, {
      duration: flightSeconds,
      ease: easeInOutCubic,
      onUpdate: (progress) => {
        const pose = poseAt(flight, progress);
        x.set(pose.point.x);
        y.set(pose.point.y);
        tiltDegrees.set(pose.tiltDegrees);
        scale.set(pose.scale);
      },
    });
    // A stopped animation cannot restart, so each action makes a new one; the next action stops this one.
    return () => controls.stop();
  }, [action, sequence, isReducedMotion, x, y, tiltDegrees, scale]);

  // Nothing stays on screen after the run.
  useEffect(() => {
    if (action === null) setRipple(null);
  }, [action]);

  if (action === null) return null;

  return (
    <>
      {!isReducedMotion &&
        TRAIL_STIFFNESS.map((stiffness) => <TrailDot key={stiffness} x={x} y={y} stiffness={stiffness} />)}
      {ripple !== null && (
        <motion.span
          key={ripple.key}
          className="companion-ripple"
          style={{ left: ripple.x, top: ripple.y }}
          initial={{ opacity: 0.8, scale: 0.2 }}
          animate={{ opacity: 0, scale: 1.6 }}
          transition={{ delay: ripple.delaySeconds, duration: RIPPLE_SECONDS, ease: "easeOut" }}
        />
      )}
      <motion.div
        className="companion-cursor"
        data-testid="companion-cursor"
        style={{ x, y, rotate: tiltDegrees, scale, marginLeft: -CURSOR_TIP_OFFSET.x, marginTop: -CURSOR_TIP_OFFSET.y }}
      >
        <svg viewBox={CURSOR_VIEW_BOX} aria-hidden="true" focusable="false">
          <path d={CURSOR_PATH} className="companion-cursor-shape" />
        </svg>
      </motion.div>
    </>
  );
}
