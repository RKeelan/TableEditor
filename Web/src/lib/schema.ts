// The schema a table sends with its rows, mirroring the crate's `Schema` field
// for field. The server rebuilds it on every GET, so everything the editor
// needs to render a table is data here and nothing is held in the browser.

import type { Card, Tone, ViewSection } from "./view";

/** One choice in a select, a map key, or a map value. */
export interface SelectOption {
  value: string;
  label?: string;
}

/** A select whose options depend on another column: look the row's value of
 *  `field` up in `options`. A value with no entry offers no choices. */
export interface OptionsBy {
  field: string;
  options: Record<string, SelectOption[]>;
}

/** Where a cell's play button sends its value. */
export interface Speak {
  url: string;
  storage_key: string;
}

/** How a number reads: `decimals` places always shown, the thousands grouped,
 *  a fraction shown as a percentage, a word drawn after it, and the tone a
 *  figure below zero is drawn in. It changes what a cell shows and never what
 *  it stores. */
export interface NumberFormat {
  decimals: number;
  grouped?: boolean;
  percent?: boolean;
  unit?: string;
  negative?: Tone;
}

export type ColumnType =
  | "string"
  | "text"
  | "spaced-string"
  | "multiline"
  | "number"
  | "boolean"
  | "select"
  | "computed"
  | "map"
  | "list"
  | "date"
  | "amount";

/** One column. The `map` fields are flattened into the column by the server,
 *  so they are present together or not at all. */
export interface Column {
  field: string;
  label: string;
  type: ColumnType;
  allow_empty?: boolean;
  wide?: boolean;
  /** Draw the value without a control: the server sets it, or the file is
   *  where it is changed. A `computed` column is read-only already. */
  read_only?: boolean;
  width_ch?: number;
  options?: SelectOption[];
  options_by?: OptionsBy;
  cascades_to?: string[];
  numeric_value?: boolean;
  int_only?: boolean;
  datalist?: string;
  from?: string;
  /** How the column's numbers read. Honoured on a `number`, an `amount` and
   *  a `computed` column, and ignored on every other type. */
  format?: NumberFormat;
  /** Set the column's figures in bold, in rows, headings and the footer. A
   *  table's only. */
  strong?: boolean;
  /** The groups of the table's `group_by` whose rows are shaded by their
   *  value in this column. A table's only. */
  shaded_within?: string[];
  /** Let a `date` column hold a month, `YYYY-MM`, as well as a day. */
  allow_month?: boolean;
  /** Draw a `date` column's box with no calendar button. */
  no_calendar?: boolean;
  speak?: Speak;
  /** The field of the same row holding this cell's link target. Honoured where
   *  a cell is read rather than edited: a computed column, and every column of
   *  a view. */
  href?: string;
  key_label?: string;
  value_label?: string;
  key_options?: SelectOption[];
  value_options?: SelectOption[];
  allow_new_keys?: boolean;
  allow_new_values?: boolean;
  /** Let a `list` column take an item its `options` do not offer. */
  allow_new_items?: boolean;
  /** What a chip shows before the value. Absent means the key's label. */
  chip?: "label" | "key";
  /** Whether each cell can carry a note, kept in the schema's `notes_in`
   *  field. */
  notes?: boolean;
  /** The column whose note this one is drawn in, rather than in the grid. */
  in_note_of?: string;
}

/** How a new row starts: take `defaults`, then carry each named field forward
 *  from the rows already there. */
export interface NewRowSpec {
  defaults: Record<string, unknown>;
  carry_forward: string[];
}

/** A completion list, in one of the two forms the server sends: a fixed list it
 *  computed, or one built live from the rows on screen. */
export type Datalist =
  | { options: string[] }
  | { from_rows: { fields: string[]; separator: string } };

/** A link from each row into one of the app's views: `args` pairs each of
 *  the view's parameters the link answers with the field of the row that
 *  answers it. */
export interface RowLink {
  view: string;
  args: Record<string, string>;
}

export interface Schema {
  table: string;
  title: string;
  sortable?: boolean;
  fixed_order?: boolean;
  fixed_rows?: boolean;
  /** The field whose value `true` draws a row muted. */
  muted_by?: string;
  /** The key of each row's derivation whose value `true` draws it muted. */
  muted_by_derived?: string;
  /** The field whose value says which group a row is drawn in, under the
   *  headings the table's overview gives. */
  group_by?: string;
  /** The field holding each row's notes, keyed by column field. */
  notes_in?: string;
  /** The key of each row's derivation holding its cells' settings, keyed by
   *  column field. */
  cells_from?: string;
  columns: Column[];
  new_row: NewRowSpec;
  datalists: Record<string, Datalist>;
  link?: RowLink;
}

/** One group of a grouped table: the rows holding `key` in the schema's
 *  `group_by` field, and the heading drawn above them. Each value is drawn
 *  under the column its field names, read the way that column reads. */
export interface RowGroup {
  key: string;
  title: string;
  facts?: string[];
  note?: string;
  values?: Record<string, unknown>;
}

/** A row pinned to the foot of the table: a title and values under columns,
 *  as a heading has. */
export interface Footer {
  title: string;
  values?: Record<string, unknown>;
}

/** What a table says about its rows taken together, rebuilt with every read,
 *  derive and write: the headings of its groups, its footer, and the cards and
 *  sections above it, which are a view's. A part it does not say is absent. */
export interface Overview {
  groups?: RowGroup[];
  footer?: Footer;
  cards?: Card[];
  /** Whether the cards sit in a band at the foot of the window rather than
   *  above the table. */
  dock_cards?: boolean;
  sections?: ViewSection[];
  /** The index of each section that begins a row of its own, beneath the
   *  sections before it. */
  section_rows?: number[];
}

/** A row as the editor handles it: the object the server sent, untouched but
 *  for the cells that were edited. Fields no column names are carried through. */
export type Row = Record<string, unknown>;

/** What a derivation says about one cell: a tone for it, that it cannot be
 *  edited, a figure shown while it is blank, a figure shown in place of what
 *  it holds, and a note about it. */
export interface CellSettings {
  tone?: Tone;
  read_only?: boolean;
  underlay?: number;
  figure?: number;
  note?: string;
}

/** What one row's derivation holds, keyed by the `from` of a computed column. */
export type Derived = Record<string, unknown> | null | undefined;

export interface ValidationError {
  line: number;
  field: string | null;
  message: string;
}

export function isFixedDatalist(
  list: Datalist,
): list is { options: string[] } {
  return "options" in list;
}

/** The label to show for a value, falling back to the value itself. */
export function optionLabel(
  options: readonly SelectOption[] | undefined,
  value: string,
): string {
  const found = options?.find((o) => o.value === value);
  return found?.label ?? value;
}

/** The options a select offers this row: its fixed list, or the list its parent
 *  column's current value maps to. */
export function optionsForRow(
  column: Column,
  row: Row,
): readonly SelectOption[] {
  if (column.options_by) {
    const parent = row[column.options_by.field];
    const key = parent == null ? "" : String(parent);
    return column.options_by.options[key] ?? [];
  }
  return column.options ?? [];
}
