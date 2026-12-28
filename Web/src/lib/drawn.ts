// Which of a table's rows are drawn.
//
// A short table is drawn whole. A longer one is drawn only where it can be
// seen: the lines in view, a margin above and below them, and a few others that
// have to be on the page wherever it is scrolled to. What is not drawn is a gap
// as tall as the lines missing from it, so the scrollbar and the place of each
// line are what they would be with every line drawn.
//
// How many lines are drawn therefore depends on how tall the view is, and not
// on how many rows the table has.

import type { RowEntry } from "./entries";
import type { DrawnGroup } from "./groups";
import {
  cellText,
  chipsFor,
  controlWidth,
  firstLine,
  hasLineBreak,
  isTextColumn,
  listItems,
  mapEntries,
  selectOptions,
} from "./rows";
import { type Column, type Derived, type Row, optionLabel } from "./schema";

/** The most lines a table has and is still drawn whole. */
export const DRAWN_WHOLE = 200;

/** How many lines are drawn beyond each edge of the view when the lines drawn
 *  change. They change again once fewer than half as many are left, so a slow
 *  scroll draws several lines now and then rather than one at every step. */
export const MARGIN = 12;

/** The lines drawn before the view has been measured. */
export const FIRST_RANGE: Range = { from: 0, to: 32 };

/** The least height a line is taken to have, in pixels, whatever it measures,
 *  which is what bounds how many can be in view. */
export const LEAST_HEIGHT = 16;

// ── Lines ───────────────────────────────────────────────────────────────────

/** A line of a table's body: a row, or in a grouped table a group's heading or
 *  its control for adding a row. `key` is the same for as long as the line is
 *  in the table: a row's is its entry's id. */
export type Line =
  | { kind: "row"; key: number; index: number; group: number }
  | { kind: "head"; key: string; group: number }
  | { kind: "add"; key: string; group: number };

/** A table's lines from top to bottom, and which of them is the heading of
 *  each group. A table that is not grouped has no headings, and its rows are
 *  all of group 0. */
export interface Lines {
  lines: Line[];
  heads: number[];
}

/** The lines of a table showing the rows `visible`, or of a grouped one showing
 *  `groups`, each with a control for adding a row where `addable` says so. */
export function tableLines(
  entries: readonly RowEntry[],
  visible: readonly number[],
  groups: readonly DrawnGroup[] | null,
  addable: boolean,
): Lines {
  const rowOf = (index: number, group: number): Line => ({
    kind: "row",
    key: entries[index].id,
    index,
    group,
  });
  if (groups === null) return { lines: visible.map((index) => rowOf(index, 0)), heads: [] };
  const lines: Line[] = [];
  const heads: number[] = [];
  groups.forEach((group, g) => {
    heads.push(lines.length);
    lines.push({ kind: "head", key: `head:${group.key}`, group: g });
    for (const index of group.indices) lines.push(rowOf(index, g));
    if (addable) lines.push({ kind: "add", key: `add:${group.key}`, group: g });
  });
  return { lines, heads };
}

// ── The lines in view ───────────────────────────────────────────────────────

/** The lines from `from` up to but not including `to`. */
export interface Range {
  from: number;
  to: number;
}

/** Where each line starts, in pixels below the first, and after them where the
 *  last one ends. */
export function lineTops(
  lines: readonly Line[],
  heightOf: (line: Line) => number,
): Float64Array {
  const tops = new Float64Array(lines.length + 1);
  for (let i = 0; i < lines.length; i++) {
    tops[i + 1] = tops[i] + Math.max(LEAST_HEIGHT, heightOf(lines[i]));
  }
  return tops;
}

/** The line at `y`, or the nearest where `y` is above the first or below the
 *  last. */
function lineAt(tops: Float64Array, y: number): number {
  let low = 0;
  let high = tops.length - 2;
  while (low < high) {
    const middle = (low + high + 1) >> 1;
    if (tops[middle] <= y) low = middle;
    else high = middle - 1;
  }
  return low;
}

/** The lines to draw for a view from `top` to `bottom`, in pixels below the
 *  first line: those in view with a margin around them, or `now` where that
 *  still leaves half the margin. */
