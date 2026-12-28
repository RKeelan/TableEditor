import { describe, expect, test } from "bun:test";
import {
  DRAWN_WHOLE,
  LEAST_HEIGHT,
  type Lines,
  MARGIN,
  type Part,
  type Range,
  drawnParts,
  lineTops,
  rangeInView,
  tableLines,
  widestLines,
} from "../src/lib/drawn";
import { toEntries } from "../src/lib/entries";
import { groupRows } from "../src/lib/groups";
import type { Column, Row, Schema } from "../src/lib/schema";

const name: Column = { field: "name", label: "Name", type: "string", width_ch: 12 };
const sites: Column = { field: "sites", label: "Sites", type: "list" };
const label: Column = { field: "label", label: "Label", type: "multiline", width_ch: 12 };
const schema: Schema = {
  table: "plants",
  title: "Plants",
  group_by: "group",
  columns: [name],
  new_row: { defaults: {}, carry_forward: [] },
  datalists: {},
};

const flat = (count: number): Lines =>
  tableLines(
    toEntries(Array.from({ length: count }, (_, i) => ({ name: `Plant ${i}` }))),
    Array.from({ length: count }, (_, i) => i),
    null,
    true,
  );

/** Three rows under each heading, and a control for adding a row. */
function grouped(groups: number): Lines {
  const rows: Row[] = Array.from({ length: groups * 3 }, (_, i) => ({
    name: `Plant ${i}`,
    group: `G${Math.floor(i / 3)}`,
  }));
  const entries = toEntries(rows);
  const visible = rows.map((_, i) => i);
  return tableLines(entries, visible, groupRows(entries, visible, schema, null, false), true);
}

const linesOf = (parts: readonly Part[]) =>
  parts.flatMap((part) => ("line" in part ? [part.line] : []));
const gapsOf = (parts: readonly Part[]) =>
  parts.flatMap((part) => ("gap" in part ? [part.gap] : []));
const NONE: Range = { from: 0, to: 0 };

describe("the lines of a table", () => {
  test("a flat table's are its visible rows, in the order they are shown", () => {
    const entries = toEntries([{ name: "a" }, { name: "b" }, { name: "c" }]);
    const { lines, heads } = tableLines(entries, [2, 0], null, true);
    expect(lines).toEqual([
      { kind: "row", key: 3, index: 2, group: 0 },
      { kind: "row", key: 1, index: 0, group: 0 },
    ]);
    expect(heads).toEqual([]);
  });

  test("a grouped table's take in each heading and each control for adding a row", () => {
    const { lines, heads } = grouped(2);
    expect(lines.map((line) => line.kind)).toEqual([
      "head",
      "row",
      "row",
      "row",
      "add",
      "head",
      "row",
      "row",
      "row",
      "add",
    ]);
    expect(heads).toEqual([0, 5]);
    expect(new Set(lines.map((line) => line.key)).size).toBe(lines.length);
  });

  test("a table whose rows are fixed has no control for adding one", () => {
    const entries = toEntries([{ name: "a", group: "G" }]);
    const groups = groupRows(entries, [0], schema, null, false);
    expect(tableLines(entries, [0], groups, false).lines.map((line) => line.kind)).toEqual([
      "head",
      "row",
    ]);
  });
});

describe("the lines in view", () => {
  const tops = lineTops(flat(1000).lines, () => 40);

  test("are drawn with a margin above and below", () => {
    // Lines 100 to 109 are in view.
    expect(rangeInView(tops, 4000, 4399, NONE)).toEqual({
      from: 100 - MARGIN,
      to: 110 + MARGIN,
    });
  });

  test("have no margin beyond either end of the table", () => {
    expect(rangeInView(tops, -500, 399, NONE)).toEqual({ from: 0, to: 10 + MARGIN });
    expect(rangeInView(tops, 39_600, 50_000, NONE)).toEqual({ from: 990 - MARGIN, to: 1000 });
  });

  test("stay as they are while half the margin is left", () => {
    const now = rangeInView(tops, 4000, 4399, NONE);
    const near = (MARGIN / 2) * 40;
    expect(rangeInView(tops, 4000 + near, 4399 + near, now)).toBe(now);
    expect(rangeInView(tops, 4000 - near, 4399 - near, now)).toBe(now);
    expect(rangeInView(tops, 4040 + near, 4439 + near, now)).not.toEqual(now);
    expect(rangeInView(tops, 3960 - near, 4359 - near, now)).not.toEqual(now);
  });

  test("are fewer once the view is shorter, or the table is", () => {
    const now = rangeInView(tops, 4000, 7999, NONE);
    expect(rangeInView(tops, 5000, 5399, now)).toEqual({ from: 125 - MARGIN, to: 135 + MARGIN });
    const short = lineTops(flat(3).lines, () => 40);
    expect(rangeInView(short, 4000, 4399, now)).toEqual({ from: 0, to: 3 });
    expect(rangeInView(lineTops([], () => 40), 0, 400, now)).toEqual(NONE);
  });

  test("are found by the height of each line", () => {
    const { lines } = flat(1000);
    const uneven = lineTops(lines, (line) => (line.key === 1 ? 4000 : 40));
    expect(uneven[1]).toBe(4000);
    expect(rangeInView(uneven, 0, 3999, NONE)).toEqual({ from: 0, to: 1 + MARGIN });
  });
});

