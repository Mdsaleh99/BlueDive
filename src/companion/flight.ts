/**
 * The path the companion cursor takes from one place to the next.
 *
 * Pure maths with no clock and no DOM, so it is easy to test. The cursor leaves in a curve that
 * always bows upward, like a hand lifting and setting down, rather than sliding in a straight line.
 * Positions are pixels from the top-left corner of the screen (y grows downward).
 */

export interface Point {
  x: number;
  y: number;
}

/** A quadratic Bezier curve from `start` to `end` bent towards `control`. */
export interface Flight {
  start: Point;
  control: Point;
  end: Point;
  durationMilliseconds: number;
}

export interface Pose {
  point: Point;
  /** How far the cursor leans into the turn, in degrees. */
  tiltDegrees: number;
  /** 1 at rest, slightly larger mid-flight. */
  scale: number;
}

const SHORTEST_FLIGHT_MILLISECONDS = 180;
const LONGEST_FLIGHT_MILLISECONDS = 650;
/** Extra time per pixel travelled, so a long trip is slower than a short hop but never tedious. */
const MILLISECONDS_PER_PIXEL = 0.25;
/** How far the curve bows, as a share of the distance, and the most it may bow in pixels. */
const ARC_SHARE_OF_DISTANCE = 0.2;
const MAXIMUM_ARC_PIXELS = 120;
const MAXIMUM_TILT_DEGREES = 14;
const MIDFLIGHT_EXTRA_SCALE = 0.12;

export function flightDurationMilliseconds(distancePixels: number): number {
  const wanted = SHORTEST_FLIGHT_MILLISECONDS + distancePixels * MILLISECONDS_PER_PIXEL;
  return Math.min(LONGEST_FLIGHT_MILLISECONDS, Math.max(SHORTEST_FLIGHT_MILLISECONDS, wanted));
}

/** Plans the curve from `from` to `to`. */
export function planFlight(from: Point, to: Point): Flight {
  const deltaX = to.x - from.x;
  const deltaY = to.y - from.y;
  const distance = Math.hypot(deltaX, deltaY);
  const midpoint = { x: (from.x + to.x) / 2, y: (from.y + to.y) / 2 };
  if (distance === 0) {
    return { start: from, control: midpoint, end: to, durationMilliseconds: SHORTEST_FLIGHT_MILLISECONDS };
  }
  // The two sideways directions are (-dy, dx) and (dy, -dx); take the one that points up the screen.
  let normal = { x: -deltaY / distance, y: deltaX / distance };
  if (normal.y > 0 || (normal.y === 0 && normal.x > 0)) {
    normal = { x: -normal.x, y: -normal.y };
  }
  const lift = Math.min(MAXIMUM_ARC_PIXELS, distance * ARC_SHARE_OF_DISTANCE);
  return {
    start: from,
    control: { x: midpoint.x + normal.x * lift, y: midpoint.y + normal.y * lift },
    end: to,
    durationMilliseconds: flightDurationMilliseconds(distance),
  };
}

/** Starts slowly, speeds up, and settles gently. Maps 0 to 1 onto 0 to 1. */
export function easeInOutCubic(progress: number): number {
  return progress < 0.5 ? 4 * progress ** 3 : 1 - (-2 * progress + 2) ** 3 / 2;
}

/** Where the cursor is, and how it leans, `progress` (0 to 1) of the way along the curve. */
export function poseAt(flight: Flight, progress: number): Pose {
  const along = Math.min(1, Math.max(0, progress));
  const behind = (1 - along) ** 2;
  const bend = 2 * (1 - along) * along;
  const ahead = along ** 2;
  const point = {
    x: behind * flight.start.x + bend * flight.control.x + ahead * flight.end.x,
    y: behind * flight.start.y + bend * flight.control.y + ahead * flight.end.y,
  };
  // The direction of travel at this moment (the curve's tangent) decides the lean.
  const heading = {
    x: 2 * (1 - along) * (flight.control.x - flight.start.x) + 2 * along * (flight.end.x - flight.control.x),
    y: 2 * (1 - along) * (flight.control.y - flight.start.y) + 2 * along * (flight.end.y - flight.control.y),
  };
  const midflight = Math.sin(Math.PI * along);
  const angle = (Math.atan2(heading.y, heading.x) * 180) / Math.PI;
  const lean = Math.max(-MAXIMUM_TILT_DEGREES, Math.min(MAXIMUM_TILT_DEGREES, (angle / 6) * midflight));
  return { point, tiltDegrees: lean, scale: 1 + MIDFLIGHT_EXTRA_SCALE * midflight };
}
