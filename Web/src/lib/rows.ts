// The rules the editor applies to rows, kept apart from the components that
// render them: what a new row starts as, what an edited cell writes, what a
// cell reads as text, how a column sorts, and how the filter matches.

import type { CSSProperties } from "react";
import { amountEdit, amountValue } from "./amount";
import { dateText, isStoredDate } from "./dates";
import { formattedText } from "./format";
import { perKey, perRow } from "./perRow";
import {
  type Column,
  type Datalist,
  type Derived,
  type NumberFormat,
  type Row,
  type Schema,
  type SelectOption,
  type Speak,
  isFixedDatalist,
  optionLabel,
  optionsForRow,
} from "./schema";

// ── Writing ─────────────────────────────────────────────────────────────────

/** Whether a cleared cell keeps the field as an empty string.
 *
 *  A cleared cell is written as an absent field, so the stored JSONL carries no
 *  empty strings the table did not already have. The exception is a field the
 *  schema's `new_row.defaults` gives an empty string: that is the server saying
 *  a row of this table always carries the field, and a row type with a plain
 *  string there cannot read an absent one back. A default of any other kind —
 *  a number, a boolean — says nothing about the empty case, so clearing such a
 *  field removes it. */
export function clearsToEmptyString(schema: Schema, field: string): boolean {
  return schema.new_row.defaults[field] === "";
}

/** Clear one field of a row in place, by the rule above. */
function clearField(row: Row, schema: Schema, field: string): void {
  if (clearsToEmptyString(schema, field)) {
    row[field] = "";
  } else {
    delete row[field];
  }
}

/** The row that results from typing `raw` into `column`.
 *
 *  Every other field of the row is carried through untouched, including fields
 *  no column names, so a table whose rows hold more than the editor shows round
 *  trips unchanged. */
export function writeCell(
  row: Row,
  column: Column,
  raw: string,
  schema: Schema,
): Row {
  const next: Row = { ...row };
  if (isTextColumn(column)) raw = withLineBreaksOf(raw, row[column.field]);

  switch (column.type) {
    case "number": {
      const trimmed = raw.trim();
      if (trimmed === "") {
        clearField(next, schema, column.field);
      } else {
        const n = Number(trimmed);
        if (Number.isFinite(n)) {
          next[column.field] = column.int_only ? Math.round(n) : n;
        }
      }
      break;
    }
    case "amount": {
      // A plain number is stored as one and a sum as its text; anything else
      // is a sum half typed, which writes nothing.
      const edit = amountEdit(raw);
      if (edit.kind === "clear") clearField(next, schema, column.field);
      else if (edit.kind === "number") next[column.field] = edit.value;
      else if (edit.kind === "sum") next[column.field] = edit.text;
      break;
    }
    case "boolean": {
      if (raw === "") {
        // Unset is an absent field, not false: a row nobody has answered is
        // not a row answered no.
        delete next[column.field];
      } else {
        next[column.field] = raw === "true";
      }
      break;
    }
    case "select": {
      if (raw === "") {
        clearField(next, schema, column.field);
      } else if (column.numeric_value) {
        const n = Number(raw.trim());
        if (Number.isFinite(n)) next[column.field] = Math.round(n);
      } else {
        next[column.field] = raw;
      }
      break;
    }
    case "spaced-string":
    case "multiline": {
      // Spacing is the point of these types, so only an empty value clears it
      // and what is typed is stored verbatim.
      if (raw === "") {
        clearField(next, schema, column.field);
      } else {
        next[column.field] = raw;
      }
      break;
    }
    case "date": {
      // A date is stored as ISO text or not at all: anything else is a date
      // half typed, which writes nothing (see dateEdit).
      if (raw === "") {
        clearField(next, schema, column.field);
      } else if (isStoredDate(raw, column.allow_month)) {
        next[column.field] = raw;
      }
      break;
    }
    default: {
      if (raw.trim() === "") {
        clearField(next, schema, column.field);
      } else {
        next[column.field] = raw;
      }
      break;
    }
  }

  // A parent select's value is what its dependants' options were drawn from,
  // so changing it leaves them orphaned rather than merely stale.
  for (const dependant of column.cascades_to ?? []) {
    clearField(next, schema, dependant);
  }

  return next;
}