export function rangeInView(
  tops: Float64Array,
  top: number,
  bottom: number,
  now: Range,
): Range {
  const count = tops.length - 1;
  if (count === 0) return { from: 0, to: 0 };
  const first = lineAt(tops, top);
  const last = lineAt(tops, Math.max(top, bottom));
  const around = (margin: number): Range => ({
    from: Math.max(0, first - margin),
    to: Math.min(count, last + 1 + margin),
  });
  const wanted = around(MARGIN);
  const least = around(MARGIN / 2);
  const covers = now.from <= least.from && now.to >= least.to && now.to <= count;
  // A range left over from a taller view is brought back to size.
  const small = now.to - now.from <= last + 1 - first + 2 * MARGIN;
  return covers && small ? now : wanted;
}

// ── What is drawn ───────────────────────────────────────────────────────────

/** A line that is drawn, or a gap where the lines from `from` up to `to` are
 *  not. */
export type Part = { line: number } | { gap: Range };

/** The table's lines with gaps in place of those that are not drawn. The lines
 *  in `range` and in `also` are drawn, and so are:
 *
 *  - the first and the last, so that Tab into the table from what is above or
 *    below it lands on its first or last row;
 *  - the heading of every group that has a line drawn, since a screen reader
 *    names a row's group by it. */
export function drawnParts(table: Lines, range: Range, also: readonly number[]): Part[] {
  const count = table.lines.length;
  if (count === 0) return [];
  const drawn = new Set<number>();
  const draw = (line: number) => {
    if (line < 0 || line >= count) return;
    drawn.add(line);
    if (table.heads.length > 0) drawn.add(table.heads[table.lines[line].group]);
  };
  draw(0);
  draw(count - 1);
  for (let line = range.from; line < Math.min(range.to, count); line++) draw(line);
  also.forEach(draw);

  const parts: Part[] = [];
  let next = 0;
  for (const line of [...drawn].sort((a, b) => a - b)) {
    if (line > next) parts.push({ gap: { from: next, to: line } });
    parts.push({ line });
    next = line + 1;
  }
  return parts;
}

// ── Widths ──────────────────────────────────────────────────────────────────

/** Roughly how wide a cell's content is, in characters, where its column does
 *  not settle that: chips, the count of a cell's further lines, and whatever
 *  a column that names no width holds. Every other cell is 0. */
function looseWidth(column: Column, row: Row, derived: Derived): number {
  const chips = (texts: readonly string[]) => {
    const { shown, more } = chipsFor(texts);
    return shown.reduce((sum, text) => sum + text.length + 3, more > 0 ? 4 : 0);
  };
  const value = row[column.field];
  if (!column.read_only) {
    switch (column.type) {
      case "list":
        return chips(listItems(value).map((item) => optionLabel(column.options, item)));
      case "map":
        return chips(
          mapEntries(value).map(({ key, text }) => {
            const name = column.chip === "key" ? key : optionLabel(column.key_options, key);
            return `${name} ${optionLabel(column.value_options, text)}`;
          }),
        );
      case "select":
        if (controlWidth(column) !== undefined) return 0;
        return Math.max(
          0,
          ...selectOptions(column, row).map(({ value, label }) => (label ?? value).length),
        );
      case "computed":
        break;
      default:
        return isTextColumn(column) && hasLineBreak(value)
          ? String(firstLine(String(value)).more).length
          : 0;
    }
  }
  return controlWidth(column) === undefined ? cellText(column, row, derived).length : 0;
}

/** The lines holding the widest cell of each column whose cells differ in
 *  width. Drawn once and measured, they settle how wide the columns are before
 *  the rows holding those cells are scrolled to. */
export function widestLines(
  lines: readonly Line[],
  columns: readonly Column[],
  entries: readonly RowEntry[],
  derived: readonly unknown[],
): number[] {
  const widest = columns.map(() => ({ line: -1, width: 0 }));
  lines.forEach((line, i) => {
    if (line.kind !== "row") return;
    columns.forEach((column, c) => {
      const width = looseWidth(column, entries[line.index].row, derived[line.index] as Derived);
      if (width > widest[c].width) widest[c] = { line: i, width };
    });
  });
  return [...new Set(widest.map((w) => w.line))].filter((line) => line >= 0);
}