describe("what is drawn", () => {
  test("has a fixed bound at any table size", () => {
    const view = 900;
    const most = view / LEAST_HEIGHT + 2 + 2 * MARGIN;
    // The first and last lines, and one row and those beside it that hold the
    // focus. Each can bring a heading in a grouped table, as each group in view
    // brings one that is already in view.
    const pinned = 5;
    const counts = [DRAWN_WHOLE + 1, 1000, 10_000, 1_000_000].map((count) => {
      const table = flat(count);
      // The least height a line can have, so that the most are in view.
      const tops = lineTops(table.lines, () => 0);
      const height = tops[count];
      let drawn = 0;
      let range = NONE;
      for (let step = 0; step <= 20; step++) {
        const top = ((height - view) * step) / 20;
        range = rangeInView(tops, top, top + view, range);
        const middle = Math.floor(count / 2);
        const parts = drawnParts(table, range, [middle - 1, middle, middle + 1]);
        drawn = Math.max(drawn, linesOf(parts).length);
      }
      return drawn;
    });
    for (const count of counts) expect(count).toBeLessThanOrEqual(most + pinned);
    expect(counts[2]).toBe(counts[3]);
  });

  test("has a fixed bound in a grouped table too", () => {
    const counts = [100, 1000, 100_000].map((groups) => {
      const table = grouped(groups);
      const tops = lineTops(table.lines, () => 40);
      const top = tops[table.lines.length] / 2;
      const range = rangeInView(tops, top, top + 900, NONE);
      return linesOf(drawnParts(table, range, [])).length;
    });
    expect(Math.max(...counts)).toBeLessThanOrEqual(900 / 40 + 2 + 2 * MARGIN + 4);
  });

  test("is every line once, or in one gap", () => {
    const table = grouped(200);
    const parts = drawnParts(table, { from: 300, to: 340 }, [700]);
    let next = 0;
    for (const part of parts) {
      if ("line" in part) {
        expect(part.line).toBe(next);
        next += 1;
      } else {
        expect(part.gap.from).toBe(next);
        expect(part.gap.to).toBeGreaterThan(next);
        next = part.gap.to;
      }
    }
    expect(next).toBe(table.lines.length);
  });

  test("takes in the first and last lines, and the lines asked for", () => {
    const parts = drawnParts(flat(1000), { from: 100, to: 103 }, [499, 500, 501, -1, 1000]);
    expect(linesOf(parts)).toEqual([0, 100, 101, 102, 499, 500, 501, 999]);
    expect(gapsOf(parts)).toEqual([
      { from: 1, to: 100 },
      { from: 103, to: 499 },
      { from: 502, to: 999 },
    ]);
  });

  test("takes in the heading of each group that has a line drawn", () => {
    const table = grouped(100);
    // Lines 252 and 253 are rows of the group whose heading is line 250.
    expect(linesOf(drawnParts(table, { from: 252, to: 254 }, []))).toEqual([
      0, 250, 252, 253, 495, 499,
    ]);
  });

  test("is nothing in a table with no lines", () => {
    expect(drawnParts(flat(0), { from: 0, to: 32 }, [])).toEqual([]);
  });

  test("leaves out the lines a range has beyond the end", () => {
    expect(linesOf(drawnParts(flat(3), { from: 0, to: 32 }, []))).toEqual([0, 1, 2]);
  });
});

describe("the lines with the widest cells", () => {
  const widest = (columns: Column[], rows: Row[]) => {
    const entries = toEntries(rows);
    const visible = rows.map((_, i) => i);
    const { lines } = tableLines(entries, visible, null, true);
    return widestLines(lines, columns, entries, rows.map(() => null));
  };

  test("are found for a column whose chips set its width", () => {
    const rows = [{ sites: ["bog"] }, { sites: ["meadow", "marsh"] }, { sites: ["dune"] }, {}];
    expect(widest([sites], rows)).toEqual([1]);
  });

  test("are found for a count of further lines, which is drawn beside its box", () => {
    const rows = [{ label: "a\nb" }, { label: "a" }, { label: `a${"\nb".repeat(12)}` }];
    expect(widest([label], rows)).toEqual([2]);
  });

  test("are none for a column whose width its schema gives", () => {
    expect(widest([name], [{ name: "a" }, { name: "a much longer name" }])).toEqual([]);
  });

  test("are each given once", () => {
    const other: Column = { ...sites, field: "other" };
    const rows = [{}, { sites: ["bog"], other: ["bog"] }];
    expect(widest([sites, other], rows)).toEqual([1]);
  });
});