// ── Lines ───────────────────────────────────────────────────────────────────

/** Whether a column holds text a person types: the three single-line kinds and
 *  `multiline`. */
export function isTextColumn(column: Column): boolean {
  switch (column.type) {
    case "string":
    case "text":
    case "spaced-string":
    case "multiline":
      return true;
    default:
      return false;
  }
}

/** Whether a stored value holds a line break of any kind. */
export function hasLineBreak(value: unknown): boolean {
  return typeof value === "string" && /[\r\n]/.test(value);
}

/** Whether a cell edits as several lines: a `multiline` column always, and a
 *  single-line text column whose stored value holds a line break.
 *
 *  A one-line box strips line breaks from whatever it is given, so the first
 *  keystroke in such a cell would write the value back without them. Editing
 *  it as several lines keeps them, and lets the breaks be taken out by hand
 *  where they were a mistake. */
export function editsAsLines(column: Column, value: unknown): boolean {
  if (column.type === "multiline") return true;
  return isTextColumn(column) && hasLineBreak(value);
}

/** A stored value as a box of several lines shows it.
 *
 *  A browser's text area hands back every line break as `\n` whatever it was
 *  given, so the value it is given is put that way first: a box whose value
 *  differed from what it hands back would be written to on every render, and
 *  the caret would jump to the end with each keystroke. */
export function linesText(value: unknown): string {
  if (value == null) return "";
  return String(value).replace(/\r\n?/g, "\n");
}

/** Typed text with the line breaks the stored value used.
 *
 *  A value whose every line break is `\r\n` keeps that convention when it is
 *  edited, so one keystroke does not rewrite every line ending in it. The cell
 *  passes the value as it was when it was focused, so the convention holds for
 *  the whole edit, even one that passes through a moment with no line breaks;
 *  a write of a row passes the value it is replacing. Anything
 *  else—no line breaks, `\n` alone, a lone `\r`, or a mixture—has no single
 *  convention to keep, and what is typed is stored with `\n`. */
export function withLineBreaksOf(typed: string, stored: unknown): string {
  if (typeof stored !== "string" || !stored.includes("\r\n")) return typed;
  if (/[\r\n]/.test(stored.replaceAll("\r\n", ""))) return typed;
  return typed.replace(/\r\n?/g, "\n").replaceAll("\n", "\r\n");
}

/** The first line of a cell's text and how many lines follow it, which is
 *  what a cell of several lines shows until it is edited. */
export function firstLine(text: string): { line: string; more: number } {
  const lines = text.split(/\r\n?|\n/);
  return { line: lines[0], more: lines.length - 1 };
}

/** A row to add at the end: the schema's defaults, then each `carry_forward`
 *  field taken from the last row that has a value for it.
 *
 *  The defaults are copied deeply, so a default that is an object or an array
 *  is not shared between every row that starts from it. */
export function newRow(schema: Schema, rows: readonly Row[]): Row {
  const row: Row = structuredClone(schema.new_row.defaults);
  for (const field of schema.new_row.carry_forward ?? []) {
    for (let i = rows.length - 1; i >= 0; i--) {
      const value = rows[i][field];
      if (value !== undefined && value !== null && value !== "") {
        row[field] = structuredClone(value);
        break;
      }
    }
  }
  return row;
}

// ── Map cells ───────────────────────────────────────────────────────────────

export interface MapEntry {
  key: string;
  /** What the row stores, untouched: a string, a number, whatever it was. */
  value: unknown;
  /** The same thing as text, for showing and for editing. */
  text: string;
}

/** What a stored value reads as. */
function asText(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "object") return JSON.stringify(value);
  return String(value);
}

/** A map cell's entries in the order the row carries them.
 *
 *  That order is the object's own, which JavaScript keeps as it was received
 *  except for keys that look like array indices: those come first, in numeric
 *  order, whatever the file said. A table that needs its own order must not
 *  use integer-like keys. */
export function mapEntries(value: unknown): MapEntry[] {
  if (value == null || typeof value !== "object" || Array.isArray(value)) {
    return [];
  }
  return Object.entries(value as Record<string, unknown>).map(([key, v]) => ({
    key,
    value: v,
    text: asText(v),
  }));
}

