import { describe, expect, test } from "bun:test";
import { perKey, perRow, rowsText } from "../src/lib/perRow";
import type { Row } from "../src/lib/schema";

describe("what is worked out from a row", () => {
  test("is worked out once for as long as the row and its derivation are the same", () => {
    let calls = 0;
    const nameOf = perRow((row) => {
      calls += 1;
      return String(row.name);
    });
    const row: Row = { name: "fern" };
    const derived = { total: 1 };
    expect(nameOf(row, derived)).toBe("fern");
    expect(nameOf(row, derived)).toBe("fern");
    expect(calls).toBe(1);
    nameOf(row, { total: 1 });
    expect(calls).toBe(2);
    expect(nameOf({ ...row, name: "moss" }, derived)).toBe("moss");
    expect(calls).toBe(3);
  });

  test("is worked out once where it is nothing", () => {
    let calls = 0;
    const none = perRow(() => {
      calls += 1;
      return undefined;
    });
    const row: Row = {};
    none(row, null);
    none(row, null);
    expect(calls).toBe(1);
  });

  test("is kept apart for each key", () => {
    const made = perKey((key: { field: string }) => ({ field: key.field }));
    const a = { field: "a" };
    expect(made(a)).toBe(made(a));
    expect(made({ field: "a" })).not.toBe(made(a));
  });
});

test("rows as JSON are what JSON.stringify writes", () => {
  const rows: Row[] = [
    { name: 'a "quoted" fern\n', cost: 1.5, sites: ["bog"], none: null },
    {},
    { counts: { bog: 2 }, pressed: false },
  ];
  expect(rowsText(rows)).toBe(JSON.stringify(rows));
  expect(rowsText([])).toBe("[]");
  const edited = [rows[0], { name: "moss" }, rows[2]];
  expect(rowsText(edited)).toBe(JSON.stringify(edited));
});
