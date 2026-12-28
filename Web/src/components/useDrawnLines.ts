import {
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { flushSync } from "react-dom";
import {
  DRAWN_WHOLE,
  FIRST_RANGE,
  type Line,
  type Lines,
  type Part,
  type Range,
  drawnParts,
  lineTops,
  rangeInView,
  widestLines,
} from "../lib/drawn";
import type { RowEntry } from "../lib/entries";
import type { Column } from "../lib/schema";

/** How tall a line is taken to be before any has been measured: a box of 2rem
 *  with the cell's padding and border. */
const ROW_HEIGHT = 41;

/** A row on screen, and how far down what it scrolls in it was: see
 *  `keepPlace`. */
interface Place {
  id: number;
  scroller: HTMLElement;
  at: number;
  order: unknown;
}

/** Draws only the lines of a long table that can be seen, as lib/drawn.ts says
 *  which those are. A short table's lines are all drawn, and nothing else here
 *  does anything.
 *
 *  The browser is asked for four things, all after a draw and before the page is
 *  painted, so that nothing is seen to move:
 *
 *  - Where the table is in what it scrolls in, from which the lines in view are
 *    worked out, again at each scroll.
 *  - How tall the rows drawn are. A row that has not been drawn yet is taken to
 *    be as tall as the first ones were on average.
 *  - How far the first row in view has moved, where drawing the rows above it
 *    showed that they were taller or shorter than that. The page is scrolled by
 *    as much.
 *  - How wide the columns are. A column is held to the greatest width it has
 *    had, so that it does not narrow as its widest cell is scrolled away, and
 *    the first draw includes each column's widest cell. */
export function useDrawnLines({
  table,
  columns,
  entries,
  derived,
  fills,
  order,
  paneRef,
  tableRef,
  within,
}: {
  table: Lines;
  columns: readonly Column[];
  entries: readonly RowEntry[];
  derived: readonly unknown[];
  /** The fields of the columns that take what width is left over, which are
   *  not held to a width. */
  fills: ReadonlySet<string>;
  /** Another object whenever the sort or the filter has changed, after which
   *  the rows in view are not kept where they were. */
  order: unknown;
  /** The box the table is drawn in. */
  paneRef: RefObject<HTMLElement | null>;
  tableRef: RefObject<HTMLTableElement | null>;
  /** Another value whenever the box is another element. */
  within: unknown;
}) {
  const { lines } = table;
  const windowed = lines.length > DRAWN_WHOLE;

  const heights = useRef(new Map<number, number>());
  const usual = useRef<Partial<Record<Line["kind"], number>>>({});
  // Counts the times a height was found to differ from what was taken for it.
  const [measured, setMeasured] = useState(0);
  const heightOf = useCallback(
    (line: Line) =>
      (line.kind === "row" ? heights.current.get(line.key) : undefined) ??
      usual.current[line.kind] ??
      ROW_HEIGHT,
    [],
  );
  const tops = useMemo(
    () => (windowed ? lineTops(lines, heightOf) : null),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [lines, windowed, heightOf, measured],
  );

  const [range, setRange] = useState(FIRST_RANGE);
  // The row the focus or the pointer last went into. It stays drawn wherever
  // the table is scrolled to, since it may hold the focus, a value half typed,
  // an open panel or note, or be on its way to another place in the table. So
  // do the rows beside it, which Tab goes to.
  const [active, setActive] = useState<number | null>(null);
  const [held, setHeld] = useState<{
    columns: readonly Column[];
    widths: number[];
  } | null>(null);
  const widths = windowed && held?.columns === columns ? held.widths : null;

  const widest = useMemo(
    () =>
      windowed && widths === null ? widestLines(lines, columns, entries, derived) : [],
    [windowed, widths, lines, columns, entries, derived],
  );
  const parts = useMemo((): Part[] => {
    if (!windowed) return lines.map((_, line) => ({ line }));
    const at = active === null ? -1 : lines.findIndex((line) => line.key === active);
    const beside = at < 0 ? [] : [at - 1, at, at + 1];
    return drawnParts(table, range, [...beside, ...widest]);
  }, [windowed, table, lines, range, active, widest]);

  const place = useRef<Place | null>(null);
  const latest = useRef({ tops, range, order, active });
  latest.current = { tops, range, order, active };

  /** Remember where the first row in view is. The active row is passed over
   *  where there is another, since an edit in a sorted table can move it. */
  const notePlace = useCallback(() => {
    const pane = paneRef.current;
    const grid = tableRef.current;
    place.current = null;
    if (!pane || !grid) return;
    const { top, bottom } = clipOf(pane);
    const scroller = scrollerOf(pane);
    const { order, active } = latest.current;
    for (const row of grid.querySelectorAll<HTMLElement>("tr[data-entry]")) {
      const id = Number(row.dataset.entry);
      const box = row.getBoundingClientRect();
      if (box.bottom <= top) continue;
      if (box.top >= bottom) return;
      place.current = { id, scroller, at: topWithin(row, scroller), order };
      if (id !== active) return;
    }
  }, [paneRef, tableRef]);

  /** Scroll by as much as the row last noted has moved, unless it was moved by
   *  sorting or filtering, or the page is at its top and stays there. */
  const keepPlace = useCallback(() => {
    const was = place.current;
    if (!was || was.order !== latest.current.order || was.scroller.scrollTop <= 0) return;
    const row = tableRef.current?.querySelector<HTMLElement>(`tr[data-entry="${was.id}"]`);
    if (!row || !was.scroller.contains(row)) return;
    const moved = topWithin(row, was.scroller) - was.at;
    if (Math.abs(moved) >= 0.5) was.scroller.scrollTop += moved;
  }, [tableRef]);

  /** Draw other lines where those drawn no longer cover the view. */
  const look = useCallback(() => {
    const pane = paneRef.current;
    const first = tableRef.current?.tBodies[0];
    const { tops, range } = latest.current;
    if (!pane || !first || !tops) return;
    const { top, bottom } = clipOf(pane);
    // Scrolled out of sight, as one of several tables on a page can be, it
    // stays as it is until it is back.
    if (bottom <= top) return;
    const from = first.getBoundingClientRect().top;
    setRange(rangeInView(tops, top - from, bottom - from, range));
  }, [paneRef, tableRef]);

  useLayoutEffect(() => {
    const grid = tableRef.current;
    if (!windowed || !grid) {
      place.current = null;
      return;
    }
    keepPlace();

    let differs = false;
    const rows = [...grid.querySelectorAll<HTMLElement>("tr[data-entry]")];
    const tall = rows.map((row) => row.getBoundingClientRect().height);
    if (usual.current.row === undefined && rows.length > 0) {
      usual.current.row = tall.reduce((sum, height) => sum + height, 0) / rows.length;
      differs = true;
    }
    rows.forEach((row, i) => {
      const id = Number(row.dataset.entry);
      const taken = heights.current.get(id) ?? usual.current.row ?? ROW_HEIGHT;
      if (Math.abs(taken - tall[i]) > 0.5) differs = true;
      heights.current.set(id, tall[i]);
    });
    for (const kind of ["head", "add"] as const) {
      const line = grid.querySelector(`tr.group-${kind}`);
      if (usual.current[kind] !== undefined || !line) continue;
      usual.current[kind] = line.getBoundingClientRect().height;
      differs = true;
    }
    if (differs) setMeasured((n) => n + 1);

    const cells = grid.tHead?.rows[0]?.cells;
    if (cells) {
      const now = columns.map((column, i) =>
        fills.has(column.field) ? 0 : cells[i + 1].getBoundingClientRect().width,
      );
      if (widths === null || now.some((width, i) => width > widths[i] + 0.5)) {
        setHeld({ columns, widths: now.map((width, i) => Math.max(width, widths?.[i] ?? 0)) });
      }
    }

    look();
    notePlace();
  });

  useEffect(() => {
    const pane = paneRef.current;
    if (!windowed || !pane) return;
    // Drawn at once rather than when React would get to it, so that the lines
    // are there in the frame that shows the scroll.
    const moved = () => {
      notePlace();
      flushSync(look);
    };
    const body = bodyOf(pane);
    const scrolled = [pane, ...(body ? [body] : [])];
    for (const el of scrolled) el.addEventListener("scroll", moved, { passive: true });
    // What is above the table can change height too, and moves it unscrolled.
    const observer = new ResizeObserver(moved);
    for (const el of [...scrolled, body?.firstElementChild]) if (el) observer.observe(el);
    // At another width the columns are, and the chips in the rows wrap, anew.
    let across = window.innerWidth;
    const resized = () => {
      if (window.innerWidth === across) return;
      across = window.innerWidth;
      heights.current.clear();
      usual.current = {};
      flushSync(() => {
        setHeld(null);
        setMeasured((n) => n + 1);
      });
    };
    window.addEventListener("resize", resized);
    return () => {
      for (const el of scrolled) el.removeEventListener("scroll", moved);
      observer.disconnect();
      window.removeEventListener("resize", resized);
    };
  }, [windowed, within, paneRef, look, notePlace]);

  return {
    windowed,
    parts,
    /** How tall a gap is, in pixels. */
    gapHeight: (gap: Range) => (tops ? tops[gap.to] - tops[gap.from] : 0),
    /** The width each column is held to, or null where none is. A column that
     *  is not held has 0. */
    widths,
    setActive,
    /** Let the rows in view move at the next draw, as when one is dropped among
     *  them. */
    forgetPlace: useCallback(() => {
      place.current = null;
    }, []),
  };
}

/** The body a table scrolls in with a summary or with other tables, or null. */
function bodyOf(pane: HTMLElement): HTMLElement | null {
  return pane.closest<HTMLElement>(".summary-body");
}

/** What a table's rows scroll in: the box it is drawn in, where that is shorter
 *  than its rows, or else the body around it. */
function scrollerOf(pane: HTMLElement): HTMLElement {
  return pane.scrollHeight > pane.clientHeight + 1 ? pane : (bodyOf(pane) ?? pane);
}

/** The part of the window that a table's rows can be seen in. */
function clipOf(pane: HTMLElement): { top: number; bottom: number } {
  let top = 0;
  let bottom = window.innerHeight;
  for (const el of [pane, bodyOf(pane)]) {
    if (!el) continue;
    const box = el.getBoundingClientRect();
    top = Math.max(top, box.top);
    bottom = Math.min(bottom, box.bottom);
  }
  return { top, bottom };
}

/** How far down what it scrolls in a row is, wherever that is scrolled to. */
function topWithin(row: HTMLElement, scroller: HTMLElement): number {
  return (
    row.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop
  );
}
