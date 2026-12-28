/**
 * The invented tables that scripts/measure.ts serves, and a server that answers
 * for them as the crate does: an address, a schema, rows, and a derivation.
 *
 * A table's name says what it is: `<shape>-<rows>`, such as `flat-10000`.
 *
 * - `flat` is one list of rows, with columns of every type a cell can have.
 * - `grouped` is the same rows under headings, 25 to a group, with a footer.
 * - `stacked` is a flat table with a card above it and two tables below it,
 *   the second as long as the first, all scrolling as one page.
 *
 * The same name always gives the same rows.
 */

import type { Row } from "../src/lib/schema";

export type Shape = "flat" | "grouped" | "stacked";

const WORDS =
  "amber birch cedar delta ember fern grove heath inlet juniper kelp larch moss north ochre pine quartz reed slate thistle umber vale willow yarrow".split(
    " ",
  );
const KINDS = ["bryophyte", "conifer", "fern", "grass", "lichen", "sedge"];
const SITES = ["bog", "dune", "marsh", "meadow", "ridge", "shore"];
const PER_GROUP = 25;

/** Numbers from 0 up to 1 that are the same on every run. */
function sequence(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function makeRows(count: number): Row[] {
  const next = sequence(count);
  const pick = <T>(from: readonly T[]) => from[Math.floor(next() * from.length)];
  const some = (from: readonly string[], most: number) => {
    const taken = new Set<string>();
    for (let n = Math.floor(next() * (most + 1)); n > 0; n--) taken.add(pick(from));
    return [...taken];
  };
  return Array.from({ length: count }, (_, i) => {
    const row: Row = {
      name: `${pick(WORDS)} ${pick(WORDS)} ${i + 1}`,
      group: `G${Math.floor(i / PER_GROUP) + 1}`,
      kind: pick(KINDS),
      collector: `${pick(WORDS)} ${pick(WORDS)}`,
      found: `20${10 + Math.floor(next() * 16)}-0${1 + Math.floor(next() * 9)}-${10 + Math.floor(next() * 18)}`,
      height: Math.round(next() * 5000) / 10,
      cost: next() < 0.1 ? "12.5*3" : Math.round(next() * 100000) / 100,
      pressed: next() < 0.5,
      remarks: `${pick(WORDS)} by the ${pick(WORDS)} ${pick(SITES)}`,
    };
    const sites = some(SITES, 5);
    if (sites.length > 0) row.sites = sites;
    const counts = some(SITES, 4);
    if (counts.length > 0) {
      row.counts = Object.fromEntries(counts.map((site) => [site, Math.ceil(next() * 90)]));
    }
    if (next() < 0.3) row.label = `${pick(WORDS)}\n${pick(WORDS)}\n${pick(WORDS)}`;
    return row;
  });
}

function schemaOf(name: string, shape: Shape) {
  const options = (values: readonly string[]) =>
    values.map((value) => ({ value, label: value[0].toUpperCase() + value.slice(1) }));
  return {
    table: name,
    title: name,
    sortable: true,
    ...(shape === "grouped" ? { group_by: "group" } : {}),
    notes_in: "notes",
    columns: [
      { field: "name", label: "Name", type: "string", width_ch: 24, notes: true },
      { field: "kind", label: "Kind", type: "select", width_ch: 10, options: options(KINDS) },
      { field: "collector", label: "Collector", type: "string", datalist: "collectors" },
      { field: "found", label: "Found", type: "date" },
      { field: "height", label: "Height", type: "number", width_ch: 7 },
      {
        field: "cost",
        label: "Cost",
        type: "amount",
        width_ch: 9,
        format: { decimals: 2, grouped: true },
      },
      { field: "pressed", label: "Pressed", type: "boolean" },
      { field: "sites", label: "Sites", type: "list", options: options(SITES) },
      { field: "counts", label: "Counts", type: "map", key_options: options(SITES) },
      { field: "label", label: "Label", type: "multiline", width_ch: 14 },
      { field: "remarks", label: "Remarks", type: "text", wide: true },
      { field: "volume", label: "Volume", type: "computed", from: "volume", width_ch: 8 },
    ],
    new_row: { defaults: { name: "" }, carry_forward: ["kind"] },
    datalists: { collectors: { from_rows: { fields: ["collector"], separator: " " } } },
  };
}

function derive(shape: Shape, rows: readonly Row[]) {
  const height = (row: Row) => (typeof row.height === "number" ? row.height : 0);
  const derived = rows.map((row) => ({ volume: Math.round(height(row) * 3.1) }));
  // One row in the middle is reported as wrong, so an error far down a table
  // can be looked at.
  const middle = Math.ceil(rows.length / 2);
  const errors =
    rows.length === 0 ? [] : [{ line: middle, field: "height", message: "Check the height" }];
  if (shape === "flat") return { derived, errors };
  const totals = new Map<string, number>();
  let all = 0;
  for (const row of rows) {
    const key = String(row.group);
    totals.set(key, (totals.get(key) ?? 0) + height(row));
    all += height(row);
  }
  const rounded = (total: number) => Math.round(total * 10) / 10;
  const footer = { title: "All rows", values: { height: rounded(all) } };
  const overview =
    shape === "grouped"
      ? {
          groups: [...totals].map(([key, total]) => ({
            key,
            title: `Group ${key}`,
            values: { height: rounded(total) },
          })),
          footer,
        }
      : { footer, cards: [{ title: "Rows", figure: { value: rows.length, format: { decimals: 0, grouped: true } } }] };
  return { derived, errors, overview };
}

/** The shape and the number of rows a table's name asks for, or null where it
 *  asks for neither. */
function parseName(name: string): { shape: Shape; count: number } | null {
  const [, shape, count] = /^(flat|grouped|stacked)-(\d+)$/.exec(name) ?? [];
  return shape ? { shape: shape as Shape, count: Number(count) } : null;
}

/** Serve `page` and the tables on a port of 127.0.0.1, or a free one where
 *  `port` is 0. Edits are kept until the server stops, and written nowhere. */
export function serveTables(page: string, tables: readonly string[], port = 0) {
  const held = new Map<string, { rows: Row[]; version: number }>();
  const tableOf = (name: string) => {
    const parsed = parseName(name);
    if (!parsed) return null;
    let table = held.get(name);
    if (!table) {
      table = { rows: makeRows(parsed.count), version: 1 };
      held.set(name, table);
    }
    return { table, ...parsed };
  };

  return Bun.serve({
    hostname: "127.0.0.1",
    port,
    // A table of 10,000 rows is a few megabytes each way.
    maxRequestBodySize: 512 * 1024 * 1024,
    async fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === "/") {
        return new Response(Bun.file(page), { headers: { "Content-Type": "text/html" } });
      }
      const [, api, name, action] = pathname.split("/");
      if (api !== "api" || !name) return new Response(null, { status: 404 });
      if (name === "app") {
        return Response.json({
          name: "Measure",
          tables: tables.map((table) => ({ table, title: table })),
        });
      }
      const found = tableOf(name);
      if (!found) return Response.json({ error: `no table ${name}` }, { status: 404 });
      const { table, shape, count } = found;
      if (action === "version") return Response.json({ version: String(table.version) });
      if (action === "derive") {
        const { rows } = (await request.json()) as { rows: Row[] };
        return Response.json(derive(shape, rows));
      }
      if (request.method === "PUT") {
        table.rows = ((await request.json()) as { rows: Row[] }).rows;
        table.version += 1;
        return Response.json({ ...derive(shape, table.rows), version: String(table.version) });
      }
      return Response.json({
        schema: schemaOf(name, shape),
        rows: table.rows,
        ...derive(shape, table.rows),
        siblings: null,
        version: String(table.version),
        ...(shape === "stacked"
          ? {
              below: [
                { table: "flat-5", title: "Five rows" },
                { table: `flat-${count}`, title: "As many rows again" },
              ],
            }
          : {}),
      });
    },
  });
}
