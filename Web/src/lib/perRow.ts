// Things worked out from one row, kept for as long as the row is the same.
//
// A row is never changed in place: an edit puts a new object where the old one
// was, and leaves the others as they are. So what is worked out from a row can
// be kept under the row itself, and a keystroke in a table of thousands works
// out one row again rather than all of them.

import type { Derived, Row } from "./schema";

/** `compute`, called once for each row and derivation it is given, however
 *  often it is asked about them. A `compute` that reads only the row is given
 *  the same derivation every time, such as null, so that it is not called again
 *  whenever the server derives. */
export function perRow<T>(
  compute: (row: Row, derived: Derived) => T,
): (row: Row, derived: Derived) => T {
  const kept = new WeakMap<Row, { derived: Derived; value: T }>();
  return (row, derived) => {
    const last = kept.get(row);
    if (last && last.derived === derived) return last.value;
    const value = compute(row, derived);
    kept.set(row, { derived, value });
    return value;
  };
}

/** `make`, called once for each key, such as a column, and kept with it. */
export function perKey<K extends object, T>(make: (key: K) => T): (key: K) => T {
  const kept = new WeakMap<K, T>();
  return (key) => {
    let value = kept.get(key);
    if (value === undefined) {
      value = make(key);
      kept.set(key, value);
    }
    return value;
  };
}

const rowText = perRow((row) => JSON.stringify(row));

/** The rows as JSON, exactly as `JSON.stringify` writes them, which is what
 *  says whether the rows on screen are the ones last written. */
export function rowsText(rows: readonly Row[]): string {
  return `[${rows.map((row) => rowText(row, null)).join(",")}]`;
}