/** What to store for an edited map value.
 *
 *  Text is what the control hands back, but a map whose values are numbers
 *  should stay a map of numbers. The entry's own previous value decides;
 *  failing that, the values of its siblings do, so an entry added to a numeric
 *  map is numeric too. */
function coerceMapValue(
  text: string,
  previous: unknown,
  siblings: readonly unknown[],
): unknown {
  const numeric =
    typeof previous === "number" ||
    (previous === undefined &&
      siblings.length > 0 &&
      siblings.every((v) => typeof v === "number"));
  if (!numeric) return text;
  const n = Number(text);
  return text.trim() !== "" && Number.isFinite(n) ? n : text;
}

/** The row that results from setting one entry of a map cell.
 *
 *  Entries the edit did not touch are written back exactly as they were read,
 *  so a value the editor cannot show as anything but text is not turned into
 *  text. An entry whose value is cleared is removed, and a map that empties is
 *  written as an absent field, so the stored JSONL keeps the shape it had. */
export function writeMapEntry(
  row: Row,
  column: Column,
  key: string,
  value: string,
  schema: Schema,
): Row {
  const entries = mapEntries(row[column.field]);
  const previous = entries.find((entry) => entry.key === key)?.value;
  const siblings = entries
    .filter((entry) => entry.key !== key)
    .map((entry) => entry.value);

  const kept: { key: string; value: unknown }[] = [];
  let replaced = false;

  for (const entry of entries) {
    if (entry.key !== key) {
      kept.push({ key: entry.key, value: entry.value });
      continue;
    }
    replaced = true;
    if (value !== "") {
      kept.push({ key, value: coerceMapValue(value, previous, siblings) });
    }
  }
  if (!replaced && value !== "" && key !== "") {
    kept.push({ key, value: coerceMapValue(value, previous, siblings) });
  }

  const next: Row = { ...row };
  if (kept.length === 0) {
    delete next[column.field];
  } else {
    next[column.field] = Object.fromEntries(kept.map((e) => [e.key, e.value]));
  }
  for (const dependant of column.cascades_to ?? []) {
    clearField(next, schema, dependant);
  }
  return next;
}

/** A list cell's items in the order the row carries them. A value that is
 *  not a list of strings has none. */
export function listItems(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return value.filter((item): item is string => typeof item === "string");
}

/** The row that results from setting a list cell's items.
 *
 *  Items are trimmed, empty ones dropped, and a repeat of an item already
 *  there is dropped, so the list holds each item once in the order it was
 *  added. A list that empties is written as an absent field, unless the
 *  schema's `new_row.defaults` gives the field an empty list, which says a row
 *  of this table always carries it. */
export function writeListItems(
  row: Row,
  column: Column,
  items: readonly string[],
  schema: Schema,
): Row {
  const kept: string[] = [];
  for (const item of items) {
    const trimmed = item.trim();
    if (trimmed !== "" && !kept.includes(trimmed)) kept.push(trimmed);
  }
  const next: Row = { ...row };
  if (kept.length > 0) {
    next[column.field] = kept;
  } else if (Array.isArray(schema.new_row.defaults[column.field])) {
    next[column.field] = [];
  } else {
    delete next[column.field];
  }
  for (const dependant of column.cascades_to ?? []) {
    clearField(next, schema, dependant);
  }
  return next;
}

// ── Reading ─────────────────────────────────────────────────────────────────

/** What one row's derivation holds for a computed column. */
export function derivedValue(derived: unknown, from: string): unknown {
  if (derived == null || typeof derived !== "object") return undefined;
  return (derived as Record<string, unknown>)[from];
}

/** The value a cell shows: a computed column's derived value, and any other
 *  column's own field. */
export function cellValue(column: Column, row: Row, derived: Derived): unknown {
  return column.type === "computed"
    ? derivedValue(derived, column.from ?? "")
    : row[column.field];
}

/** The format a column's numbers read by: its own, on a `number`, an
 *  `amount` or a `computed` column, and none on any other type, which ignores
 *  one. */
export function formatOf(column: Column): NumberFormat | undefined {
  return column.type === "number" ||
    column.type === "amount" ||
    column.type === "computed"
    ? column.format
    : undefined;
}

