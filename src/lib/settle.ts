import { useEffect, useRef, useState } from "react";

const EASE_MS = 320;

/**
 * The displayed value eases toward the measured one. The first reading appears
 * at once, so a gauge does not count up from zero. Further readings move.
 */
export function useSettled(value: number | null, ms = EASE_MS): number | null {
  const [shown, setShown] = useState(value);
  const shownRef = useRef(value);
  const seen = useRef(false);

  useEffect(() => {
    if (value === null) {
      shownRef.current = null;
      setShown(null);
      return;
    }

    const from = shownRef.current;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (!seen.current || from === null || from === value || reduce) {
      seen.current = true;
      shownRef.current = value;
      setShown(value);
      return;
    }

    const start = performance.now();
    let frame = 0;
    const tick = (now: number) => {
      const t = Math.min(1, (now - start) / ms);
      const eased = 1 - (1 - t) ** 3;
      const next = from + (value - from) * eased;
      shownRef.current = next;
      setShown(next);
      if (t < 1) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [value, ms]);

  return shown;
}
