// Fetch client for the editor's server. The server owns the file I/O, the
// schema, the validation, and the derivation; the browser reads and writes over
// the API and renders whatever the schema describes.
import { ApiError, NoAnswerError } from "./errors";
import type { Overview, Row, Schema, ValidationError } from "./schema";
import type {
  ActionResult,
  FrameEntry,
  LinkEntry,
  TableEntry,
  ViewEntry,
  ViewParam,
  ViewPayload,
} from "./view";

/** `GET api/app`: the shell's name, what it serves, the links its top bar
 *  carries, the order its switcher offers them in, and what a bare address
 *  opens. `views`, `frames`, `links`, `switcher` and `front` are absent from an
 *  app that has none, and `switcher` from one whose order is the views, then
 *  the tables, then the frames, then the links. */
export interface AppPayload {
  name: string;
  subtitle?: string;
  views?: ViewEntry[];
  tables: TableEntry[];
  frames?: FrameEntry[];
  links?: LinkEntry[];
  switcher?: string[];
  front?: { view: string } | { table: string };
}

/** `GET api/<table>`. `version` is the whole file the rows were read from,
 *  as it was when they were read; a write states it back. `overview` is
 *  absent where the table says nothing about its rows taken together.
 *  `params` and `args` are the table's parameters and what the address
 *  settled to, in the shapes a view's take, and both are absent where the
 *  table has no parameters. */
export interface TableGet {
  schema: Schema;
  rows: Row[];
  derived: unknown[];
  errors: ValidationError[];
  overview?: Overview;
  siblings: unknown;
  version: string;
  params?: ViewParam[];
  args?: Record<string, string>;
  /** The tables drawn below this one on its page, in order, each with its
   *  title where it is headed with one. Absent where there are none. */
  below?: { table: string; title?: string }[];
}

/** The fields of one row the reader typed into since it was last written,
 *  by the row's one-based line. */
export interface EditedLine {
  line: number;
  fields: string[];
}

/** A row the server's stamp changed, whole, under its one-based line in the
 *  rows the request sent. */
export interface StampedRow {
  line: number;
  row: Row;
}

/** `POST api/<table>/derive`, which writes nothing. `stamped` is absent
 *  where the stamp changed no row, and `overview` where the table says
 *  nothing about its rows taken together. */
export interface DeriveResult {
  derived: unknown[];
  errors: ValidationError[];
  overview?: Overview;
  stamped?: StampedRow[];
}

/** `PUT api/<table>`: the same, and the version the file now has, which the
 *  next write states. `notice` is a sentence the server had for the reader
 *  about the write—a rate that could not be fetched, a push that failed—and
 *  is absent where it had none. */
export interface PutResult extends DeriveResult {
  version: string;
  notice?: string;
}

/** The API root for a page served at `pathname`.
 *
 *  Every request is made against the path the page itself was served from, so
 *  the UI works at `/` and equally behind a reverse-proxy prefix such as
 *  `/lib/`, where the API is at `/lib/api`. */
export function apiRoot(pathname: string): string {
  return pathname.replace(/\/?(index\.html)?$/, "") + "/api";
}

let root: string | null = null;

/** The API root of the running page, worked out once on first use so that this
 *  module can be loaded where there is no document. */
function api(): string {
  if (root === null) root = apiRoot(window.location.pathname);
  return root;
}

const JSON_HEADERS = { "Content-Type": "application/json" } as const;

/** Resolve a response to JSON, surfacing the server's `{ error }` body as the
 *  message of a thrown ApiError carrying the status it was refused with. */
async function asJson<T>(res: Response): Promise<T> {
  if (!res.ok) {
    let message = `HTTP ${res.status}`;
    try {
      const body = (await res.json()) as { error?: unknown };
      if (typeof body?.error === "string") message = body.error;
    } catch {
      // Non-JSON error body; keep the status-line message.
    }
    throw new ApiError(res.status, message);
  }
  return (await res.json()) as T;
}

/** A query string carrying a page's arguments, or nothing where there are
 *  none, so a page with no parameters asks the bare address. */
export function querySuffix(args: Record<string, string>): string {
  const query = new URLSearchParams(args).toString();
  return query === "" ? "" : `?${query}`;
}

/** The address of a frame's document. */
export function frameSource(name: string): string {
  return `${api()}/frames/${encodeURIComponent(name)}`;
}

export function getApp(): Promise<AppPayload> {
  return fetch(`${api()}/app`).then((r) => asJson<AppPayload>(r));
}

/** Read a table under `args`, past the browser's cache.
 *
 *  The server says the same thing in `Cache-Control`; this is the same
 *  requirement stated by the one request that most depends on it, since a body
 *  served from a cache would leave the editor holding a version the file does
 *  not have and every save refused. */
export function getTable(
  table: string,
  args: Record<string, string>,
): Promise<TableGet> {
  return fetch(`${api()}/${table}${querySuffix(args)}`, {
    cache: "no-store",
  }).then((r) => asJson<TableGet>(r));
}

