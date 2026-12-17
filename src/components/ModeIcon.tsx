import { Compass, Eye, MousePointerClick, StepForward } from "lucide-react";
import type { Mode } from "../lib/api";

/** One icon per mode, so the same picture means the same mode in the Dock and the dashboard. */
export function ModeIcon({ mode, size = 15 }: { mode: Mode; size?: number }) {
  switch (mode) {
    case "dry-run":
      return <Eye size={size} aria-hidden="true" />;
    case "guide":
      return <Compass size={size} aria-hidden="true" />;
    case "step":
      return <StepForward size={size} aria-hidden="true" />;
    case "drive":
      return <MousePointerClick size={size} aria-hidden="true" />;
  }
}