/** The figure a cell shows, or null where it shows none: an amount's stored
 *  number or what its sum works out to, and any other column's value where
 *  that is a number. */
export function cellFigure(column: Column, row: Row, derived: Derived): number | null {
  const value = cellValue(column, row, derived);
  if (column.type === "amount") return amountValue(value);
  return typeof value === "number" ? value : null;
}

/** Whether a column is a figure: a `number`, an `amount` or a `computed`
 *  column with a format. A figure is right-aligned and drawn in ink, a
 *  computed one and a read-only one included, rather than as the muted
 *  read-out either otherwise gets. */
export function isFigure(column: Column): boolean {
  return formatOf(column) !== undefined;
}

/** Whether a cell holds something that is not what its column describes: a
 *  number column holding `"1994"`, a boolean holding `"true"`, a null where
 *  the editor writes an absent field.
 *
 *  Such a value is shown as it is and marked, never hidden: a cell that looked
 *  empty would invite an edit that overwrote something the file meant. */
export function cellMismatch(column: Column, row: Row): boolean {
  const value = row[column.field];
  if (value === undefined) return false;
  switch (column.type) {
    case "computed":
      return false;
    case "number":
      return typeof value !== "number";
    case "amount":
      // An empty string is a cleared cell, as it is for a date.
      return value !== "" && amountValue(value) === null;
    case "boolean":
      return typeof value !== "boolean";
    case "map":
      return value === null || typeof value !== "object" || Array.isArray(value);
    case "list":
      return !Array.isArray(value) || value.some((item) => typeof item !== "string");
    case "select":
      return column.numeric_value
        ? typeof value !== "number"
        : typeof value !== "string";
    case "date":
      // An empty string is what a cleared cell holds in a table whose new
      // rows start with one, and an empty box is what it is.
      return value !== "" && !isStoredDate(value, column.allow_month);
    default:
      return typeof value !== "string";
  }
}

/** The text a cell shows: a computed column's derived value, a select's label,
 *  a boolean's word, a map's entries, a number as its column's format reads
 *  it, a date in its display form, and anything else as it is stored. A value
 *  that does not match its column shows as it is stored, and so does a derived
 *  value that is not a number, format or no format. */
export function cellText(column: Column, row: Row, derived: Derived): string {
  if (column.type !== "computed" && cellMismatch(column, row)) {
    const value = row[column.field];
    return value === null ? "null" : asText(value);
  }

  const format = formatOf(column);
  const value = cellValue(column, row, derived);
  if (format && typeof value === "number") return formattedText(value, format);

  switch (column.type) {
    case "amount": {
      const figure = amountValue(value);
      if (figure === null) return "";
      return format ? formattedText(figure, format) : String(figure);
    }
    case "select": {
      if (value == null || value === "") return "";
      return optionLabel(optionsForRow(column, row), String(value));
    }
    case "boolean": {
      if (typeof value !== "boolean") return "";
      return value ? "Yes" : "No";
    }
    case "date": {
      return typeof value === "string" ? dateText(value, column.allow_month) : "";
    }
    case "list": {
      return listItems(value)
        .map((item) => optionLabel(column.options, item))
        .join(", ");
    }
    case "map": {
      return mapEntries(value)
        .map(
          (e) =>
            `${optionLabel(column.key_options, e.key)}: ${optionLabel(
              column.value_options,
              e.text,
            )}`,
        )
        .join(", ");
    }
    default: {
      return value == null ? "" : String(value);
    }
  }
}

// ── Typing ──────────────────────────────────────────────────────────────────

/** What a cell's own box holds for the row before anything is typed into it:
 *  a number as JavaScript writes it, text as it is stored, the lines of a cell
 *  of several lines as a box of several lines holds them, a value its column
 *  does not describe as the cell reads it, and nothing for an absent field. A
 *  formatted number's box and a date's hold what is being typed while they are
 *  focused, and keep that themselves. */
export function boxText(column: Column, row: Row): string {
  const value = row[column.field];
  if (column.type === "number") {
    if (cellMismatch(column, row)) return cellText(column, row, null);
    return typeof value === "number" ? String(value) : "";
  }
  if (editsAsLines(column, value)) return linesText(value);
  return value == null ? "" : String(value);
}

