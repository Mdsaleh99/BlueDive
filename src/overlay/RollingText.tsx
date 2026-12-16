import clsx from "clsx";
import { AnimatePresence, motion } from "motion/react";

interface RollingTextProps {
  text: string;
  className?: string;
  /** When true, a soft band of light sweeps across the text, to show that work is going on. */
  isShimmering?: boolean;
}

/**
 * Text that rolls upward into place when it changes: the old text slides up and out while the
 * new text slides up in behind it. The motion shows that something changed, and nothing else
 * moves.
 *
 * It is hidden from screen readers on purpose: the Dock has one live region that announces every
 * change, and a second reading would only repeat it.
 */
export function RollingText({ text, className, isShimmering = false }: RollingTextProps) {
  return (
    <span
      className={clsx("rolling-text", className)}
      data-shimmering={isShimmering}
      aria-hidden="true"
    >
      <AnimatePresence initial={false} mode="popLayout">
        <motion.span
          key={text}
          className="rolling-line"
          initial={{ y: "70%", opacity: 0 }}
          animate={{ y: "0%", opacity: 1 }}
          exit={{ y: "-70%", opacity: 0 }}
          transition={{ duration: 0.2, ease: [0.2, 0, 0, 1] }}
        >
          {text}
        </motion.span>
      </AnimatePresence>
    </span>
  );
}