/** `GET api/<table>/version`: the version the table's file has now, in the
 *  form a read carries it, without reading the table. */
export function getVersion(table: string): Promise<string> {
  return fetch(`${api()}/${table}/version`, { cache: "no-store" })
    .then((r) => asJson<{ version: string }>(r))
    .then((body) => body.version);
}

/** `GET api/views/<view>`: a page the server computed, with its parameters as
 *  the query string the address carried. */
export function getView(
  view: string,
  args: Record<string, string>,
): Promise<ViewPayload> {
  return fetch(
    `${api()}/views/${encodeURIComponent(view)}${querySuffix(args)}`,
  ).then((r) => asJson<ViewPayload>(r));
}

/** How long an action waits for the server's answer before giving up on it.
 *  An answer lost on the way, as on a phone whose connection dropped, would
 *  otherwise leave its Save button saying it is saving until the page is
 *  reloaded. */
export const ACTION_TIMEOUT_MS = 30_000;

/** `POST api/views/<view>/actions/<name>`: what a form on the page asks to be
 *  written.
 *
 *  The arguments travel in the address, exactly as they do for a render, so
 *  the server settles them the same way and the action is about the same thing
 *  the page was. The body is the form's answers, all of them text, which is
 *  what a control on a page produces. `keepalive` lets the request outlive the
 *  page that sent it, which is what an action sent on the way out needs, and
 *  `signal` stops waiting for it.
 *
 *  An answer that has not arrived within `timeoutMs` is given up on, and the
 *  promise rejects with a `NoAnswerError`. A `timeoutMs` of null sets no
 *  deadline, for a caller that keeps one of its own. */
export function postAction(
  view: string,
  action: string,
  args: Record<string, string>,
  fields: Record<string, string>,
  options: {
    keepalive?: boolean;
    signal?: AbortSignal;
    timeoutMs?: number | null;
  } = {},
): Promise<ActionResult> {
  const { timeoutMs = ACTION_TIMEOUT_MS, signal, keepalive } = options;
  const deadline = timeoutMs === null ? null : AbortSignal.timeout(timeoutMs);
  const signals = [signal, deadline].filter((s) => s != null);
  const path = `${api()}/views/${encodeURIComponent(view)}/actions/${encodeURIComponent(action)}`;
  return fetch(`${path}${querySuffix(args)}`, {
    method: "POST",
    headers: JSON_HEADERS,
    body: JSON.stringify({ fields }),
    keepalive,
    signal: signals.length === 0 ? undefined : AbortSignal.any(signals),
  })
    .then((r) => asJson<ActionResult>(r))
    .catch((e: unknown) => {
      if (deadline?.aborted && !signal?.aborted) {
        throw new NoAnswerError();
      }
      throw e;
    });
}

/** The rows the other tables on a page have on screen, by table. */
export type Alongside = Record<string, readonly Row[]>;

/** The body of a derive or a write: the rows, the edits where there are any,
 *  since a body that lists none is simply not stamped, and the other tables'
 *  rows where the table shares its page. */
export function rowsBody(
  rows: readonly Row[],
  edited: readonly EditedLine[],
  version?: string,
  alongside: Alongside = {},
): string {
  return JSON.stringify({
    rows,
    ...(version === undefined ? {} : { version }),
    ...(edited.length === 0 ? {} : { edited }),
    ...(Object.keys(alongside).length === 0 ? {} : { alongside }),
  });
}

/** Write the rows, returning the derivation of what was written, the version
 *  the file now has, and the rows the server stamped.
 *
 *  `args` are the arguments the rows were read under, which say which rows of
 *  the file these replace. `version` is the file as it was when these rows
 *  were read. The server refuses the write with a 409 where the file holds
 *  something else, so a change made after the read is never written over. */
export function putTable(
  table: string,
  args: Record<string, string>,
  rows: readonly Row[],
  version: string,
  edited: readonly EditedLine[] = [],
  alongside: Alongside = {},
): Promise<PutResult> {
  return fetch(`${api()}/${table}${querySuffix(args)}`, {
    method: "PUT",
    headers: JSON_HEADERS,
    body: rowsBody(rows, edited, version, alongside),
  }).then((r) => asJson<PutResult>(r));
}

/** Stamp as a preview, derive and validate without writing, which backs the
 *  live indicators. `args` are the arguments the rows were read under. */
export function deriveTable(
  table: string,
  args: Record<string, string>,
  rows: readonly Row[],
  edited: readonly EditedLine[] = [],
  alongside: Alongside = {},
): Promise<DeriveResult> {
  return fetch(`${api()}/${table}/derive${querySuffix(args)}`, {
    method: "POST",
    headers: JSON_HEADERS,
    body: rowsBody(rows, edited, undefined, alongside),
  }).then((r) => asJson<DeriveResult>(r));
}