/** What an input event in a cell's box asks of the row, given what the box
 *  read before the event and what it reads after.
 *
 *  Every input event marks the field as typed into, since retyping a value is
 *  how a reader says it still stands. Only one that changed what the box reads
 *  writes the cell. One that did not—a value typed over itself, or a key an
 *  empty number box does not take, such as a lone "-", which leaves it reading
 *  nothing—leaves the row alone: written, the empty box would be a cleared
 *  cell, and an absent field would come back as the empty string
 *  `new_row.defaults` gives it, a change nobody made. */
export function boxInput(before: string, after: string): "mark" | "write" {
  return after === before ? "mark" : "write";
}

/** The lowercased text a cell contributes to filtering. A select, a date and
 *  an amount contribute what they store as well as what they show, and a formatted number
 *  its plain number as well as its formatted one, so either can be searched
 *  for: "1234" finds 1,234.50, "2026-11" and "nov-2026" both find
 *  02-Nov-2026, and "*10" finds the sum 6.12*10. */
export function cellSearchText(
  column: Column,
  row: Row,
  derived: Derived,
): string {
  const shown = cellText(column, row, derived);
  if (column.type === "list") {
    return `${listItems(row[column.field]).join(" ")} ${shown}`.toLowerCase();
  }
  if (column.type === "select" || column.type === "date" || column.type === "amount") {
    const stored = row[column.field];
    const storedText = stored == null ? "" : String(stored);
    return `${storedText} ${shown}`.toLowerCase();
  }
  const value = cellValue(column, row, derived);
  if (isFigure(column) && typeof value === "number") {
    return `${String(value)} ${shown}`.toLowerCase();
  }
  return shown.toLowerCase();
}

/** The completion list a datalist offers: the fixed one the server computed, or
 *  one built from the rows on screen. */
export function datalistOptions(
  list: Datalist,
  rows: readonly Row[],
): string[] {
  if (isFixedDatalist(list)) return [...list.options];

  const { fields, separator } = list.from_rows;
  const seen = new Set<string>();
  for (const row of rows) {
    const parts = fields.map((field) => {
      const value = row[field];
      return value == null ? "" : String(value).trim();
    });
    // A row with nothing in the first field names nobody and nothing.
    if (parts.length === 0 || parts[0] === "") continue;
    const joined = parts.filter((part) => part !== "").join(separator);
    if (joined !== "") seen.add(joined);
  }
  return [...seen].sort(collator.compare);
}

// ── Sorting ─────────────────────────────────────────────────────────────────

/** What a cell sorts by. */
export interface SortKey {
  /** Whether the cell shows nothing, which sorts last in either direction. */
  blank: boolean;
  /** The value it shows: a computed column's derived value, and an amount's
   *  figure. */
  value: unknown;
  /** The text compared where the two values are not both numbers or both
   *  booleans: what the cell shows, and for a date what it stores. */
  text: string;
}

const sortKeys = perKey((column: Column) =>
  perRow((row, derived): SortKey => {
    const shown = cellText(column, row, derived);
    const value =
      column.type === "amount"
        ? cellFigure(column, row, derived)
        : cellValue(column, row, derived);
    return {
      blank: shown === "",
      value,
      text: column.type === "date" ? asText(value) : shown,
    };
  }),
);

/** What a row sorts by under a column. */
export function sortKey(column: Column, row: Row, derived: Derived): SortKey {
  return sortKeys(column)(row, readBy(column, derived));
}

/** The derivation as far as a column's cells depend on it, which is only a
 *  computed column's. */
function readBy(column: Column, derived: Derived): Derived {
  return column.type === "computed" ? derived : null;
}

const collator = new Intl.Collator();

/** Compare what two rows sort by, ascending. Neither cell may be blank:
 *  where a blank goes is for `visibleIndices` to say.
 *
 *  Two genuine numbers compare numerically, so a computed column of numbers
 *  puts 987 before 1234, and two booleans false before true. An amount
 *  compares by its figure, a sum by what it works out to. A date compares by
 *  the text it stores, since ISO text sorts by date where the text a date
 *  reads as does not, and a month comes before the days in it. Everything else
 *  compares by the text the cell shows, which is what keeps a value that does
 *  not match its column sorting where it appears. */
