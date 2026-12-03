// The panel a map cell or a list cell opens: where it sits, what takes the
// focus in it, and what shuts it.

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

/** Where the panel sits: beside the cell it belongs to, but always on screen. */
interface Placement {
  left: number;
  top: number;
}

const MARGIN = 8;

/** Place a cell's panel against its trigger while it is open, pushed back
 *  inside the viewport where it would hang off an edge, and give the focus to
 *  the first thing in it that `focusable` selects. Escape shuts it and gives
 *  the focus back to the trigger. `width` and `fallbackHeight` are its size
 *  until it has been measured. */
export function usePanelPlacement(
  width: number,
  fallbackHeight: number,
  focusable: string,
) {
  const [open, setOpen] = useState(false);
  const [place, setPlace] = useState<Placement | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);

  const position = useCallback(() => {
    const anchor = trigger.current?.getBoundingClientRect();
    if (!anchor) return;
    const height = panel.current?.offsetHeight ?? fallbackHeight;
    const across = panel.current?.offsetWidth ?? width;
    const left = Math.max(
      MARGIN,
      Math.min(anchor.left, window.innerWidth - across - MARGIN),
    );
    // Below the cell where it fits, above it where it does not.
    const below = anchor.bottom + 4;
    const top =
      below + height + MARGIN > window.innerHeight
        ? Math.max(MARGIN, anchor.top - height - 4)
        : below;
    setPlace({ left, top });
  }, [width, fallbackHeight]);

  useLayoutEffect(() => {
    if (!open) return;
    position();
  }, [open, position]);

  // Focus follows the placement rather than the opening: the panel is hidden
  // until it has been measured, and nothing hidden can take focus.
  useEffect(() => {
    if (!open || !place) return;
    panel.current
      ?.querySelector<HTMLElement>(focusable)
      ?.focus({ preventScroll: true });
    // Only when it opens, not on every reposition.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, place !== null]);

  useEffect(() => {
    if (!open) return;
    const reposition = () => position();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
        trigger.current?.focus();
      }
    };
    window.addEventListener("resize", reposition);
    window.addEventListener("scroll", reposition, true);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("resize", reposition);
      window.removeEventListener("scroll", reposition, true);
      window.removeEventListener("keydown", onKey);
    };
  }, [open, position]);

  return { open, setOpen, place, trigger, panel };
}
