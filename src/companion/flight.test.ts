import { describe, expect, it } from "vitest";
import { easeInOutCubic, flightDurationMilliseconds, planFlight, poseAt } from "./flight";

describe("flights", () => {
  it("a_flight_starts_at_the_start_and_ends_at_the_target", () => {
    const flight = planFlight({ x: 100, y: 800 }, { x: 900, y: 200 });
    expect(poseAt(flight, 0).point).toEqual({ x: 100, y: 800 });
    const landing = poseAt(flight, 1).point;
    expect(landing.x).toBeCloseTo(900);
    expect(landing.y).toBeCloseTo(200);
  });

  it("a_flight_always_arcs_upward", () => {
    for (const [from, to] of [
      [{ x: 0, y: 500 }, { x: 800, y: 500 }],
      [{ x: 800, y: 500 }, { x: 0, y: 500 }],
      [{ x: 300, y: 100 }, { x: 300, y: 900 }],
      [{ x: 300, y: 900 }, { x: 300, y: 100 }],
    ] as const) {
      const flight = planFlight(from, to);
      const midpointY = (from.y + to.y) / 2;
      expect(flight.control.y, `${JSON.stringify(from)} to ${JSON.stringify(to)}`).toBeLessThan(midpointY);
    }
  });

  it("a_short_hop_is_not_faster_than_the_minimum_and_a_long_one_is_capped", () => {
    expect(flightDurationMilliseconds(0)).toBe(180);
    expect(flightDurationMilliseconds(10)).toBeGreaterThanOrEqual(180);
    expect(flightDurationMilliseconds(100_000)).toBe(650);
    expect(flightDurationMilliseconds(800)).toBeGreaterThan(flightDurationMilliseconds(100));
  });

  it("a_flight_to_the_same_place_stays_put", () => {
    const flight = planFlight({ x: 50, y: 50 }, { x: 50, y: 50 });
    expect(poseAt(flight, 0.5).point).toEqual({ x: 50, y: 50 });
    expect(Number.isFinite(poseAt(flight, 0.5).tiltDegrees)).toBe(true);
  });

  it("the_cursor_leans_only_while_it_is_moving_and_never_too_far", () => {
    const flight = planFlight({ x: 0, y: 900 }, { x: 1900, y: 100 });
    expect(poseAt(flight, 0).tiltDegrees).toBeCloseTo(0);
    expect(poseAt(flight, 1).tiltDegrees).toBeCloseTo(0);
    for (let step = 0; step <= 20; step += 1) {
      expect(Math.abs(poseAt(flight, step / 20).tiltDegrees)).toBeLessThanOrEqual(14);
    }
  });

  it("progress_outside_zero_to_one_is_held_at_the_ends", () => {
    const flight = planFlight({ x: 0, y: 0 }, { x: 100, y: 100 });
    expect(poseAt(flight, -5).point).toEqual(poseAt(flight, 0).point);
    expect(poseAt(flight, 5).point).toEqual(poseAt(flight, 1).point);
  });

  it("easing_starts_slow_and_ends_at_one", () => {
    expect(easeInOutCubic(0)).toBe(0);
    expect(easeInOutCubic(1)).toBe(1);
    expect(easeInOutCubic(0.25)).toBeLessThan(0.25);
    expect(easeInOutCubic(0.5)).toBeCloseTo(0.5);
  });
});