export function compareKeys(a: SortKey, b: SortKey): number {
  if (typeof a.value === "number" && typeof b.value === "number") {
    return a.value - b.value;
  }
  if (typeof a.value === "boolean" && typeof b.value === "boolean") {
    return Number(a.value) - Number(b.value);
  }
  return collator.compare(a.text, b.text);
}

export type SortDirection = "asc" | "desc";

export interface Sort {
  field: string;
  direction: SortDirection;
}

/** The next state of a header that is clicked: ascending, then descending,
 *  then off. */
export function nextSort(current: Sort | null, field: string): Sort | null {
  if (current?.field !== field) return { field, direction: "asc" };
  if (current.direction === "asc") return { field, direction: "desc" };
  return null;
}

// ── Muting ──────────────────────────────────────────────────────────────────

/** Whether a row is drawn muted: the row holds exactly `true` in the field
 *  the schema's `muted_by` names, or its derivation does under the key
 *  `muted_by_derived` names. Anything else—absent, `false`, the string
 *  `"true"`—leaves the row as it is, the same way a boolean cell holding such
 *  a value is marked rather than read as a yes.
 *
 *  The stored field is read from the row on screen, so a row mutes and comes
 *  back as soon as the cell is edited, before the write; the derived one
 *  follows the derivation, so it changes when the next derive answers. It
 *  changes nothing else about the row: what is written, where it sorts, and
 *  whether a filter finds it. */
export function rowMuted(schema: Schema, row: Row, derived: Derived): boolean {
  if (schema.muted_by !== undefined && row[schema.muted_by] === true) {
    return true;
  }
  return (
    schema.muted_by_derived !== undefined &&
    derivedValue(derived, schema.muted_by_derived) === true
  );
}

// ── Filtering ───────────────────────────────────────────────────────────────

export interface FilterPlan {
  field: string | null;
  terms: string;
}

function normaliseHeader(text: string): string {
  return text.toLowerCase().replace(/[\s_-]+/g, "");
}

/** `header: terms` narrows to one column, anything else searches every column.
 *  A header that names no column is searched for as plain text. */
export function parseFilter(
  text: string,
  columns: readonly Column[],
): FilterPlan {
  const trimmed = text.trim();
  if (!trimmed) return { field: null, terms: "" };

  const colon = trimmed.indexOf(":");
  if (colon > 0) {
    const head = normaliseHeader(trimmed.slice(0, colon));
    const rest = trimmed.slice(colon + 1).trim();
    const column = columns.find(
      (c) =>
        normaliseHeader(c.field) === head || normaliseHeader(c.label) === head,
    );
    if (column) return { field: column.field, terms: rest.toLowerCase() };
  }
  return { field: null, terms: trimmed.toLowerCase() };
}

const searchText = perKey((columns: readonly Column[]) => {
  const textOf = (computed: boolean) => {
    const searched = columns.filter((column) => (column.type === "computed") === computed);
    // A filter is one line, so one that spans two cells matches neither.
    return perRow((row, derived) =>
      searched.map((column) => cellSearchText(column, row, derived)).join("\n"),
    );
  };
  const stored = textOf(false);
  const computed = textOf(true);
  return (row: Row, derived: Derived) => `${stored(row, null)}\n${computed(row, derived)}`;
});

/** Whether the filter finds a row. A search of every column also searches
 *  `extra`, lowercased text the row is known by beyond its own cells: in a
 *  grouped table, its group's heading, since the group field is usually not a
 *  column. A search narrowed to one column searches that column alone. */
export function rowMatches(
  row: Row,
  derived: Derived,
  columns: readonly Column[],
  plan: FilterPlan,
  extra = "",
): boolean {
  if (!plan.terms) return true;
  if (plan.field) {
    const column = columns.find((c) => c.field === plan.field);
    return column
      ? cellSearchText(column, row, derived).includes(plan.terms)
      : false;
  }
  return (
    extra.includes(plan.terms) || searchText(columns)(row, derived).includes(plan.terms)
  );
}

// ── Speaking ────────────────────────────────────────────────────────────────

/** Where to fetch the audio for a cell's value.
 *
 *  The URL-encoded value replaces `{value}`. An `override` — what the page
 *  stored under the column's `storage_key` — replaces the origin entirely,
 *  including the port, so a service moved to another host or port is reached
 *  without rebuilding the bundle. */
export function speakUrl(
  speak: Speak,
  value: string,
  override?: string | null,
): string {
  const url = speak.url.replace("{value}", encodeURIComponent(value));
  if (!override) return url;
  try {
    const target = new URL(url);
    const origin = new URL(override);
    // Assigning the origin's host carries its port, or clears the port when it
    // names none, which is what an origin means.
    target.protocol = origin.protocol;
    target.host = origin.host;
    target.port = origin.port;
    return target.toString();
  } catch {
    // An override that is not a URL is ignored rather than fatal.
    return url;
  }
}

// ── Sizing ──────────────────────────────────────────────────────────────────

/** Which way an open cell of several lines grows, and how tall it may be.
 *
 *  It opens downward, over the rows beneath it, where its text fits there.
 *  Where it does not, it opens upward if there is more room above, so a cell
 *  near the bottom of the pane is not cut off by the pane's edge. Either way it
 *  is no taller than the room on its side, and scrolls inside itself beyond
 *  that, so the whole box is always on screen. `wanted` is the height its text
 *  asks for, and `least` the height of a cell at rest, below which it never
 *  goes. */
export function openBoxPlacement(
  wanted: number,
  below: number,
  above: number,
  least: number,
): { up: boolean; max: number } {
  const up = wanted > below && above > below;
  return { up, max: Math.max(least, up ? above : below) };
}

/** How many chips a cell shows before it says how many more there are.
 *
 *  A fixed count rather than a measurement: the cell is one line of a dense
 *  grid, the count is the same for every row of a column, and a rule that
 *  cannot be predicted from the schema is a rule nobody can design a table
 *  around. */
export const CHIPS_SHOWN = 3;

/** What a cell shows and how many entries it stands for. */
export function chipsFor<T>(entries: readonly T[]): {
  shown: readonly T[];
  more: number;
} {
  if (entries.length <= CHIPS_SHOWN) return { shown: entries, more: 0 };
  return {
    shown: entries.slice(0, CHIPS_SHOWN),
    more: entries.length - CHIPS_SHOWN,
  };
}

/** How wide a chip may grow before it is cut short.
 *
 *  Cutting a chip is for the entry too long to show, not for the ordinary one:
 *  a key of a few characters beside a word of a value fits easily in a cell
 *  this wide, and cutting it there would hide text the cell had room for.
 *
 *  The cell is the other bound, and it is not written here: a chip is a flex
 *  item that may shrink, so one too wide for the line it wrapped onto is
 *  brought down to it. Writing that as a percentage would do nothing, since a
 *  percentage against a container sized by its own contents is indefinite. */
export const CHIP_MAX_WIDTH = "16rem";

/** Which half of a chip gives way when the two together do not fit.
 *
 *  The value does, and by a wide margin, because the key is what says which
 *  entry this is: a chip reading `Central …` still names its entry, where one
 *  reading `Cent… Several` names nothing. The key gives way only when it
 *  alone is too long for the cell, which is why its share is not zero. */
export const CHIP_KEY_SHRINK = 1;
export const CHIP_VALUE_SHRINK = 999;

export function chipStyle(): CSSProperties {
  // `minWidth: 0` is what lets a chip shrink to the line it is on; without it
  // a flex item refuses to go below the width of its own content.
  return { maxWidth: CHIP_MAX_WIDTH, minWidth: 0 };
}

export function chipKeyStyle(): CSSProperties {
  return {
    flexShrink: CHIP_KEY_SHRINK,
    minWidth: 0,
    overflow: "hidden",
    textOverflow: "ellipsis",
  };
}

export function chipValueStyle(): CSSProperties {
  return {
    flexShrink: CHIP_VALUE_SHRINK,
    minWidth: 0,
    overflow: "hidden",
    textOverflow: "ellipsis",
  };
}

/** The width that makes `width_ch: n` mean n characters of content.
 *
 *  A control is measured by its border box, and what it puts around the text —
 *  padding, border, a select's arrow — comes out of that box. A width of
 *  exactly `n` characters would therefore fit two or three fewer than it says,
 *  which is how a ten-character column clips every ten-character value. The
 *  padding and border are one custom property so this and the stylesheet
 *  cannot drift apart; a select adds the room its arrow takes, a date box
 *  the room its calendar button takes, and a formatted number the room its
 *  unit takes.
 *
 *  `undefined` means the column named no width and the control keeps whatever
 *  width its own class gives it. */
export function controlWidth(column: Column): string | undefined {
  const n = widthChOf(column);
  if (n === undefined) return undefined;
  return `calc(${n + unitChars(column)}ch + var(--field-chrome)${buttonRoom(column)})`;
}

/** The characters a formatted number's unit takes beside it: the unit and the
 *  space before it, or none. `width_ch` counts the number alone, commas
 *  included, so a column's width does not change with the word after it. */
export function unitChars(column: Column): number {
  const unit = formatOf(column)?.unit;
  return unit ? unit.length + 1 : 0;
}

/** The room a control's own button takes inside its box: a select's arrow,
 *  the arrow browsers give a text input that completes from a datalist, and
 *  a date box's calendar button, which with the space beside it is wider than
 *  an arrow. A read-only column draws no control, and so no button, and a
 *  date column without a calendar draws none either. */
function buttonRoom(column: Column): string {
  if (column.read_only) return "";
  if (column.type === "date") return column.no_calendar ? "" : " + var(--field-picker)";
  if (column.type === "select" || column.datalist !== undefined) {
    return " + var(--field-arrow)";
  }
  return "";
}

/** The character count a column asks for, including the default a text column
 *  takes when it names none, and a date column's: 11, which fits 30-Sep-2026. */
export function widthChOf(column: Column): number | undefined {
  if (column.width_ch !== undefined) return column.width_ch;
  switch (column.type) {
    case "string":
    case "text":
    case "spaced-string":
    case "multiline":
      return column.wide ? 40 : 16;
    case "date":
      return 11;
    default:
      // A number, a select, a boolean and a map are as wide as their own
      // class makes them until a table says otherwise.
      return undefined;
  }
}

/** The options a select offers, with the stored value added when the schema
 *  does not list it, so an unknown value is shown rather than silently lost. */
export function selectOptions(
  column: Column,
  row: Row,
): readonly SelectOption[] {
  const options = optionsForRow(column, row);
  const value = row[column.field];
  const stored = value == null ? "" : String(value);
  if (stored === "" || options.some((o) => o.value === stored)) return options;
  return [{ value: stored, label: `${stored} (not in the list)` }, ...options];
}

/** What sits in the controls at the start of each row, and their width in
 *  pixels. */
export interface RowControls {
  /** A drag handle, which a grouped table's rows and a `fixed_order` table's
   *  lack. */
  handle: boolean;
  /** A delete button, which a `fixed_rows` table's rows lack. */
  remove: boolean;
  /** A link to the row's page. */
  link: boolean;
  /** The width of the controls, the sum of the sizes in the row's markup: the
   *  cell's padding (12 + 8), a drag handle (24), a gap (8) and a delete
   *  button (32), and a link (32) after a wider gap (8 + 12), kept apart from
   *  the delete button so that a thumb aiming at one does not land on the
   *  other. A table whose rows carry none of them keeps only a gutter (12),
   *  the width of the space after a cell, so its first column is not drawn
   *  against the table's edge. */
  width: number;
}

/** The row controls of a table. */
export function rowControls(
  schema: Pick<Schema, "fixed_order" | "fixed_rows" | "link">,
  grouped: boolean,
): RowControls {
  const handle = !grouped && schema.fixed_order !== true;
  const remove = schema.fixed_rows !== true;
  const link = schema.link !== undefined;
  let width = 0;
  if (handle) width += 24;
  if (remove) width += (handle ? 8 : 0) + 32;
  if (link) width += (handle || remove ? 8 : 0) + 12 + 32;
  width += width > 0 ? 12 + 8 : 12;
  return { handle, remove, link, width };
}
