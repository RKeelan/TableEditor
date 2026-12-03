# TableEditor

[![CI](https://github.com/RKeelan/TableEditor/actions/workflows/ci.yml/badge.svg)](https://github.com/RKeelan/TableEditor/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/RKeelan/TableEditor/blob/main/LICENSE)

`table-editor` is a loopback HTTP server and an embedded browser bundle for editing a repository's `Data/*.jsonl` tables. A repository describes its own tables in Rust—one `TableLogic` implementation per table and one `App` implementation for the collection—and gets the server, the routes, the file I/O, and the UI from the crate.

The browser holds no per-repository knowledge. Every table sends a column schema with its rows, and the editor renders whatever that schema describes, so a new table needs Rust and no JavaScript. The bundle's sources are in `Web/`, and the page they build ships inside the published crate, so a consumer needs Rust and nothing else. The crate is used by the author's private writing repositories, each of which serves its own tables under its own name and port.

## Depending on the crate

```toml
table-editor = "=0.9.9"
```

An exact version rather than a range, matching the policy the crate's own dependencies follow: an upgrade is a deliberate edit, and the schema the server sends is a contract with the page shipped beside it.

The default `server` feature is the editor: the HTTP server, the launcher, the column schema, the loopback probes, and the embedded bundle. A crate that only reads and writes the table files turns it off:

```toml
table-editor = { version = "=0.9.9", default-features = false }
```

What remains is the file format alone—the `jsonl` codec, the `amount` module and its `Amount` type, and the `ParseError`, `ValidationError`, and `ApiError` types—which depends on nothing but `serde` and `serde_json`. Neither `clap`, `tiny_http`, nor `anyhow` is built in that configuration.

`windows-sys` is a dependency on Windows alone, under the same feature, and only for the two calls that stop a detached worker inheriting the standard handles of the command that launched it. Windows hands a child every inheritable handle its parent holds whatever the child's own handles are set to, so without those calls a caller piping `app web` into anything would wait on a pipe the server holds open for as long as it runs. It is taken with the two feature flags those calls need and nothing else.

The minimum supported Rust version is 1.88, which is where `if let` chains landed. It is established by building on it rather than by guessing, and a release that needs a later compiler says so in `rust-version`.

### Work spanning this repository and a consumer

To try a change that is not released yet, point the registry name at a commit or a checkout from the consumer's own manifest:

```toml
[patch.crates-io]
table-editor = { git = "https://github.com/RKeelan/TableEditor.git", rev = "<sha>" }
# or, for a sibling checkout
table-editor = { path = "../TableEditor" }
```

The consumer's `table-editor = "=0.9.9"` stays as it is; the patch decides what that resolves to. The patched checkout's version has to match the pin, or cargo ignores the patch. A patched checkout serves whatever bundle that checkout has built, so run `./Deploy.ps1` there first or the editor's page is the placeholder. Keep the stanza in a gitignored `.cargo/config.toml` where it should not reach the consumer's history.

## A consumer

One table, one app, and the subcommand that runs the editor:

```rust
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use serde::{Deserialize, Serialize};
use table_editor::{
    ApiError, App, Column, Context, NewRow, Schema, Server, ServerArgs, Table, TableLogic,
    ValidationError,
};

#[derive(Serialize, Deserialize)]
struct Book {
    title: String,
    year: u32,
}

struct Books;

impl TableLogic for Books {
    type Row = Book;

    fn name(&self) -> &'static str {
        "books"
    }

    fn file(&self) -> &'static str {
        "Books.jsonl"
    }

    fn title(&self) -> &'static str {
        "Books"
    }

    fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
        Ok(Schema::new([
            Column::string("title", "Title"),
            Column::number("year", "Year"),
        ])
        .new_row(NewRow::new().with("title", "").with("year", 0)))
    }

    fn validate(&self, rows: &[Book], _ctx: &Context) -> Result<Vec<ValidationError>, ApiError> {
        Ok(rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.title.trim().is_empty())
            .map(|(idx, _)| ValidationError::field(idx + 1, "title", "title is required"))
            .collect())
    }

    fn derive(
        &self,
        rows: &[Book],
        _ctx: &Context,
    ) -> Result<Vec<serde_json::Value>, ApiError> {
        Ok(rows
            .iter()
            .map(|row| serde_json::json!({ "caption": format!("{} ({})", row.title, row.year) }))
            .collect())
    }
}

struct Library {
    books: Books,
}

impl App for Library {
    fn name(&self) -> &str {
        "Library"
    }

    fn tables(&self) -> Vec<&dyn Table> {
        vec![&self.books]
    }
}

#[derive(Parser)]
#[command(name = "library")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Edit the tables in a browser.
    Web(ServerArgs),
}

fn main() -> anyhow::Result<()> {
    // Parsing through an augmented command puts this app's own defaults into
    // the help for the table argument and --port.
    let command = ServerArgs::augment_help(Cli::command(), "books", 8788);
    let cli = Cli::from_arg_matches(&command.get_matches())?;

    match cli.command {
        Command::Web(args) => Server::new(Library { books: Books })
            .default_port(8788)
            .run(args),
    }
}
```

`Cli::parse()` works as well; it just leaves the two arguments describing the crate's defaults rather than this app's.

`augment_help` walks the whole command tree, so it does not matter where `ServerArgs` was flattened. It rewrites a command only where that command holds both `table` and `port` and both still carry this crate's own help, which is exactly what flattening `ServerArgs` leaves behind. A repository's own `--port` on some other subcommand is left as it was, and so is one whose help the repository has already rewritten. Nothing but the help text changes.

The consumer brings its own `anyhow`, `clap`, `serde`, and `serde_json`; the crate re-exports none of them.

`parse` and `serialize` default to plain JSONL, so a table whose row type serializes the way it is stored implements neither. `derive`, `stamp`, `overview` and `siblings` default to nothing.

`Table` is the object-safe façade the router dispatches through. A type implementing `TableLogic` gets it from the blanket implementation, as one implementing `ViewLogic` gets `View`. A wrapper that implements neither may implement `Table` or `View` itself and pass each request to the one inside; a type implementing both `TableLogic` and `Table` would collide with the blanket implementation.

## Files

All file I/O goes through `Context`, which resolves the `Data/` directory by walking up from the process's working directory, or takes the directory `Server::data_dir` names. `read` treats a missing file as a failure and `read_optional` treats it as absent, which is what a sibling table wants: a cross-check against a table that is not there is skipped rather than fatal.

A context reads each file from disk once and answers later asks for it from what it read. A context is built per request, so this is a per-request view rather than a cache that outlives one: a table whose `schema`, `validate`, `derive`, and `siblings` all consult the same sibling pay for one read and see one version of it, however the file changes underneath them, and the next request reads it afresh. The view holds even when the context is shared between threads, since a second reader waits on a read already in flight rather than starting one of its own. Parsing still happens per call, since the rows are handed out by value. A `write` replaces what the context has read, so a read after a write sees what was written.

What was read is remembered under the file name as it was spelled rather than the path it resolves to, so two spellings of one file would be read twice. A table's file comes from `TableLogic::file`, which is one string and a bare name, so a table and everything cross-checking against it name the file the same way by construction.

A table's file is a bare name: no directory separators, nothing absolute, and not `.` or `..`. Every file is resolved against the one data directory, and building a `Server` over a table that names anything else panics rather than serving it.

A table's own file must exist before the editor can open the table. The editor edits a table, it does not create one, so `GET /api/<table>` on a table whose file is missing is a 500 naming the file. A sibling table that is absent only costs the checks that consult it.

`write` puts the new text in a sibling temporary file and renames it over the target, so an interrupted write leaves the previous table intact rather than a truncated one.

`version` says what a file held: a hash of its bytes, as sixteen hex digits, and `absent` for a file that is not there. It answers for the text the context read rather than for the disk as it is now, so the rows a request serves and the version it serves them with describe one thing. It hashes the contents rather than reading the timestamp, because a timestamp says a file was touched where what matters is whether it now holds something else: a sync writing the same bytes back moves one and changes nothing anybody is holding. The hash is FNV-1a, which is a few lines, no dependency, and the same in every build, so a page that read a table from one server keeps saving through the next. Nothing is kept out by a version—anything that can write a table can state whatever version it likes—so telling two readings of a file apart is the whole of what it has to do.

## The API

`GET /api/app` describes the shell:

```json
{ "name": "Library",
  "views": [{ "view": "on-loan", "title": "On loan" },
            { "view": "branch", "title": "Branch", "in_switcher": false }],
  "tables": [{ "table": "books", "title": "Books" }],
  "front": { "view": "on-loan" } }
```

A `subtitle` is included when the app supplies one, and omitted otherwise. So are `views`, for an app that serves none, `links`, for one that puts none in its top bar, `switcher`, for one that leaves the top bar's order alone, and `front`, for one that leaves its front page alone—which means the first table. An app of tables alone therefore sends `name`, `subtitle` and `tables`, and a bundle that knows nothing of views has everything it needs. A view carries `in_switcher` only when it is false, since being in the switcher is what a view that says nothing gets. A table carries `in_switcher` on the same terms, only when it is false.

`links` lists the links the top bar carries beside the pages, as in `"links": [{ "link": "catalogue", "title": "Catalogue", "url": "https://openlibrary.org/" }]`: each one's name, the label the top bar draws, and the address it leads to.

`switcher` names the pages and links the top bar offers, in the order it offers them, as in `"switcher": ["books", "on-loan"]`. A bundle looks each name up among the views, then the tables, then the links, which is enough since no two of them share a name, and skips a name that is none of them. Without it, the top bar offers the views and then the tables, each in the order the payload lists them and only where `in_switcher` leaves them in, and then the links in the order the payload lists them, so the key is sent only where the app's order is something else. A bundle that knows nothing of it draws that order instead.

Four endpoints serve each table:

* `GET /api/<table>` returns `{ "schema": …, "rows": [ … ], "derived": [ … ], "errors": [ … ], "siblings": …, "version": "…" }`. `rows` is the stored table, or the rows of it the table's `shows` keeps, `derived` parallels it index for index, `errors` is the validation, `siblings` is whatever cross-table data the table supplies, and `version` is the whole file the rows were read from, as it was when they were read. Where the table's overview says anything, an `"overview": { … }` follows `errors` (see Overviews). Where the table has parameters, `"params": [ … ]` and `"args": { … }` follow `version`, in the shapes a view's answer gives them (see Table parameters).
* `PUT /api/<table>` takes `{ "rows": [ … ], "version": "…", "edited": [ { "line": 2, "fields": ["year"] } ] }`, stamps and writes those rows—in place of the rows a read under the same arguments sends, where the table has parameters (see Table parameters)—and returns `{ "derived": [ … ], "errors": [ … ], "version": "…" }`, with the `overview` of the rows as written after `errors` where it says anything. `edited` says which fields of which rows the reader typed into, and a body without it is not stamped (see Stamps). The answer carries `"stamped": [ … ]` after the version where the stamp changed any row, and a `"notice": "…"` after that where the stamp or the app's `after_write` had a sentence for the reader about the write (see Hooks). A validation error never refuses the write: the editor persists what it is given and shows the errors beside the cells. A `stamp`, `derive` or `validate` that cannot run at all is a different thing and is a 500, with nothing written.
* `POST /api/<table>/derive` takes the same rows and `edited`, stamps the rows as a preview, and answers with the derivation and the errors alone, the `overview` of the rows it was sent where it says anything, and `stamped` where the stamp changed a row. It writes nothing, so it states no version and is answered with none; a version in its body is ignored.
* `GET /api/<table>/version` returns `{ "version": "…" }`, the version the whole file has now, in the form a read carries it. It reads the file and nothing else—no schema, no hooks, no arguments—so a page can ask it every few seconds to learn whether the file has changed since it read the table.

Each of the first three takes the table's arguments as its query string, `GET /api/purchases?year=2025`, and settles them against the table's parameters as a view settles its own.

A table with tables below it on its page names them in its read, after `args`, as `"below": [{ "table": "donations", "title": "Donations" }, { "table": "allocations" }]`, each with its title where it is headed with one; the key is absent where there are none. A derive or a write of any table on such a page may carry the rows the others have on screen, `"alongside": { "donations": [ … ] }`, which the server has the request's reads see (see Several tables on one page). A table that is not another table on the page of the one addressed is a 400, and so are rows that are not that table's rows.

A write states the version of the file the rows it is writing were read from. The server compares it against the file as it is now and refuses the write with a 409 where the two differ, so a client holding a whole table cannot write its older rows over a change made since—by an action on a detail page, by a second tab, or by the owner editing the JSONL by hand. The comparison and the write are one request, and the server serves one request at a time, so nothing lands between them: the file compared against is the file replaced. A write that goes through answers with the version it left behind, which the next write states. A write that states no version is written whatever the file holds, which is what a repository's scripts and a client that does not read the version send.

The write is the last thing a write request does. Everything that can fail—reading the body, comparing the version, stamping the rows, deriving and validating them, reading the rows of the file they go in beside where the table has parameters, serializing them—happens first, so a failure means the file was left as it was and the same request can simply be made again. A write that landed under an answer that failed would be worse than one that never happened: the client would retry, stating the version that write moved on from, and be refused over work that had in fact gone through. A `derive` or `validate` that reads the table's own file through the context therefore reads it as it stood before the write, which is what it reads under `POST /api/<table>/derive` as well: both hooks are handed the rows to judge and see the file the rows are not yet in.

Every answer under `/api/` is sent `Cache-Control: no-store`. Each is a live read of a file, and a read of a table carries the version a later write is checked against, so an answer out of a cache would leave a client holding a version the file does not have and every write it made refused.

A validation error is `{ "line": 3, "field": "title", "message": "title is required" }`, where `line` is the row's one-based position in the set being validated and `field` is null for a whole-row check.

A failure returns `{ "error": "…" }`: 400 for an unreadable or undeserializable body, or one whose `edited` names a line it does not have, 403 and 415 for a write that does not come from a page this server served (below), and 403 for such a shutdown, 404 for a path under `/api/` that is no endpoint, 405 for a method the endpoint does not take, 409 for a write of rows read before the file changed, 413 for a body over 16 MiB, and 500 for file and serialization trouble. A 404 elsewhere is the page that was not found and answers in plain text, since nothing under `/api/` is asking.

`GET /api/views/<view>` answers a view, taking its parameters as the query string:

```json
{ "view": "on-loan", "title": "On loan",
  "params": [ { "key": "branch", "label": "Branch", "type": "select",
                "options": [{ "value": "cen", "label": "Central" }],
                "default": "cen" } ],
  "args": { "branch": "cen" },
  "note": "2 of 3 book(s) at Central are out on loan.",
  "sections": [ { "heading": "Out", "note": "Days left before they are due.",
                  "columns": [ { "field": "title", "label": "Title", "type": "string",
                                 "href": "link", "width_ch": 30 } ],
                  "rows": [ { "title": "Nine Doors", "link": "https://…" } ] } ] }
```

There is no PUT and no derive on the page itself: a view is read. A view nobody serves is a 404, and any method but GET on one is a 405. `note` is omitted where a view supplies none, as are a section's `heading` and `note`, and a parameter carries `"hidden": true` only when it has no control.

A page of sections may carry cards that sum it up, after its note, and a section may say how it is drawn and where its rows' estimates and notes are:

```json
{ "cards": [ { "title": "Spent",
               "figure": { "value": 39322.05,
                           "format": { "decimals": 2, "grouped": true, "unit": "CAD" } } } ],
  "dock_cards": true,
  "sections": [ { "heading": "Central Lending Library", "freeze": true,
                  "estimate_by": "forecast", "notes_in": "notes",
                  "columns": [ … ],
                  "rows": [ { "month": "Dec 2026", "events": 521.1, "forecast": true,
                              "notes": { "events": "Winter reading night." } } ] } ] }
```

`cards` is omitted where a view gives none, and `dock_cards`, `freeze`, `estimate_by` and `notes_in` where they are not set.

A view answers with one of three bodies. `sections` is the one above and is always present, empty where the page is one of the other two; `groups` and `detail` are present only when the view built them. A view that built two of them is a 500 naming both, since the page draws one. Cards are a summary rather than a body, so they come with sections or alone; with `groups` or `detail` they are a 500 naming both, since those pages have nowhere to draw them.

```json
{ "groups": [ { "heading": "Open",
                "cards": [ { "statuses": [{ "word": "Open", "tone": "good" }],
                             "identifier": "cen",
                             "title": "Central Lending Library",
                             "figure": { "value": 48250,
                                         "format": { "decimals": 2, "grouped": true,
                                                     "unit": "CAD" } },
                             "subtitle": "Ada Ferreira, 6 staff",
                             "rows": [{ "label": "Books here", "value": "4" }],
                             "sentence": "No opening hours are recorded.",
                             "link": { "view": "branch",
                                       "args": { "branch": "cen" } } } ] } ] }
```

A card carries only what it was given; `title` is the one field always there. A `figure` is a number and the `format` it reads by, in the shape a column's takes, and a figure that is not finite is sent with a `value` of null. `tone` is one of `good`, `warning`, `bad`, `neutral`, and `info`. A `link` names another of this app's views and the arguments to ask it with, rather than an address, because where the app is served from is the page's business.

```json
{ "detail": {
    "title": "Central Lending Library",
    "statuses": [{ "word": "Open", "tone": "good" }],
    "subtitle": "Ada Ferreira, 6 staff",
    "back": { "view": "branches" },
    "sections": [
      { "heading": "On the shelf", "column": "main", "numbered": true,
        "note": "Best rated first.",
        "rows": [ { "title": "Nine Doors", "link": "https://…",
                    "facts": ["rated 5", "2019"], "notes": ["Two copies."],
                    "buttons": [
                      { "label": "Catalogue", "type": "link", "url": "https://…" },
                      { "label": "Withdraw", "type": "disabled",
                        "reason": "Not built yet" },
                      { "label": "Lend it out", "type": "form",
                        "action": "lend-a-book",
                        "args": { "title": "Nine Doors" },
                        "fields": [ { "key": "days", "label": "Days out",
                                      "type": "number", "default": "21" } ] } ] } ] },
      { "heading": "When it is open", "column": "side",
        "collapsed_on_phone": true, "rows": [ … ] } ] } }
```

`column` is `main` or `side`; `numbered` and `collapsed_on_phone` are written only when true. A button's `type` is `link`, `form`, or `disabled`, and the rest of its keys follow from that. A form carries `"panel": true` when it opens in a side panel rather than under its row, and `heading` when that panel is headed with something other than the button's label. A field's `type` is `text`, `number`, `date`, `one-of`, or `multiline`, and a `one-of` carries `options` in the shape a select's take. A field carries `"copyable": true` when it has a Copy button beside it. A form button carries `"secondary": true` when it is drawn plain rather than gold, and `undo_message` when it is undoable, which only a form with no fields can be. `panel`, `copyable` and `secondary` are written only when true, and `heading` and `undo_message` only when given.

```json
{ "label": "Draft cover letter", "type": "form", "action": "draft-letter",
  "args": { "market": "harbourlight" }, "panel": true,
  "heading": "Cover letter for Harbourlight",
  "fields": [ { "key": "letter", "label": "Letter", "type": "multiline",
                "default": "Dear editor,\r\n\r\nPlease find attached…",
                "copyable": true } ] }
```

```json
{ "label": "Withdraw", "type": "form", "action": "withdraw-book",
  "args": { "title": "Nine Doors" }, "fields": [], "secondary": true,
  "undo_message": "Withdrew Nine Doors." }
```

`POST /api/views/<view>/actions/<name>` writes what one of those forms asks for:

```
POST /api/views/branch/actions/lend-a-book?branch=cen&title=Nine+Doors
{ "fields": { "borrower": "Ada", "days": "21", "from": "2026-09-21",
              "condition": "Good" } }

{ "confirmation": "\"Nine Doors\" is out to Ada until 2026-10-12." }
```

The arguments travel in the address, exactly as a render's do, so the server settles them against the view's parameters the same way and the action is about the same thing the page was; a form's own `args` are added to the page's, since the form was built for one row. The answers travel in the body and are all text, which is what a control on a page produces.

What is posted is checked against the page rather than taken on trust: the server renders the view with those arguments and looks for a button offering that action with exactly the arguments its own form carried. A disabled button offers nothing, and neither does a button built for another row, so neither can be posted to. That refusal is a 404, an unreadable body or a field that is not what it asked to be is a 400 naming the field, and any method but POST is a 405.

Two further rules hold for every endpoint that writes—`PUT /api/<table>`, `POST /api/<table>/derive`, and an action. The body has to be sent as `application/json`, which is a 415 otherwise; and the request has to say it came from a page this server served, which is a 403 otherwise. Together they mean a write comes from the editor's own page: a cross-origin `fetch` carrying that content type is preflighted and never arrives, and the shapes a browser sends without asking first—a form post—can neither claim that type nor hide where they came from.

Where the request came from is read from `Sec-Fetch-Site`, which has to be `same-origin`. That is the browser's own answer, worked out from the address the page was loaded at before anything in between sees the request, so it survives a proxy: the dev server serves the bundle at one address and forwards `/api` to the editor, and a request the page makes to itself is `same-origin` all the same. A browser old enough to send no `Sec-Fetch-Site` falls back to `Origin`, compared against the host the request was addressed to. A request with neither is no browser's—`curl`, the launcher's own probes, a repository's scripts—and is held to the content type alone. Neither rule is asked of a read. A body larger than 16 MiB is refused with a 413 rather than read into memory.

`GET /api/health` returns `{"status":"ok","app":"<name>"}` and `POST /api/shutdown` returns `{"status":"stopping"}` and exits. A shutdown is held to where it came from, as a write is, and is a 403 from another site's page; it is not held to the content type, since the launcher's own probe sends none. Health names the app so that a launch can tell its own server from another one on the same port. A body of `{"status":"ok"}` with no `app` is read as a table editor built before health bodies carried the name, which `stop` and `--restart` act on but a launch never adopts.

## The schema

The schema is data, not code: it carries everything the editor needs to render and validate a table. It is rebuilt on every read, so anything drawn from a sibling table—an option list, a dependent option map, a column width—is current.

```json
{
  "table": "books",
  "title": "Books",
  "sortable": true,
  "fixed_order": true,
  "fixed_rows": true,
  "muted_by": "withdrawn",
  "muted_by_derived": "stale",
  "group_by": "genre",
  "columns": [
    { "field": "title", "label": "Title", "type": "string" },
    { "field": "genre", "label": "Genre", "type": "select", "allow_empty": true,
      "options": [{ "value": "Reference" }, { "value": "Travel" }],
      "cascades_to": ["subgenre"] },
    { "field": "subgenre", "label": "Subgenre", "type": "select", "width_ch": 15,
      "options_by": { "field": "genre",
                      "options": { "Reference": [{ "value": "Natural History" }] } } },
    { "field": "copies", "label": "Copies", "type": "number", "int_only": true },
    { "field": "price", "label": "Price", "type": "number",
      "format": { "decimals": 2, "grouped": true } },
    { "field": "spent", "label": "Spent", "type": "amount", "strong": true,
      "format": { "decimals": 2, "grouped": true, "negative": "bad" } },
    { "field": "share", "label": "Share", "type": "computed", "from": "share",
      "format": { "decimals": 1, "percent": true },
      "shaded_within": ["Reference", "Travel"] },
    { "field": "lent", "label": "Lent", "type": "boolean" },
    { "field": "acquired", "label": "Acquired", "type": "date" },
    { "field": "expected", "label": "Expected", "type": "date", "allow_month": true },
    { "field": "checked", "label": "Checked", "type": "date", "read_only": true },
    { "field": "withdrawn", "label": "Withdrawn", "type": "boolean" },
    { "field": "shelved", "label": "Shelved", "type": "map",
      "key_label": "Branch", "value_label": "Count",
      "key_options": [{ "value": "hb", "label": "Harbour" }, { "value": "Central" }],
      "value_options": [{ "value": "None" }, { "value": "One" }],
      "allow_new_keys": false, "allow_new_values": false },
    { "field": "formats", "label": "Formats", "type": "list",
      "options": [{ "value": "hb", "label": "Hardback" }, { "value": "Paperback" }] },
    { "field": "keywords", "label": "Keywords", "type": "list", "allow_new_items": true },
    { "field": "shelf", "label": "Shelf", "type": "computed", "from": "shelf" },
    { "field": "inscription", "label": "Inscription", "type": "multiline" },
    { "field": "comment", "label": "Comment", "type": "text", "wide": true }
  ],
  "new_row": { "defaults": { "title": "", "genre": "" }, "carry_forward": ["genre"] },
  "datalists": { "genre-names": { "options": ["Reference", "Travel"] } }
}
```

The column types are `string`, `text`, `spaced-string`, `multiline`, `number`, `amount`, `boolean`, `select`, `computed`, `map`, `list`, and `date`.

The sentences below say what a bundle does with each. They are the contract a bundle honours, not a description of one: a repository serving a bundle of its own through `index_html` is taking these on.

* `string`, `text` and `spaced-string` are one line, and `multiline` is several, whose line breaks and spacing a bundle stores exactly as typed. A bundle never strips a line break from a stored value of these four types: a one-line cell that holds one is edited as several lines. A map entry is edited in one line and does lose a line break when it is edited.
* A `number` column stores a number rather than a string. Under `int_only`, a bundle rounds what the cell is given to a whole number and steps it by one.
* An `amount` column holds a figure that may be typed as a sum: a JSON number where what was typed reads as a plain number, and a string where it is a sum, such as `"407.04*5"`. A sum is an optional leading `=`, which is dropped, then decimal numbers, `+`, `-`, `*`, `/`, parentheses and unary minus, read with the usual precedence; spaces and commas are ignored, and the typographic minus `−` reads as `-`. Nothing else is taken: no exponent, no unary plus, no functions. A result that is not finite, such as a division by zero, is no figure, and nor is a sum with more than 100 minus signs and parentheses nested inside one another. A repository reads such a cell as an `Option<Amount>`, whose `value` works a sum out by the same grammar as the page, so a derivation and the page come to the same figure: `Column::amount("jan", "Jan")`. `amount::evaluate` is that grammar on its own. Both are built without the `server` feature.
* `format` says how the numbers of a `number`, `amount` or `computed` column read. `decimals` is how many places are always shown; `grouped` puts a comma between each group of three digits; `percent` shows a fraction as a percentage, so 0.123 reads 12.3%; `unit` is a word drawn after the number, smaller and muted; and `negative` is the tone a figure below zero is drawn in, one of the five a status takes: `Format::money().negative(Tone::Bad)`. A figure that rounds to zero is not below it. A bundle draws the tone wherever the format is honoured: a table's cells, its group headings and footer, a view's sections, and a card's figure. In an estimate row the tone is mixed with the ink, so the figure stays readable on the tint. A bundle writes every number the same way whatever the browser's language—a comma to group, a point for the decimals, a minus sign rather than a hyphen—and shows a value that is not a number as it is stored. A format changes what a cell shows and never what it stores.
* A `boolean` column stores a JSON boolean. A bundle gives the cell an unset state beside true and false, and writes unset as an absent field rather than as `false`, so a row nobody has answered is told apart from one answered no.
* A `select` carries either a fixed `options` list or an `options_by` map keyed on another column's value. An option is `{ "value": …, "label": … }`, and the label is omitted where it would repeat the value; a bundle shows the label and stores the value. Under `numeric_value`, set by `Column::numeric_value`, the value is stored as a whole number rather than a string.
* A `date` column stores a day as a `YYYY-MM-DD` string, and a bundle shows it as `02-Nov-2026` wherever it is drawn, in a box, read-only, or in a view: a two-digit day, a three-letter English month with a capital initial, and a four-digit year, whatever the reader's browser or language. The format is fixed, and it changes only what is shown: files and the wire keep ISO. A bundle edits the cell with a text box that takes `02-Nov-2026`, a one-digit day, any letter case, and a pasted ISO date, writes ISO, and reads in that format once it is left. Beside the box is a button that opens the browser's own calendar, for choosing a day without typing, or moves the focus to the box where the browser cannot open one. A cleared box writes a cleared cell. Text that is not a date, whether half typed or a day that does not exist such as `31-Feb-2026`, writes nothing: it stays in the box and is marked while the box is focused, and leaving the box puts back the date that is stored, since the box should say what the file holds. A stored value that is not a real day in that form is shown as it is and marked; an empty string is not marked, since it is what a cleared cell holds in a table whose `new_row.defaults` give the field one. A date column sorts by what it stores, and the filter finds a date by what it shows or what it stores.
* `allow_month` lets a `date` column hold a month as well, stored as a `YYYY-MM` string, for a date that is often known only to the month: `Column::date("expected", "Expected").allow_month()`. A bundle shows `2026-11` as `Nov-2026`, takes `Nov-2026` in any letter case and `2026-11`, stores `2026-11`, and does not mark it. The calendar button still picks a whole day, and opens on the current month rather than the stored one. A plain `date` column marks a month as it marks anything else that is not a day. The key is written only when true.
* `no_calendar` draws a `date` column's box with no calendar button beside it, for a date that is typed rather than picked: `Column::date("given", "Given").without_calendar()`. The box shows, takes, checks and writes a date exactly as it does with the button. The key is written only when true.
* A `computed` column is read-only and takes its value from the row's derivation by `from`.
* `read_only` draws a column's value without a control: a value the server sets—by a stamp, or an action—or one that is changed in the file rather than on the page. A bundle draws it as text at the size of the cells around it, a formatted number in the ink and right-aligned as a formatted column's figures are, and anything else in the muted tone, and writes it back exactly as it was read. A `computed` column ignores it, being read-only already.
* `strong` sets a column's figures in bold, in its rows, under its group headings and in the footer, for the column a table is read by, such as a total: `Column::computed("total", "Total", "total").strong()`. The key is written only when true.
* `shaded_within` names groups of the schema's `group_by`, and a bundle shades each row of those groups by its figure in the column: a background in the `info` tone, deeper the larger the figure beside the largest among those rows, on a square-root scale up to 30%, so a small row is still seen beside a large one. A figure at or below zero takes no shade. Rows outside the groups, the headings and the footer are not shaded, and an empty list shades no rows rather than all of them: `Column::computed("share", "Share", "share").shaded_within(["funds", "recurring"])`. A table that shades with no `group_by` is a 500 naming the table and the column on a read. `strong` and `shaded_within` are a table's; a view's sections ignore them.
* `href` names another field of the same row holding a URL, and a bundle shows the cell as a link to it. It is honoured where a cell is read rather than edited—a `computed` column of a table, and every column of a view—and ignored elsewhere, since a cell being typed into cannot also be a link. The link opens in a tab of its own, carries `rel="noopener noreferrer"`, and is followed only when it is an absolute `http:` or `https:` URL: a field holding `javascript:` or `data:`, or a relative path, is shown as text. Relative paths are not followed because the same one would mean different things at the root and behind a reverse proxy.
* A `map` column stores a key-to-value object, and a bundle renders one chip per entry, drops an entry whose value is cleared, and writes a map that empties as an absent field. Beside the common fields it carries `key_label`, `value_label`, `key_options`, `value_options`, `allow_new_keys`, `allow_new_values`, and `chip`. Both option lists take the same `{ "value", "label"? }` shape a select's do, so a key can show a title beside the code that is stored. Under `allow_new_keys` a bundle lets a key be typed that the list does not offer, and under `allow_new_values` the value is free text with `value_options`, if any, as suggestions.
* `"chip": "key"` puts the stored key on the chip rather than the key's label, for a table whose keys are short codes standing for long titles: six chips of `Code—Long Title` make a row several lines tall, and the label is in the panel either way. It is omitted when a chip shows the label, which is what it does unless a table says otherwise.

All four of the map's option and flag fields are written every time, empty lists and `false` included, because together they are what the control is made of. A select's `options` is the exception that proves it: that one is omitted when empty, because a select with no fixed options carries `options_by` instead.

A map's entries keep the order the row carried them in, with one exception no browser can help: JavaScript orders integer-like keys — `"1"`, `"12"` — numerically and ahead of every other key, whatever the file said. A table whose entry order matters must not use keys that look like array indices.

A `list` column stores an array of strings, each held once, in the order they were added. It takes `options` in the shape a select's do, so an item can show a label while its value is stored, and `allow_new_items`, under which a bundle lets an item be typed that the options do not offer, with the options as suggestions: `Column::list("formats", "Formats", formats)`, `Column::list("keywords", "Keywords", suggestions).allow_new_items()`. A bundle renders one chip per item, by its label, and a panel that adds and removes them; it trims what is typed and drops a repeat. A value that is not an array of strings is shown as it is and marked. The filter finds a list cell by what it stores or what it shows, and the column sorts by the text the cell shows. `allow_new_items` is written only when true, and `options` only when there are any.

A map cell, and a list cell, shows the first three entries and then a chip reading `+N` for however many are left, and opening it lists them all. Three is the count whatever the entries are, so a column's height is the same in every row and a table can be designed around it rather than around how long its keys happen to be. A chip too long for its own width is cut short; the panel has the whole of it.

## What `width_ch` means

`width_ch: n` means that n characters of the value fit without being cut off. A bundle adds whatever the control puts around them, so a table counts characters and nothing else:

* A text or number box adds its padding and border. Number boxes have no spinner arrows: they take two characters out of a narrow box, change the value on a stray click, and are no use in a grid that is typed into.
* A box that completes from a `datalist` adds the room a browser gives its dropdown arrow, as does a `select`, where n is about the longest option label rather than the stored value. A `date` box adds the room its calendar button takes, which is more than an arrow's, unless it is drawn without one.
* A `computed` column is sized the same way and cuts longer text short with the full value in its tooltip, since a wrapped line in a dense grid pushes every other column's row apart. So is a `read_only` column, which draws no control and so adds no room for an arrow or a calendar button.
* A formatted number, and an amount, counts as the characters its figure reads as, commas included. Its unit is outside the count, and a bundle adds room for it as it does for a select's arrow.
* A `boolean`, a `map` and a `list` ignore `width_ch`: the first is three fixed choices, and the other two are chips whose width is the bundle's business.

A text column that names no width gets 16 characters, or 40 where it is `wide`, and a `date` column gets 11, which fits a day as a bundle writes it: 30-Sep-2026. Nothing about this is a browser measuring anything: the width is arithmetic on the schema, which is why a server can compute a column's width from its data and have it mean what it says.

A table's first column, and the titles of its group headings and footer, stay put beside the row controls as the rest of the table scrolls sideways. Below 860px that column is held to under half the window, whatever its `width_ch`, so the columns scrolled under it can be read beside it: a longer value is cut short in its box, and a title with an ellipsis.

`sortable` is a view setting only: a bundle sorts what is on screen, ascending then descending then not at all, leaves a blank cell last whichever way the column is pointed, turns row dragging off while a sort is on, and writes rows in their stored order regardless. `fixed_order`, set by `Schema::fixed_order`, keeps the rows in the order the file holds them: a bundle draws no drag handles, as it draws none in a grouped table, and sorting by a column is unaffected. `fixed_rows`, set by `Schema::fixed_rows`, keeps the rows the file holds, neither more nor fewer: a bundle draws no control for adding a row, in the table or a group, and no delete button, and the cells stay as editable as their columns make them. A table with both and no row link has no row controls, only a narrow gutter before its first column. Both are page settings only, like `sortable`: a write is taken as it always is. Absent fields are omitted rather than sent as null, and `table` and `title` are stamped in by the server from the table's own `name` and `title`, so the two cannot disagree.

`muted_by` names a field, and a bundle draws every row holding `true` there muted: greyed out, and otherwise a row like any other. It is for rows a table keeps as a record of something that no longer needs attention—a market that has closed for good, a book withdrawn from the collection—so they stay in the table without competing with the rows that are live. A table sets it with `Schema::muted_by`, and it is omitted where a table sets none:

```rust
Schema::new(columns).sortable().muted_by("permanently_closed")
```

Only a JSON `true` mutes a row: an absent field, `false`, and anything that is not a boolean leave it as it is, the same way a boolean cell holding `"true"` is marked rather than read as a yes. The field need not be one of the table's columns, since a row is muted by what it holds however the value got there—an action, a script, or the JSONL edited by hand—but where it is a `boolean` column, a row can be muted and brought back from the page. Muting is a view setting only, like `sortable`: it changes nothing a write sends, where a row sorts, or whether a filter finds it.

`muted_by_derived` names a key of each row's derivation instead, for a row muted by something worked out rather than stored: a value older than the newest in the table. Only `true` mutes, as with `muted_by`, and a row is muted where either says so. It follows the derivation, so it changes when the next derive answers rather than on the keystroke. A table sets it with `Schema::muted_by_derived`:

```rust
Schema::new(columns).muted_by_derived("stale")
```

`group_by` names a field, and a bundle draws the rows in groups by what they hold there, under the headings the table's overview gives and in its order (see Overviews). A group can have no rows, so that one can be added to it, and each group has a control of its own for adding a row, which starts the row in that group: after the group's last row in the file, with `carry_forward` taken from the group's rows and the focus in the first of its cells that can be typed into. Rows holding a value no group has are drawn all the same, in a group of their own after the others, headed with the value. The field need not be one of the table's columns, since the heading says what it is. A grouped table's rows are not dragged: a row belongs to its group. Sorting orders the rows within each group, and the filter finds a row by its group's heading as well as by its own cells. A table sets it with `Schema::group_by`:

```rust
Schema::new(columns).group_by("branch")
```

A row added to a group holds the group's key as the group's other rows hold it, so a group of rows holding the number 1994 adds another holding 1994, and a group with no rows adds one holding the key as text. Setting the field is not an edit, so a new row is not stamped until something is typed into it.

`notes_in` names the field holding each row's cell notes: an object keyed by the field of the column a note is on, whose values are the notes' text. A column takes notes where it says `"notes": true`, and a column saying `"in_note_of": "<field>"` is drawn inside that column's note rather than in the grid, which is how a row keeps a value that belongs with a cell rather than in a column of its own. The field is named rather than fixed, since a table may already keep a note of another shape under `notes`. A table sets them with `Schema::notes_in`, `Column::with_notes` and `Column::in_note_of`, and its row type holds the notes as `Option<BTreeMap<String, String>>`:

```rust
Schema::new([
    Column::string("item", "Item").with_notes(),
    Column::select("supplier", "Supplier", suppliers).in_note_of("item"),
    Column::boolean("gift", "Gift").in_note_of("item"),
    Column::amount("cost", "Cost").with_notes(),
])
.notes_in("notes")
```

Reading a table is a 500 naming the table and the column where a column takes notes, or is in a note, with no `notes_in`; where a column is in the note of one that takes no notes, or of no column; and where it is in the note of a column that is itself in a note.

`cells_from` names a key of each row's derivation holding what the derivation says about the row's cells, keyed by column field: a tone, that the cell cannot be edited, a figure to show while the cell is blank, a figure worked out for the cell, and a note. `CellSettings` builds each, and writes only what it was given. They follow the derivation, so a cell changes when the next derive answers, and a key naming no column is ignored. A table sets it with `Schema::cells_from`:

```rust
Schema::new(columns).cells_from("cells")

// in derive, per row
json!({ "cells": {
    "jul": CellSettings::new().tone(Tone::Bad),
    "jan": CellSettings::new().read_only(),
    "nov": CellSettings::new().figure(3180.5).note("From the till rolls"),
    "dec": CellSettings::new().underlay(137.62).note("Projected, average") } })
```

```json
"cells": { "jul": { "tone": "bad" }, "jan": { "read_only": true },
           "nov": { "figure": 3180.5, "note": "From the till rolls" },
           "dec": { "underlay": 137.62, "note": "Projected, average" } }
```

`new_row` says what the editor adds: the fields in `defaults`, then each field named in `carry_forward` taken from the last row that has a value for it, so a run of rows sharing a genre is typed once. `datalists` are the completion lists columns draw on: `{ "options": [ … ] }` is a list the server computed, and `{ "from_rows": { "fields": [ … ], "separator": " " } }` is built from the rows on screen by trimming each named field, dropping the row when the first is blank, joining the rest, then deduping and sorting. A datalist belongs to its table: two tables on one page that name one alike each complete from their own. A `speak` column gets a button that fetches its URL with the cell's URL-encoded value in place of `{value}` and plays what comes back, so the service it names has to answer with audio a browser can play. A `localStorage` entry under `storage_key` replaces that URL's origin — scheme, host and port together — so the same bundle can be pointed at a service somewhere else without being rebuilt.

`link` is present where each row of the table opens a page of one of the app's views, asked about that row:

```json
"link": { "view": "story", "args": { "codename": "codename" } }
```

Each key of `args` is a parameter of the view, and its value is the field of the row that answers it, which has to be one of the table's columns: a link reading a field no column has would find nothing on any row, so reading such a table is a 500 naming the table, the view and the field. A table declares it through `TableLogic::link` rather than in its schema, because it does not depend on the data and so can be checked when the `Server` is built: a link naming a view the app does not serve, or a parameter that view does not declare, panics there, as a table's reserved name does. A view is asked for its parameters without its data to hand, as it is for the check on reserved parameter keys, so one that cannot name them without its files goes unchecked.

```rust
fn link(&self) -> Option<RowLink> {
    Some(RowLink::new("story").arg("codename", "codename"))
}
```

## What a write sends

A PUT sends every field of every row the server sent, including fields no column names, so a table whose rows hold more than the editor shows round trips unchanged.

A cleared cell is written as an absent field, not as an empty string, so clearing a cell leaves the stored JSONL as though the field had never been filled in. The exception is a field the schema's `new_row.defaults` gives an empty string: that is the server saying a row of this table always carries the field, and a row type with a plain `String` there could not read an absent one back. Such a field is cleared to `""` instead. The same rule clears the dependants of a `cascades_to` column when its value changes. A `list` that empties is likewise written as an absent field, unless `new_row.defaults` gives the field an empty array, when it is written as one.

A cell of a `string` or `text` column counts as cleared when nothing but whitespace is left in it. A `spaced-string` or `multiline` cell counts as cleared only when it is empty, and is stored exactly as typed, because spacing is what those types are for.

A browser hands back every line break typed into a box of several lines as `\n`, whatever the box was given. The file format itself keeps whatever a string holds—`\r\n` is escaped inside the JSON like any other character and read back unchanged—so what changes a stored `\r\n` is an edit of that cell. A value whose every line break is `\r\n` when its cell is focused is written back with `\r\n` for as long as the cell is being edited, even through a moment with no line breaks at all, so an edit does not rewrite every line ending in it. A value with a lone `\r`, or with `\r\n` and `\n` mixed, has no one convention to keep, and an edit of it writes `\n` throughout. A cell that is not edited is written exactly as it was read.

A map entry the edit did not touch is written back exactly as it was read, so a value the editor shows as text but the file stores as a number stays a number. An entry that is edited follows the map it is in: where the entry's own previous value was a number, or, for a new entry, every other value is, what is typed is stored as a number when it reads as one.

## Stamps

Some fields are set by an edit rather than typed: the day a value was last checked, the rate it was converted at. `TableLogic::stamp` sets them. It is handed the rows, which fields of which rows the reader typed into, and whether the rows are about to be written or only shown, and it changes the rows in place:

```rust
fn stamp(&self, rows: &mut [Reading], edits: &Edits, _stamping: Stamping, _ctx: &Context)
    -> Result<Option<String>, ApiError>
{
    for i in edits.rows_touching(&["value"]) {
        rows[i].checked = Some(today());
    }
    Ok(None)
}
```

A page tells the server what was typed with every derive and every write: `edited` lists, by line, the fields of each row the reader typed into since the row was last written. Typing counts even where what was typed is what the cell held, a value typed over itself in one keystroke included, since retyping a figure is how a reader says it still stands, and every edit is followed by a derive that lists it. A keystroke that leaves its box reading as it did—a value typed over itself, or a key an empty number box does not take, such as a lone "-"—marks the field and writes nothing into the cell, so it cannot turn an absent field into a cleared one. Whether a write follows is decided by the rows, as it always is. Where the preview stamped the row, the rows now differ from what was last written, and the page writes them, listing the edit so that the write stamps it too. Where it did not—a table with no stamp, or a row the stamp leaves as it was—the rows are what the file holds, and nothing is written. A field the server stamped is not an edit, and nor is a row added, moved, deleted, or put back. A body that lists no edits is not stamped, so a script writing the file stamps what it changes itself. A line the body does not have is a 400.

`Edits` names each row by its zero-based index into the rows `stamp` is handed. `touched` asks after one field of one row, `rows_touching` gives the rows where any of some fields was typed into, in row order, and `Edits::new().with(…)` builds the edits a repository's own tests ask a stamp about.

A derive stamps with `Stamping::Preview` and a write with `Stamping::Write`, so the page can show a stamp as it is typed while the value that is stored is decided when it is stored: a preview should be quick and ask nothing of the network, and a write may do either. Each row the stamp changed comes back in `stamped`, whole, under its line. The server finds them by comparing each row's JSON before and after the stamp, so a stamp that sets a field to what it already held reports nothing. The derivation and the validation are of the stamped rows, and a write writes them. A write refused because the file changed is refused before it is stamped, so a stamp that fetches something is not asked to for a write that will not happen, and a stamp that fails is a 500 with nothing written.

The page takes a preview's stamps into the rows on screen when the derive answers, together with the derivation worked out from them, and they read like any other value. It takes a write's field by field, and only where the reader has not changed that field since the write was sent, so a stamp never lands on something being typed; the rows as stamped are then what the page counts as written, so taking the stamp in does not write again.

`stamp` may return a sentence, which a write's answer carries in its `notice`, before whatever `after_write` has to say (see Hooks). It is for a stamp that is not what it should be—a rate that could not be fetched, taken from the file instead. A preview's sentence is not shown.

## Overviews

A table can say things about its rows taken together: headings for its groups, a footer, and cards and small tables above it. `TableLogic::overview` builds them from the rows a read, a derive or a write is about, so they are rebuilt with every derive and their figures follow what is typed:

```rust
fn overview(&self, rows: &[Book], ctx: &Context) -> Result<Overview, ApiError> {
    Ok(Overview::new()
        .groups(genres(ctx)?.iter().map(|g| {
            RowGroup::new(&g.code, &g.name).value("copies", copies_in(rows, &g.code))
        }))
        .footer(Footer::new("All copies").value("copies", copies_in_all(rows))))
}
```

```json
"overview": {
  "groups": [ { "key": "ref", "title": "Reference", "facts": ["ref"],
                "values": { "copies": 12 } },
              { "key": "trv", "title": "Travel", "facts": ["trv", "closed"],
                "note": "on order", "values": { "copies": 0 } } ],
  "footer": { "title": "All copies", "values": { "copies": 12 } } }
```

A group's key is what its rows hold in the `group_by` field. Its heading is a title, facts drawn after it, a note at its end, and values, each drawn under the column its field names and read the way that column reads, so a formatted column's subtotal is formatted as its cells are. The title takes the first column and every column after it up to the first that has a value, so a value under the first column is not drawn. A footer is a title and values in the same shape, pinned to the foot of the table so it stays in view while the rows scroll, and drawn under the last row where the rows end first; a table with a footer and no groups has its control for adding a row as the last row of the body, so that the footer is the one thing pinned. A corner of the header or the footer rounds only where it sits at a corner of the box the table is drawn in, so it is square where the table stops short of the box or the rows pass under it. The parts an overview leaves out are left out of its JSON, and an overview that says nothing is not sent, so a table that implements none has no `overview` key in any answer.

Two groups with one key is a 500 naming the table and the key, on a read, a derive and a write alike. A value under a field no column has is a 500 naming the table and the field on a read, which is what builds the schema the field is checked against; a derive and a write build none, and a value that got past the read is simply not drawn.

An overview's cards and sections are drawn above the table: the cards in one row, the sections in a row beneath them, and the table under both. A card is the card a view draws, and `Card::figure` gives it a number to be about, drawn large under its title and read by a `Format`. A section is a view's section, with its heading and its note where it has them; a summary's sections usually go without, since their first column's header says what each breaks down:

```rust
Ok(Overview::new()
    .card(Card::new("Copies").figure(copies_in_all(rows) as f64, Format::fixed(0)))
    .section(Section::new(columns).rows(copies_by_genre(rows))?))
```

```json
"overview": {
  "cards": [ { "title": "Copies",
               "figure": { "value": 12, "format": { "decimals": 0 } } } ],
  "sections": [ { "columns": [ … ], "rows": [ … ] } ] }
```

`Overview::new_section_row` begins a second row of sections beneath the first, so the next section given is drawn under those already given rather than beside them, and the overview sends `"section_rows"` with the index of each section that begins a row. An overview that begins none draws its sections in one row and sends no `section_rows`.

The rows are as wide as the widest of them and no wider than the page. The cards share one width and one height, set by the one that needs most, and the sections of a row share its width equally in the same way, set apart as the cards are, so two sections line up with two cards and a row of one section is as wide as the block. The table takes whatever width the block has beyond its columns' own through its `wide` columns, or its first column where none is wide. Below 860px each row stacks at the page's width, and a section is drawn as a table at every width rather than as the cards a view's section becomes on a phone. The summary and the table scroll together, with the table's header held at the top and its footer at the foot, unless the table is wider than the page, when its box scrolls on its own, both ways, with its header and footer held in it, and is short enough that its sideways scrollbar is in view without scrolling the page: no taller than the window leaves below it, or half the window under a tall summary. A card's link leaves the table the way a row's does, once what was typed has been written. Without cards or sections, the table's box scrolls on its own, as it does for a table with no overview.

`Overview::dock_cards` puts the cards in a band along the foot of the window instead, where they stay in view however far the rows are scrolled, and sends `"dock_cards": true`. The band is drawn as a view's docked cards are (see What the browser does with a view), and the table and its sections are drawn as though the overview had no cards.

## Table parameters

A table can be asked a question, as a view is: which year a budget shows, say. `TableLogic::params` declares the controls, which are a view's `Param`, and `TableLogic::shows` says which rows of the file the page holds under the arguments they settle to:

```rust
fn params(&self, ctx: &Context) -> Result<Vec<Param>, ApiError> {
    Ok(vec![Param::select("year", "Year", years_in(ctx)?).default("2026")])
}

fn shows(&self, row: &Line, ctx: &Context) -> bool {
    ctx.args().get("year") == Some(row.year.to_string().as_str())
}
```

```json
"params": [ { "key": "year", "label": "Year", "type": "select",
              "options": [{ "value": "2026" }, { "value": "2025" }],
              "default": "2026" } ],
"args": { "year": "2025" }
```

The arguments travel on the `Context` rather than as an argument to each hook: `ctx.args()` is what the request's query string settled to, and `schema`, `validate`, `derive`, `stamp`, `overview` and `siblings` all read it, so a schema can give a new row the year on screen through `new_row`. The query string is settled as a view's is: a declared parameter the address left out takes its default, an answer a select does not offer falls back to the default, an empty answer stays empty, and keys no parameter declares are kept. `params` is rebuilt on every read, write and derive, and while it is being asked `ctx.args()` holds what the address carried, not yet settled, so one parameter's options can follow another's answer. Outside a table's request, `ctx.args()` is empty: a view is handed its own arguments, and the page being opened is about no table. `Context::with_args` and `ViewArgs::new().with(key, value)` build the arguments a repository's own tests ask a table's hooks with.

A read sends the rows `shows` keeps, in file order, and they are the rows `derive`, `validate`, `overview` and `stamp` are handed, so an error's `line` counts within them. A write to a table with parameters checks the version against the whole file, then reads the file and keeps every row of the file `shows` rejects, in its place, and puts the rows it was sent where the first row `shows` keeps was, or at the end of the file where it keeps none. A row sent is written whether or not `shows` would keep it, and the whole file goes through `serialize`, which may order it as it likes. The version is the whole file's, so a write from one year's page is refused after a change to any row of the file, another year's included.

A parameter may not be keyed `view` or `table`, which are how an address says which page it is on, and building a `Server` over a table that declares one panics. A table that declares no parameters sends neither key, and, unless it is below another table, a write to it replaces the whole file with the rows it was sent without reading the file first, so a file that no longer parses can still be written over. Its `shows` is not consulted on such a write. A type implementing both `TableLogic` and `ViewLogic` has two methods called `params`, and calls either by naming its trait.

## Several tables on one page

A table can have others drawn beneath it on its page, as a budget has its extra contributions and its limits. `TableLogic::below` names them, in order, and `Below::titled` heads one with its title; without it the table is drawn with no heading, its column headers saying what it is:

```rust
fn below(&self) -> Vec<Below> {
    vec![Below::table("donations").titled(), Below::table("allocations")]
}
```

A table named below another is still a table: its own route, file, version, overview and hooks, and its own page when opened by address. It would normally have `in_switcher` false. Building a `Server` panics where a name is not a table the app serves, is the table itself, is named twice, is below two tables, or itself has tables below it.

The page's arguments are the first table's. A table below is asked its page's parameters before its own, wherever it is read: on the first table's page, and on its own, where its read offers them, so its own page opens on the same default year. A write to a table below another puts the rows it was sent among the rows of its file its `shows` rejects, as a write to a table with parameters does, since it shows what its page is asked about without parameters of its own.

A derive or a write may carry the other tables' rows as they are on screen, `alongside`. For each, the server puts the rows into that table's file by its `shows`, as a write would, and has the `Context` answer reads of that file with the result for the rest of the request: `ctx.read`, `ctx.read_optional`, `ctx.rows` and `ctx.optional_rows` see it, and `ctx.version` and `ctx.write` do not. Nothing is written. A consumer's code is unchanged by it: a first table whose `overview` reads a lower table's file through the context sees what is typed there, and a lower table whose `derive` reads the first table's sees the rows above it. `Table::overlay` does the merge, a defaulted method on the object-safe trait that the blanket implementation fills in, so a repository's wrapper around a table still compiles; the default refuses.

## What the editor does with the table

* Editing saves. There is no save button: a change is written a moment after it is made, and the page says when it last was.
* A save's answer may carry a notice, which is shown beside the time of the save, in the warning tone, and read out as it arrives. It stays until the next save answers, with a notice of its own or none, and goes when a save fails or the table is read again.
* One write is in flight at a time. A write states the version the file had when its rows were read, and the version it leaves behind is what the next write states, so two at once would state the same version and the server would refuse the second—a page refusing its own work and reporting it as somebody else's change. Edits made while a write is in flight are written by the one after it, which sends what is on screen by then rather than what was typed when it was asked for, so a burst of typing during one slow write is one write after it rather than one write per keystroke.
* A save that fails is a banner that stays, naming what the server said, with the edits still on screen. It is retried on a lengthening timer as well as on the next edit, so a server that was restarted underneath the page catches up on its own. Closing the page while anything is unwritten asks first, and switching tables waits for the write before it navigates.
* A save the server refuses because the table changed on disk stops the saving rather than retrying it: the rows on screen came from a version of the file that is gone, and writing them again would put them over whatever changed it. The banner says that is what happened and offers to read the table again, which throws away what has been typed since. Nothing is merged, and nothing is written behind the reader's back. Switching tables is not held up, since waiting cannot make that write go through, and leaving the page still asks first.
* Opening a table reads it from the server rather than from the browser's cache, so the rows the editor holds, and the version it saves against, are the file as it is.
* A table whose file changes on disk—a pull, an action, a second tab, the file edited by hand—is read again on its own. While the page can be seen, it asks each of its tables' versions every five seconds, and again whenever the tab is shown or the window is focused, and where any has moved it reads every table on the page again, keeping the filter, the sort and the parameters. It does so only where that takes nothing from the reader: not while any table has rows not yet written, a save in flight, failing or refused, or a deleted row on offer to be brought back, and not while the focus is in a table or in a panel one of its cells opened. Those skip the poll rather than warn, and the question is asked again before each table takes what was read, so typing that starts while the read is on its way keeps the rows it is typed into. Where the file did change under unwritten work, the next save is refused as any such save is. The page's own writes are not changes: a write answers with the version it left behind, and a poll that a write lands during says nothing about that table.
* A table with tables below it draws them beneath its own rows, in order, each headed with its title where it asks to be. Each is as wide as its content, no wider than the page, and scrolls sideways in its own box where it is wider. The first table, its summary and the tables below scroll together, the first table's header held at the top while its rows pass and its footer at the foot until its last row passes. A table below has its own cards and sections, drawn above it; the first table's are the page's, docked ones included. The filter box and the record count are the first table's, and so are the parameters, which every table on the page is read, derived and written with.
* Each table on a page keeps its own rows, version, writes, refusal and undo, and its own banner when a save fails or is refused, naming the table where it is below another. A refusal stops that table's saving and no other's. The save badge speaks for the page: saving while any table is, and otherwise the time the last of them saved. Leaving the page, or asking it about another year, writes every table first.
* An edit in any table, after the usual pause, derives every table on the page, each with the others' rows `alongside`, so a figure worked out from another table's rows follows typing in either. A write sends them too, so its answer is current.
* A table's parameters are drawn in its toolbar after the filter box, each label beside its control, as a view's are drawn above its page. Their answers go into the address after the table's name, `?table=purchases&year=2025`, by the rules a view's follow: a cleared parameter is kept as an empty key, one change is one entry in the history, Back and Forward ask the previous question and the next one again, and an address naming an answer the table settled otherwise is corrected in place. Changing a parameter first writes what is pending, under the arguments its rows were read with, and only then reads the table under the new ones; a write that fails keeps the page where it is, as it keeps the reader on a table rather than switching away, and where Back or Forward asked, the address is put back to the question the rows on screen answer. Until the new rows arrive, those on screen are dimmed and take no typing. Every write and derive carries the arguments its rows were read under. A detail page's way back to a table carries none, and opens it on its defaults.
* Deleting a row offers an undo rather than asking first. The row comes back where it was, with everything it held, and because editing saves, the restoration saves too. The offer lasts about ten seconds or until the next edit.
* A cell holding something that is not what its column describes — a number column holding `"1994"`, a boolean holding `"true"`, a null — shows that value, marked, rather than appearing empty. Editing another cell of the row leaves it exactly as it was.
* A number cell with a `format` shows the formatted number until it is focused, and then the number as it is stored, without commas and all of it selected, so a new figure is typed straight over the old. What is typed may carry commas, and a percentage is typed as a percentage and stored as the fraction. Text that reads as no number writes nothing: the cell is marked until it reads as one or is left, when it shows the stored number again. A formatted column's figures are right-aligned, a computed one's included.
* A cell that can be typed into rests in a faint well, so it stands apart from a figure worked out from the others, which sits bare on the page. A `read_only` or `computed` cell has no well.
* Esc in a cell that is typed into—a box of one line or of several—abandons the edit: the row goes back to what it was when the cell was entered, and the cell is left. What was typed is not counted as typed into, so an abandoned edit is not stamped, and a stamp a preview showed while it was typed goes with it. Where nothing has been written since the cell was entered, nothing is; where a save already took what was typed, putting it back is saved in turn. A select, a boolean and a map commit on a choice and are left alone, and a map's panel shuts on Esc.
* Tab in a cell goes to the next cell to the right that can be edited, and on to the first of the next row from the last of a row; Shift+Tab goes back. Enter goes to the next cell below in the same column, and Shift+Enter to the one above, from a box of one line or a select; in a box of several lines Enter breaks the line, and on a button it presses it. Both pass over cells that cannot be edited and over each row's controls, so neither lands on a row's delete button. Tab past either end of the grid leaves it as the browser would; Enter past either end stays put. A box arrived at has its text selected, so what is typed replaces it.
* An amount cell shows its figure until it is focused, formatted by the column's `format` and right-aligned as a formatted number's is, with a dotted line under a figure worked out from a sum, so a sum is told apart from a figure typed. An empty amount cell's well is fainter than a filled one's, so a sparse grid reads by its figures. Focused, the cell shows what is stored—a number without commas, or the sum as it is stored—all of it selected, in a box that widens rightward over the cells after it to fit what is typed, and to at least 18 characters whatever the column's `width_ch`. What is typed is stored as a number where it reads as a plain number, commas allowed, as its trimmed text without any leading `=` where it is a sum, and as a cleared cell where it is cleared. Text that is neither, such as a half-typed `407.04*`, writes nothing: the cell is marked until it reads as one or is left, when it shows the stored value again. A stored value that is neither a number nor a string that works out is shown as it is and marked. An amount column sorts by figure, and the filter finds a cell by the figure it shows or the text it stores.
* A cell of several lines is one line tall until it is focused, like every other cell, and shows the first line with a count of the lines after it. Focused, it opens over the rows beneath it, or over those above it where its text does not fit beneath and there is more room above, rather than pushing those rows aside under the pointer. It is as tall as its text up to about a dozen lines and the room on its side of the table, and scrolls beyond that, so the whole box is on screen. Enter is a line break, and Tab leaves it as it leaves any other cell; like every other cell, it is saved as it is typed.
* A cell of a one-line column holding a line break—typed into the JSONL by hand, or written by a script—is edited as several lines, and marked, since a one-line box would strip the break on the first keystroke and the save would write that. It stays a box of several lines until it is left, even if the last break is taken out.
* A cell's settings from its derivation are drawn as they say. A tone on a cell that takes input draws its border and its figure in the tone, the figure bold, focused or not; on a cell that does not, its text. A cell `read_only` by its derivation is drawn as a `read_only` column's is, whatever its column, and written back as it was read. An underlay, on an `amount` or `number` cell, is shown formatted by the column while what the cell holds on screen is blank, in the estimate look: the info tone mixed into the well, and italics. It is judged against what is on screen rather than the last derive, so it goes on the first keystroke and comes back when the cell is cleared, and a focused cell's box is empty. The page counts an underlay in nothing; the totals are the derivation's. A figure, on an `amount` or `number` cell, is what the derivation works out for the cell rather than an estimate of what will be typed: it is shown in place of whatever the cell holds, formatted by the column and drawn plain, as a stored figure in a read-only cell is, and the cell is read-only and written back as it was read. A figure is shown in place of any underlay on the same cell, and like an underlay is counted in nothing. A row every one of whose cells is read-only, by its column or its derivation, whether by `read_only` or by a figure, has no delete button and no drag handle, since there is nothing in it to edit; it can still be deleted by editing the file.
* A cell whose note has text has a mark in its corner, in the accent, and so has a cell whose derivation gives it a note, unless the cell is showing an underlay, whose tint is mark enough. A value drawn in the note from another column marks nothing on its own. With a mouse, the note shows while the pointer is over the cell: the derivation's note, then each value drawn in it by its label—an option's label for a select, the column's label for a boolean that is true—then the text, its line breaks kept. A right-click on the cell, or Shift+F2 in it, opens the note for editing: each column drawn in it as its control, a select as a select and a boolean as a checkbox, then a box for the text. A checkbox writes `true` when ticked and removes the field when not, so it has two states rather than a boolean cell's three. Edits are written as they are typed, as any edit is, with the notes field and each of those columns counted as typed into. An emptied note removes its key, and a notes object left empty removes the field. Esc or a press outside shuts the note and the focus goes back to the cell; Esc in the note goes no further, so it never abandons the edit of the cell beneath it. On a phone, a tap on a marked cell opens its note, a second tap goes to the cell, and a long press opens the note of an unmarked one. A cell that cannot be edited can still have its note edited. A new row starts with no notes, and the filter does not search them.
* Dragging a row onto another puts it where that row was, the same rule in both directions. Sorting or filtering turns dragging off, since a view that is not the stored order has no order to rearrange.
* Adding a row while a filter is on clears the filter, so the new row cannot be added somewhere invisible.
* A row the schema's `muted_by` marks is drawn with its text in the theme's muted tone, its map chips included. Its cells are edited exactly as any other row's, and a field being typed into is drawn in the ink, since what is typed is what is being read. A cell holding something its column does not describe is still marked, and a row with validation errors still shows them. The row follows what is on screen rather than what was last written, so setting its cell to anything but true brings it back at once, and setting it to true mutes it at once, before the write. A row `muted_by_derived` marks is drawn the same way and follows its derivation instead, so it changes when the derive answers. It keeps its place in a sort and in a filter, since a row that moved when it was muted would move out from under the reader.
* A table with a `link` puts a link at the start of each row, after the row's drag handle and delete button and set apart from the second, to the view's page about that row: the view's address with each argument taken from the row, plus `table=<this table>`. A screen reader names it by the values it carries, since those are what a reader knows the row by. It is a real address, so a middle click or a held modifier opens it in a tab and it can be copied. A plain click leaves the way the switcher does: once what was typed has been written, and not at all while a save is failing, in which case the click writes nothing either, so clicking again does not push the next retry further off. A row where any of the fields the link reads is empty, or holds something other than text, a number, or a boolean, has no link, since the page would be about nothing. Nor does a row whose linked fields hold an edit not yet written, since the page reads the file: a new or renamed row gets its link once the write lands.
* The page is served from a repository's own machine and asks nothing of the network: no fonts, no analytics, nothing from a CDN. A build that introduced such a request fails the test that reads the built page.

## Views

A table is where the typing happens. A view is where the reading happens: a page the server computes and the browser renders, answering a question the tables can only be read to answer. A view of rows reuses the column schema, so the browser renders it with what it already knows and learns nothing about what a row means.

A repository implements `ViewLogic` once per view:

```rust
impl ViewLogic for OnLoan {
    fn name(&self) -> &'static str { "on-loan" }
    fn title(&self) -> &'static str { "On loan" }

    fn params(&self, ctx: &Context, asked: &ViewArgs) -> Result<Vec<Param>, ApiError> {
        Ok(vec![Param::select("branch", "Branch", options).default("cen")])
    }

    fn render(&self, args: &ViewArgs, ctx: &Context) -> Result<ViewData, ApiError> {
        Ok(ViewData::new()
            .note("2 of 3 book(s) at Central are out on loan.")
            .section(Section::new(columns).heading("Out").rows(rows)?))
    }
}
```

`App::views` lists them, and the top bar offers them before the tables unless `App::switcher` orders it otherwise. `App::front` says what a bare address opens: `Front::View(name)`, `Front::Table(name)`, or `Front::FirstTable`, which is what an app that says nothing gets. A view whose `in_switcher` is false is served, linked to, opened by name from the command line and titled by the shell exactly as any other, and the top bar simply does not offer it—which is what a page about one thing, reached from the card that says which one, wants: an entry for it would open whichever one its parameters happen to default to. Both have defaults, so an app of tables alone implements neither. A view's name may not be one of the reserved names, may not be a table's, and may not be another view's; a name may hold only letters, digits, `-`, `_`, `.` and `~`, since it is a path segment and anything else would have to be escaped to be linked to; a parameter may not be keyed `view` or `table`, which are how an address says which page it is on; and a front page must name something the app serves. Building a `Server` over any of those panics, as it does for a table's name or file.

A table can stay out of the top bar the same way, with `TableLogic::in_switcher`; its page is then headed with its title, since nothing in the top bar says which page it is. A top bar with nothing to offer draws no switcher at all, which leaves the app's name and the theme button.

`App::links` puts links in the top bar beside the pages: to a document another program opens, say, or to another site. A link is built as `Link::new(name, title, url)`, where the title is the label the top bar draws and the name is what `App::switcher` places it by. The name follows a view's rules: it may not be a reserved name, may hold only letters, digits, `-`, `_`, `.` and `~`, and may not be a table's, a view's, or another link's. The address may take any scheme, including one that opens another program, such as `ms-excel:ofe|u|https://…/Accounts.xlsx` for a workbook in Excel, but not `javascript:`, `data:` or `vbscript:`, which would run in the page rather than lead away from it; the scheme is read as a browser reads it, ignoring case, leading spaces, and tabs and line breaks anywhere. Building a `Server` over any of those panics. The browser follows the link, so a server running as a service launches nothing. The default is no links.

```rust
fn links(&self) -> Vec<Link> {
    vec![Link::new("catalogue", "Catalogue", "https://openlibrary.org/")]
}
```

The top bar draws a link as it draws a page's entry, as a real address, but never as the page the reader is on. A middle click or a held modifier opens it in a tab. A plain click follows it the way the switcher leaves a table: once what was typed has been written and any undoable action waiting has been sent, and not at all while a save is failing. A link to another program leaves the page where it is, so the program opens the files as written and the reader comes back to the page as they left it.

`App::switcher` orders the top bar, for an app that wants a table before a view, or its pages by subject rather than by kind:

```rust
fn switcher(&self) -> Vec<&'static str> {
    vec!["books", "on-loan"]
}
```

It names the pages and links offered, views, tables and links alike, in the order they are offered. Its default is the views and then the tables, each in the order `App::views` and `App::tables` give them and only where `in_switcher` leaves them in, and then the links, in the order `App::links` gives them. `in_switcher` still says which pages are offered, and the switcher says only where, so an app ordering them names each of those pages and each link once and nothing else. Building a `Server` panics on a name the app does not serve, on a name given twice, on a page whose `in_switcher` keeps it out, and on a page whose `in_switcher` keeps it in, or a link, that the switcher leaves out: a page added without a place in the order is caught there, rather than put somewhere nobody chose. `Front::FirstTable` is the first of `App::tables`, wherever the switcher puts it.

`params` and `render` both run on every request, against one `Context`, so a view reading three tables reads each of them once however many of its parts consult them. Parameters are rebuilt each time for the same reason a schema is: a select of the branches is filled from the branches there are now.

`params` is told what the address asked before anything is resolved, so one parameter's options can follow another's answer: a select of subgenres offers the ones belonging to the genre that was chosen. What it is told is the raw query string, since resolving it is what it is being consulted for.

What a view was asked for is `ViewArgs`: the address's query string, with a declared parameter the address left out filled in from its default. Everything the address carried is kept, including keys no parameter names, so a view may read more than it declares.

A select's answer has to be one of the options it offered. One that is not falls back to the default, so a stale link or a hand-edited address gets an answer the page can show rather than a question the controls cannot represent. Where the parameter has no default, the answer is left as it was. A select with no fixed options—one whose options are computed and came back empty—takes whatever it is given. An empty answer is kept as an empty answer: a parameter the reader cleared means all of them, and is not the same as a parameter never asked about.

`Section::rows` takes anything that serialises, so a view hands over its own row type rather than building `serde_json::Value` by hand. A row that cannot be serialised is an error naming the section it was going into.

Sections carry their own columns, so two sections can differ: one listing what is overdue wants a column of how late, and one listing what is merely out does not. Sections that should line up are given the same columns. A view's `number`, `amount` and `computed` columns take a `format` as a table's do.

A page of sections can be summed up in cards, which are the cards a table's overview draws above it. `ViewData::card` and `ViewData::cards` give them, and `ViewData::dock_cards` docks them at the foot of the window rather than drawing them above the sections:

```rust
Ok(ViewData::new()
    .card(Card::new("Spent").figure(spent, Format::money().unit("CAD")))
    .dock_cards()
    .section(Section::new(columns)
        .heading("Central Lending Library")
        .freeze()
        .estimate_by("forecast")
        .notes_in("notes")
        .rows(months)?))
```

Three things on `Section` are for a section of figures read across, as a year of pay or of spending is. `Section::freeze` draws it as a table at every width, with its heading and header row held at the top of the page while it passes and its first column held at the left as its rows scroll sideways; it is one flag because the three are only wanted together, and the name is Excel's. `Section::estimate_by` names a field, and a row holding `true` there is an estimate, drawn tinted and in italics, so a forecast month reads apart from a recorded one; as with `muted_by`, the field need not be a column. `Section::notes_in` names the field holding each row's notes: an object keyed by the field of the column a note is on, whose values are the notes' text. A section's notes are read rather than edited. All three apply to a section in a table's overview as well.

A view does not edit, autosave, undo, drag, sort, or filter. Nothing in the editor's write machinery is reached; the one thing a view writes is an action, below.

### Cards and detail pages

A view answers with one of three bodies, and `ViewData` is what says which: `section` for a table of rows, `group` for a grid of cards, `detail` for one thing in full. Building two of them is a 500 naming both, because the page draws one.

A card says how one thing stands rather than what the values of its fields are, which is what a grid of columns cannot do:

```rust
ViewData::new().group(CardGroup::new("Open").cards(branches.iter().map(|branch| {
    Card::new(branch.name.as_str())
        .status(Status::new("Open", Tone::Good))
        .identifier(branch.code.as_str())
        .figure(branch.budget, Format::money().unit("CAD"))
        .subtitle("Ada Ferreira, 6 staff")
        .row("Books here", 4)
        .sentence("No opening hours are recorded.")
        .link(ViewLink::new("branch").arg("branch", &branch.code))
})))
```

A card carries a title and whatever else it is given: any number of statuses, since a thing can stand two ways at once; an identifier, the short name it is filed under; a figure, the number the card is about, which `Card::figure` takes with the `Format` it reads by and which is drawn large under the title, empty where the number is not finite; a subtitle; label-and-value rows, whose values are anything that prints; a sentence for what a label and a value cannot say; and a link to another of this app's views, asked a particular question. A group of no cards is dropped rather than drawn, so a view can name every group it knows about and let the data decide which of them the page has.

`Status` is a word and a `Tone`, and the tones are `Good`, `Warning`, `Bad`, `Neutral`, and `Info` and nothing else. A repository never names a colour: the two themes use different ones, and they are chosen for contrast against the page and against a card, which is a decision to make once rather than per consumer.

A detail page is a header and sections in two columns:

```rust
ViewData::new().detail(
    Detail::new("Central Lending Library")
        .status(Status::new("Open", Tone::Good))
        .subtitle("Ada Ferreira, 6 staff")
        .back(ViewLink::new("branches"))
        .section(DetailSection::main("On the shelf").numbered().row(
            DetailRow::new("Nine Doors")
                .link("https://example.invalid/catalogue/ps3623")
                .fact("rated 5")
                .note("Two copies are in the reading room.")
                .button(Button::disabled("Withdraw", "Not built yet")),
        ))
        .section(DetailSection::side("When it is open").collapsed_on_phone()),
)
```

`DetailSection::main` and `DetailSection::side` decide which column a section sits in; `numbered` is for a section whose order is a ranking, and `collapsed_on_phone` for one that folds where there is no room beside the main column. A section with no rows shows its heading and its `note`, which is how a section says why it is empty. A row is a title, an optional link out of the app, facts drawn as one line, notes drawn as another, and buttons.

`back` is the view the header offers as the way back. Its heading is not carried: the page already knows what the app calls each of its views.

### Actions

A `Button` is a link out of the app, a form, an undoable action, or a button that cannot be pressed and the reason why. A form names the action that writes it, the fields it asks for, and any arguments it carries of its own:

```rust
Button::form(
    "Lend it out",
    Form::new("lend-a-book")
        .arg("title", &book.title)
        .field(Field::text("borrower", "Borrower"))
        .field(Field::number("days", "Days out").default(21))
        .field(Field::date("from", "Date lent").default("2026-09-21"))
        .field(Field::one_of("condition", "Condition", ["As new", "Good", "Worn"])),
)
```

Saving it posts to `/api/views/<view>/actions/<name>`, and the crate calls `ViewLogic::act(name, fields, args, ctx)`:

```rust
fn act(&self, _name: &str, fields: &Fields, args: &ViewArgs, ctx: &Context)
    -> Result<String, ApiError>
{
    let days = fields.integer("days")?;
    let mut books: Vec<Book> = ctx.rows(BOOKS_FILE)?;
    …
    ctx.write(BOOKS_FILE, &Books.serialize(&books)?)?;
    Ok(format!("\"{title}\" is out until {due}."))
}
```

`args` is what the page was asked plus what the form carried, settled against the view's parameters exactly as a render's are, so an action reads which thing it is writing the way `render` reads which thing it is drawing. `Fields` is what the form was filled in with: every answer arrives as text, and `text`, `integer`, `number`, and `date` read one as the kind of answer its field asked for. A field that is not that is a 400 naming it, rather than a panic or a silent zero. `number` refuses `inf` and `NaN`, which parse as floats but serialise to `null`. `date` checks the `YYYY-MM-DD` shape and the ranges; which days a month actually has is a calendar question, and the repository writing the date is what holds a calendar.

A form with more in it than fits under a row—a letter to be read over, edited, and copied into another program before it is saved—is built with `Form::in_panel`, headed with `Form::heading`, and asks for the letter with a multi-line field that has a Copy button:

```rust
Button::form(
    "Draft cover letter",
    Form::new("draft-letter")
        .arg("market", &market.code)
        .in_panel()
        .heading(format!("Cover letter for {}", market.name))
        .field(Field::multiline("letter", "Letter").default(letter).copyable()),
)
```

A multi-line field's default is sent exactly as it was given, line breaks and spacing included, so a long text generated on the server arrives in the box as it was written. Its answer is read with `Fields::get`, which gives it back exactly, rather than with `Fields::text`, which trims it. `copyable` is drawn on a text field and a multi-line one, whose answers are prose, and ignored on the other kinds. A panel given no `heading` is headed with the button's label, which is the same on every row; a heading that names the row says which one the panel is for, which matters on a phone, where the panel covers the page. A form under its row has no heading and ignores it. Where the form opens changes nothing about what it posts or where: a form in a panel is saved, checked, and answered exactly as one under its row is.

A form button is drawn gold unless `Form::secondary` draws it in the plain outlined style links use. Gold marks the action a row exists for, and a row has at most one; which that is depends on what the row is for, not on whether a button writes, and a plain button writes just as a gold one does. The crate does not enforce one gold button per row.

An action with nothing to fill in can be undoable, which replaces a confirmation step with a few seconds in which to change your mind:

```rust
Button::undoable(
    "Withdraw",
    Undoable::new("withdraw-book", format!("Withdrew {}.", book.title))
        .arg("title", &book.title)
        .secondary(),
)
```

An undoable action writes nothing until the chance to undo it has passed, so undoing one leaves no trace on the server, which matters where every write is a commit. The server handles it as any other form: `act` receives it with no fields, under the same check that a button on the page offers it. The sentence is the repository's to write because it is shown before the server has answered, so it says what was asked for. `Undoable` is its own type so that a form with fields, or one in a side panel, cannot be made undoable: `Undoable` has no way to add either, so trying it does not compile. It has `arg`, by the rules `Form::arg` follows, and `secondary`, and it has nothing else.

`Form::arg` is what makes an action about one row rather than about the page: the server refuses a post unless some button on the rendered page offers that action with exactly those arguments. A form with no arguments is offered by its name alone, which is all it claims to be about. A form argument keyed after one of the view's own parameters is refused where the page is built, because a form that answered one of the page's own questions would send the action to a page other than the one the button is on—and that other page is what the offer would then be checked against.

The write goes through the same `Context` a table's save goes through, and a consumer that reads its rows with `ctx.rows`, changes them, and writes them back with its own `TableLogic::serialize` has written exactly what the editor would have: the same ordering, the same bytes, the same atomic replace. Validating before writing is the consumer's to do and worth doing, since an action has no cell to show an error beside.

What that guarantees is one request at a time: the server serves them in turn, so `ctx.rows` and the `ctx.write` after it see one snapshot of the file and no other request lands between them. A tab left open on the table an action wrote is holding an older copy of it, and the version its next save states is the one it read: that write is refused, and the tab stops saving and offers to read the table again. So an action and an open editor cannot write over each other, and the editor that was open says what happened rather than quietly undoing the action.

The sentence `act` returns is shown to the reader, and the page is then fetched again, so an action says what it did and never what the page should now show. Where the app's `after_write` has a sentence about the write, it follows the action's own in `confirmation`, or follows what went wrong where the action wrote and then failed. A view with no buttons that write implements none of this: the server renders the page before it writes and refuses anything no button on that page offers, so `act` is never reached on a view that has none.

`Param::hidden` is for a parameter that arrives through a link rather than through the page—which branch a detail page is about. The page draws no control for it; it is declared all the same, so it still takes a default and is still handed to the view. A select that is hidden still checks what it is given, which is what makes a stale link fall back to the default rather than open a page about nothing.

## What the browser does with a view

The page is the title, the note, the parameter controls, then whichever body arrived. `?view=<name>&<param>=<value>` is the whole of the question, so a page can be linked to, bookmarked, and reloaded. A parameter marked hidden gets no control, and a view all of whose parameters are hidden gets no control row at all.

A body of sections is each section's heading, its note, and its rows. A section with no rows still shows its heading, and says it has no rows. A page's cards are drawn above its sections, in one row as wide as the widest card needs, each card that wide, and stacked at the page's width below 860px.

Docked cards sit in a band along the foot of the window instead, which stays where it is as the page above it scrolls. The page above ends where the band begins, at every width, so the last row of a long section is never hidden behind it. Each card is as wide as the widest card's content, and they sit from the left, while the band's background runs the full width of the window. Below 860px they have a smaller title and figure and their units left out, and wrap as many to a row as fit at the width of the widest card's content, up to four, or as many as there are where there are fewer. A docked card that is a link stays one.

A frozen section is a table at every width, as wide as its content and no wider than the page. Its rows scroll sideways in a box of their own, its first column staying at the left, and its heading and header row are held at the top of the page's scroll while the section passes, the header row following the rows sideways. An estimate row is tinted with the info tone across every cell and set in italics; the tint is opaque on a frozen first column, so what scrolls beneath it does not show through.

A cell with a note has a mark in its corner, in the accent. With a mouse, the note shows while the pointer is over the cell; on a phone, a tap on the cell shows it, and a second tap shuts it and goes to the cell itself, following its link where it has one. Esc, a press anywhere else, or the page scrolling shuts it, and Esc still reaches a cell being edited. It sits beside its cell where there is room, and under or over it where there is not, never behind docked cards. On a phone, where an unfrozen section is a card per row, the line a note belongs to carries the mark. A screen reader reads the note after the cell's text.

A body of cards is each group's heading with the count of what is in it, then the cards, three across on a desktop, two from 620px, and one below that. A card whose every status is neutral reads quieter than the rest, since it is on the page as a fact rather than as something waiting to be done about. A card with a link is a link: a plain click answers it in the page already open, and a middle click or a held modifier opens it in a tab, because it is a real address.

A body of one thing is a header—the way back, the title, the statuses, the subtitle—then the sections, in two columns above 900px and one below it. The sections are given in one order and drawn in two columns, so each keeps its place in that order: on a phone, where the columns collapse into one, the page reads the way it was written. A section marked as folding is open wherever there is room for it beside the main column and folded where there is not; opening or shutting it by hand holds until the window crosses that width again.

A row's buttons are drawn in the order they were given. A form button shows its form under the row, unless the form opens in a side panel, and shuts whichever other form on the page was open. It is a real form, so Enter in any of its one-line fields saves it, as does its Save button; saving posts the action, shows the sentence the server answered with at the top of the page, where it is read out, and fetches the page again. The form shuts on a write whether or not the row survives it, so a row that is still there is usable again and a second write starts from what the page now says. Once the page has been fetched again the focus goes back to the button that opened the form, or, where the write took that away, to its row, its section, or the page's heading, whichever is nearest and still there. A save that fails leaves the form open exactly as it was with what the server said beside the Save button, and the focus goes to what it said, so what was typed can be put right and saved again. A save whose answer has not arrived within 30 seconds fails the same way, saying the request timed out and to reload the page to check whether it was saved: the answer may have been lost on the way, as on a phone whose connection dropped, after the server had written it, and a button left saying it is saving would never say so. A save's answer belongs to the opening of the form that sent it: a form shut while its save was on its way and opened again is not shut, or told of a failure, by that save's answer. A link button that names an address the page will not follow is drawn as a button that cannot be pressed, for the same reason a refused link is shown as text. A button that cannot be pressed keeps its place in the tab order and carries its reason beside its label, since a button nobody can reach cannot say why.

An undoable button reveals no form. Pressing it takes its row off the page at once, along with any other row offering the same action and arguments, and later rows in a numbered section renumber. A toast along the bottom of the screen shows the button's sentence and an Undo button for ten seconds. Undo puts the row back and sends nothing. When the time is up the action is posted through the same route as any form, the sentence the server answered with is shown at the top of the page, and the page is fetched again. Any number can be waiting at once, each with its own timer and toast, and none of them is sent or brought back by another's. A row stays off the page until a page fetched after its action landed is on the screen, so fetching the page for any other reason does not bring back a row still waiting or on its way. A count the server wrote into a heading can be out of date until then.

The chance to undo ends when the page is left. Following a link inside the page, going Back, or asking the page a different question sends what is waiting straight away. The top bar sends it and waits for the answers, since it loads a new page, and stays where it is if any was not written. A hidden tab keeps counting down against the clock, however its timers are throttled, so a glance at another app does not end the chance to undo, and an action whose time runs out while hidden is posted as usual. The browser's `freeze` and `pagehide` events say the page may not run again, so they send what is waiting, with a `keepalive` request, as do closing and reloading the tab. A page that runs again sends at once, with no Undo, whatever ran out of time meanwhile; what has time left keeps its toast for the remainder, and the answer to anything sent while it was frozen is shown as usual. An action is sent once however many of these happen. A table reached in place from a detail page says "Saving…" until what was pressed there has been answered, so that it reads rows no older than the post. A page restored from the browser's back-forward cache fetches the page again, and goes on following what it sent on the way out.

A refusal means the server answered no. The page is fetched again, the row comes back with what the server said under its buttons wherever the page still has it, and a toast says the same until it is dismissed or a new document is loaded, including through the top bar or a reload; moving to another view in place keeps it. Pressing the button again tries again.

A post with no answer, because the network failed, the answer was a 5xx, or thirty seconds passed, may have been written. The toast says that it may not have been, and the page is fetched again to find out. The row stays hidden until that page is on the screen, so the row that gets drawn, and that can be pressed again, is one the server still offers; the toast cannot be dismissed until then, since that would draw the stale row. A late answer still settles the action. The top bar waits for no longer than the thirty seconds, and stays where it is if the answer was anything but a write; pressing it again moves on. An action sent by a page being closed has nowhere left to report anything: only a page that survives can.

The focus moves to the next row when a row goes, then to the previous row, the section's heading, or the page's heading, whichever is there first. Undo gives it back to the button. The toasts are a live region, and a refusal an alert. The timers stop while the pointer is over the toasts or the focus is in them and the page can be seen; hiding the page starts them again, with what they had left, and Ctrl+Z or ⌘Z undoes the newest waiting action, once for each press, unless the focus is in something being typed into or a side panel is open. A second press within half a second of the first is ignored, since the row has gone by then and a double-click's second click would land on the row that moved up. Undo is also in the tab order, after the page. The page's scrolling body gains room beneath its last row while there are toasts, so no row has to stay covered. A side panel is a modal dialog and sits over the toasts; their timers carry on behind it.

A form's fields are a text box, a number box, a date box, a row of segments for a one-of, and a box of several lines for a multi-line field. A date field reads and is typed as a `date` column's cell is, with the same calendar button, and its `default` and its answer are ISO on the wire. A form writes only when it is saved, so text in a date field that is not a date stays in the box when it is left, and the browser refuses the save and says why until the text is put right or cleared. A one-of starts on its default or on its first option, since a row of segments has no way to show none chosen; every other kind starts on its default or empty. Every field is posted whether or not it was touched. Enter in a one-line box saves the form; in a box of several lines it is a line break. A multi-line field keeps its line breaks by the rules a `multiline` cell follows: a default whose every line break is `\r\n` is posted with `\r\n` however it is edited, a default with no one convention is posted with `\n` once it is edited, and a field that is not edited is posted exactly as its default was.

What was typed into a form that is shut without being saved is kept for as long as the page is open, and the form opens on it again: shutting a form, by its button, by Escape, or by a click outside a side panel, never loses what was typed. What is kept belongs to one form on one page: the view, the question the page was asked, and which form it is. A form that carries arguments is known by its action and those arguments, which is what pins it to its row, so its draft survives a save that changes the row's title or moves the row; a form with none is known by its section, its row's title, and its action. A page asked a different question, such as another story's page reached with Back, never offers or posts another page's draft. A save that writes forgets what was kept, unless something else has been typed into the form since. Reloading the page forgets everything kept.

A Reset button puts back what the form starts with now; it is always in a side panel and shown under a row once something has been typed. A reset can be undone: the button becomes Undo reset, which puts back exactly what the reset replaced, until something is typed, when the reset stands. A form shut before then opens again on the draft the reset replaced. What is kept is kept with what the form started from when it was begun, and a draft opened on a form that now starts from something else—a letter generated again since the draft was edited, because the details it was generated from changed—says so beside the Save button—"The suggested text has changed since you edited this."—with a Use the new text button, which is a reset and can be undone the same way.

The page, rather than the row, holds which form is open, and it is found again by the same identity each time the page is fetched, so a save that changes a row's title or moves it leaves an open side panel open and its text where it was. Where a write takes the row away altogether, a side panel stays open with its text, says that its row is no longer on the page, and cannot be saved; its text can still be copied. A form under a row goes with its row, its draft kept. Where two rows offer the same form—the same action and arguments—it is one offer, and the form opens under the first of them.

A Copy button copies the text in its field's box as it stands, edits and all, and says "Copied" beside itself for a moment. It uses the Clipboard API where the browser offers it, which is only on a secure origin—`https:`, or a loopback address such as `127.0.0.1`—and otherwise, or where the Clipboard API has not answered within a second, selects the text and asks the browser to copy the selection, which is what a page reached at a plain `http:` address from another machine can do. Where neither works, it leaves the whole of the text selected and says how to copy it: Ctrl+C, ⌘C on a Mac, or the selection's own menu on a phone or tablet, which has neither key.

A form marked to open in a side panel opens over the page rather than under its row: out from the right-hand side on a wide screen, and across the whole of a phone's. The panel is headed with the form's heading, or with the button's label where the form gives none. It is a modal dialog, so one panel is open at a time, the page behind it is dimmed, and that page neither answers a click nor scrolls. Opening it puts the focus on its Close button, the first thing in it. Escape, the Close button, and a click outside it shut it and keep what was typed, and shutting it gives the focus back to the button that opened it. Save, Reset, and what a failed save said sit in a bar along the bottom of the panel, outside the part that scrolls, and a multi-line field takes whatever height is left above it. The panel fits the part of the screen that can be seen rather than the window, so when a phone's keyboard covers the bottom of the screen the panel shrinks above it, the box of several lines gives up its height first, and the Copy button above the box and the bar below it stay in view. Saving it behaves exactly as saving a form under a row does.

Changing a control rewrites the address and fetches the answer into the page that is already open. The control keeps the focus, the page does not scroll back to the top, and Back and Forward ask the previous question and the next one again. One change is one entry in the history; asking the question that is already on screen is no entry at all. A select asks as soon as it changes, and a typed parameter asks when it is left or when Enter is pressed, since each question is a fetch. While an answer is on its way, and for as long as one fails to arrive, what is on screen is dimmed: it answers the older question. A failed fetch says so above the results, with a retry, and leaves them there. A region marked `aria-live="polite"` reads out the row counts as each answer lands, since for a reader who cannot see the page the counts are what changed.

The address carries a cleared parameter as a key with an empty value, because clearing one is an answer and dropping the key would let the default back in. The view's own name is written last, so no parameter can displace it.

A view's address may also carry `table`, which no view may declare as a parameter, naming the table the page was reached from through a row's link. A detail page whose address names a table the app serves goes back to that table, under the table's title, in place of the way back the page itself names; one reached any other way goes back where the page says. The key is passed to the view with the rest of the address, as a key no parameter declares.

An empty address opens whatever `front` names, and the launcher leaves the address bare for that reason: `app web` opens the front page, `app web <name>` opens that table or view by name. An app that names no front page has no page to leave the address bare for, so `app web` opens `?table=<first table>`.

A cell is its column's type as a table would show it. `width_ch` gives it room for that many characters of text and cuts longer text short, with the whole of it in the cell's tooltip; the number counts the text alone, since a view's cell has no input around it to make room for, where a table's adds its border, padding and dropdown arrow. A column naming no width takes what its content needs, rather than the 16 or 40 characters a table's would fall back to.

At 380px the parameter controls are full width and stacked, and each section that is not frozen is a stack of cards, one per row: the first column is the card's title, a link where that column has an `href`, and the rest are label-and-value lines with the empty ones left out. A title too long for the card is broken across lines, including one long word with nowhere to break. Above 640px a section is a table under its heading. The page never scrolls sideways at any width; a section with more columns than fit scrolls inside its own box at the wider sizes, where there is a table to scroll, and a frozen section at every width.

A cell's `href` is followed only when it is an absolute `http:` or `https:` URL carrying no username or password. Anything else—another scheme, a relative or scheme-relative address, or text that is no URL—is shown as text, since a row is data from a file and a link in one must not be a way to run something by clicking a cell. A link that is followed opens in a tab of its own and tells that tab nothing about this one. A detail row's link and a link button are held to the same rule.

## The theme

Two palettes over one set of tokens: a warm paper light theme and a warm ink-blue dark one. A component says what a thing is—a surface, a border, something muted, a tone—and the theme says what that looks like, which is why nothing outside the bundle names a colour.

The light palette is the default, so a browser that says nothing about what it prefers gets it. `prefers-color-scheme` switches, and the theme button in the top bar overrides that, per device. The button shows the choice in force—a monitor for the system's, a sun, a moon—and opens the three; choosing one applies it at once and puts the focus back on the button, and Escape, a click elsewhere, or tabbing away shuts them with nothing changed. The choice is an attribute on the root element and an entry in `localStorage`, read back by a script in the head before the first paint, so a page asked to be dark does not flash light on the way in. Storage is unavailable in some browsers' private modes; every use of it is guarded, and the page works without it, with the choice holding for as long as it is open.

Each of the five tones is at least 4.5:1 against both the page and a card, in both themes, which is what decides how dark the light theme's are: a brighter green or red than these does not survive a cream background. So is the muted tone, which is also at least 4.5:1 against the raised colour a field turns under the pointer, so the text of a muted row is quieter than the rest and still readable.

The faces are named rather than fetched. The page asks nothing of the network, so there are no web fonts: the stacks name broadly available faces, each platform's own interface face first, so the page reads much the same on Windows, macOS and Linux. Prose is set in the sans face; a table, a view's rows and their narrow-width cards are set in the monospaced one at 13px, which is the size the grid and `width_ch` were designed around.

## The title and the icon

The page is titled with the app's name, and an app can give it an icon: the one a browser shows in the tab, on a home screen, and beside a bookmark.

```rust
const ICON: Icon = Icon {
    svg: include_bytes!("../assets/icon/icon.svg"),
    png16: include_bytes!("../assets/icon/favicon-16x16.png"),
    png32: include_bytes!("../assets/icon/favicon-32x32.png"),
    png180: include_bytes!("../assets/icon/apple-touch-icon.png"),
    png192: include_bytes!("../assets/icon/android-chrome-192x192.png"),
    png512: include_bytes!("../assets/icon/android-chrome-512x512.png"),
    theme_color: "#12151b",
};

impl App for Library {
    // …
    fn icon(&self) -> Option<Icon> {
        Some(ICON)
    }
}
```

`App::icon` defaults to `None`, which leaves the browser's default icon. Every field of `Icon` is required: the SVG, with a square `viewBox`, is what a browser that reads SVG favicons shows; Safari reads none, so the tab there takes the 16 and 32 px PNGs; an iOS home screen takes the 180 px one and rounds its corners; and Android takes the 192 and 512 px ones through the manifest. Each is what some browser asks for and does without where it is missing, so a partial set is an icon in one browser and not the next. The PNGs are renders of the SVG, which a script makes once. `theme_color` is a CSS colour that some browsers paint their own chrome in around the page.

An app with an icon serves its files at the root, answering `GET` and `HEAD`, each with its content type and `Cache-Control: public, max-age=604800`, since they change only with the binary that serves them:

* `/icon.svg`
* `/favicon-16x16.png` and `/favicon-32x32.png`
* `/apple-touch-icon.png`
* `/android-chrome-192x192.png` and `/android-chrome-512x512.png`
* `/manifest.json`, generated from the app's name, the two Android PNGs and `theme_color`

An app without one answers each of those with a 404. `/favicon.ico` is not served either way: every current browser reads the page's links before it guesses at that path.

The page's links to those files are relative (`icon.svg`, `manifest.json`), and so are the manifest's icons (`android-chrome-192x192.png`), which resolve against the manifest's address. A repository may be served behind a reverse proxy under a path prefix, where `/icon.svg` would reach the proxy's root rather than the app. Relative links work because the page is served at the root and the bundle never changes its path, only its query string. From `/prefix/` the links resolve to `/prefix/icon.svg`, but from `/prefix` they would resolve against the proxy's root, and a proxy commonly answers `/prefix` with the page rather than redirecting it. So an app with an icon puts a short inline script ahead of the links that replaces any address not ending in `/` or `/index.html` with the same address plus the closing slash, keeping its query string and fragment.

The page is one file built before any app is known, so the server writes the app into it once, when it starts. Its `<title>` starts `Table Editor`, and that is replaced with the app's name. Its head carries the comment `<!-- table-editor:head -->`, and that is replaced with the links to the icon's files and a `<meta name="theme-color">`, or with nothing for an app without an icon. The placeholder page carries both as well. Once the page has loaded, the bundle sets `document.title` itself, to the name `GET /api/app` sends followed by the heading of the page it is on, which is also what titles the page when the dev server serves it in development.

## Reserved names

A table, a view or a link may not be named `app`, `derive`, `health`, `shutdown`, `stop`, or `views`, nor after any of the icon's files without its extension: `icon`, `favicon-16x16`, `favicon-32x32`, `apple-touch-icon`, `android-chrome-192x192`, `android-chrome-512x512`, or `manifest`. `app`, `health`, `shutdown` and `views` are matched before the table routes, `views` because `/api/views/<view>` is one; `derive` is reserved because it is the name of a table's endpoint, `/api/<table>/derive`; and `stop` is the `stop` subcommand, which clap reads before the positional name, so such a table would be unreachable. The icon's names are reserved so that no table or view shares a name with a file the editor serves. Building a `Server` over any of them panics rather than serving it.

## Launching

`ServerArgs` carries the arguments the editor's subcommand takes. A repository whose subcommand takes arguments of its own flattens `ServerArgs` into its own `Args` struct and adds them alongside.

Launching reuses this app's server already running on the port, which is why running the command twice opens a second browser window rather than a second server; `--restart` shuts the old one down first. A port held by another app's editor, or by anything else, is an error naming both apps rather than a reuse, and `stop` leaves such a server running. The server itself runs as a detached worker process, so the command that starts it returns at once, and it holds none of that command's standard handles: piping the launch into something — `app web | tail`, a script, a CI step — reaches the end of the output as soon as the launch is done rather than when the server eventually stops. The worker is marked by an environment variable, which is how it knows to bind rather than spawn another copy of itself. `--api-only` skips all of that and serves the API in the foreground, for running the UI from the dev server.

A server answering exactly `{"status":"ok"}` is read as a table editor built before health bodies named the app. It is never reused, because there is no telling whose tables it would serve, but `stop` takes it down and `--restart` replaces it, so upgrading a consumer never leaves a server on the port that the new binary can neither stop nor take the port from. Both say in so many words what they are doing.

That rule is exact, and deliberately so. `{"status":"ok"}` means an object with the one key `status` holding the string `ok`. A body with any further key, an `app` that is not a string, or a status that is not `ok` belongs to something else with a health endpoint of its own—`{"status":"ok","service":"metrics"}` is a different program—and the editor neither adopts it, shuts it down, nor calls it a table editor: it reports a port serving something that is not one, and says to pass `--port`.

The `Server` builder holds what differs between repositories:

* `index_html` serves a bundle of the repository's own in place of the embedded one. It is titled and given the icon's links as the embedded page is, where it carries a title starting `Table Editor` and the `<!-- table-editor:head -->` marker; a page with neither is served as it is. Such a bundle takes on everything the server states but does not enforce: reading the address, and resolving a bare one through `front` to a view, a table, or the first table; the schema, meaning every column type and modifier and what `width_ch` counts; the write rules, meaning what a cleared cell writes, what a `cascades_to` change clears, and stating the version the rows were read at, since a write that states none is written whatever the file holds; and asking nothing of the network.
* `child_env` names the worker marker. A repository whose server is registered as a system service keeps its own name here, so the service entry does not have to change.
* `command` names the subcommand that reaches `run`, used when re-invoking the binary as a worker. It defaults to `web`.
* `default_port` is the port bound when `--port` names none. Each app takes its own, so two editors on one machine do not land on the same port. It defaults to 8787.
* `data_dir` names the directory the tables are in, in place of the first `Data/` found walking up from the working directory. A relative path is taken against the working directory when the server is built, and a directory that is not there is an error before a server is started or reused. `stop` does not look, since stopping a server needs no tables.
* `worker_args` are arguments forwarded to the detached worker after the table and the port. The worker is a fresh invocation of the binary and is given only those two, so a flag the user passed the parent does not reach it; a flag the serving process needs goes here. The worker inherits the environment regardless, so a setting that already lives in a variable needs no forwarding. Each forwarded argument has to be one the editor's subcommand declares, has to be a flag rather than a positional—the table is the only positional that command line has, and a forwarded positional is refused outright—and must not repeat `--port` or the table. An argument that breaks the last two rules leaves the worker unable to parse its own command line; the launch then fails at once with what the worker wrote to stderr, rather than waiting out the start-up window.
* `before_launch` runs once in the process the user invoked, before a server is started or reused—bringing up a companion service, say. It does not run in the worker.

## Hooks

Three `App` methods are called around the requests that matter to a repository keeping its tables in git. `before_write` is called before a save or an action reads anything, so whatever it changes on disk—a pull—is what the request sees, and a save of rows read before the pull is refused as it would be after any other change. `after_write` is called once a request has written, with the files it wrote, each once and in the order it first wrote them, and whether a table's save or an action wrote them, so a repository can commit exactly those; it is called whether or not the request then failed, since it is told what is on disk. `page_opened` is called when the page loads, on `GET /api/app`, and not where no data directory can be found.

```rust
fn before_write(&self, ctx: &Context) {
    self.repository.pull(ctx.data_dir());
}

fn after_write(&self, ctx: &Context, written: &Written<'_>) -> Option<String> {
    self.repository.record(ctx.data_dir(), &written.files().collect::<Vec<_>>())
}
```

`after_write` may return a sentence for the reader: that the push failed, say, which would otherwise be in a log nobody is reading. A save's answer carries it as `notice`, after the stamp's sentence where there is one (see Stamps), and the page shows it beside the time of the save; an action's carries it after the action's own sentence, or after what went wrong where the action wrote and then failed.

`before_write` and `page_opened` are called by the server around a request. `after_write` is called by the table's save or the view's action itself, through the context the server hands it, once the save or the action has done whatever it was going to and before its answer is built, which is how what the hook says becomes part of the answer. A table or a view a repository wraps in one of its own therefore still calls it, once, so long as the wrapper passes the request to the one inside; a context a repository builds for itself, as its tests do, calls nothing. None of the hooks can fail a request, and each runs inside the request it belongs to: the server answers one request at a time, so a hook that waits on the network holds up the requests behind it.

## Probing a local server

`probe` and `probe_status` ask a server on `127.0.0.1` a question and hand back what it said:

```rust
use std::time::Duration;

let up = table_editor::probe_status(8765, "GET", "/health", Duration::from_millis(300));
let (status, body) = table_editor::probe(8787, "GET", "/api/health", Duration::from_millis(500))
    .expect("a server on the port");
```

They are the same one-shot exchanges the launcher uses on its own health and shutdown endpoints, exported because a repository whose editor brings up a companion service needs the same question answered about it. `None` means nothing accepted a connection, and a status of `0` means something answered but not in HTTP this could read, which still says something is there. The timeout bounds the connection and each read and write separately, not the call as a whole.

This speaks plain HTTP to a local server: no TLS, no redirects, no chunked decoding, and no header parsing beyond the status line. It is not a general-purpose HTTP client.

## The browser bundle

`Web/` holds the bundle's sources: React and Tailwind, built by Bun into one self-contained page with the script and the styles inlined. `assets/index.html` is what that build writes. It is a build artefact, it is not in the repository, and the build is the only thing that writes it: run `./Deploy.ps1` from the repository root, which installs the dependencies and builds. Never hand-edit it.

Tailwind is compiled by bun-plugin-tailwind, which carries its own Tailwind compiler. The `tailwindcss` package supplies only the stylesheet that `@import "tailwindcss"` reads, so upgrading it does not upgrade the compiler.

The published crate carries that page, built at release. A consumer therefore needs no bun, no Node, and no network: `cargo build` gives them the editor.

A checkout, though, may not have the page at all, and Rust work must not wait on a JavaScript toolchain. So `build.rs` copies whichever page is there into `OUT_DIR` and the crate includes it from there: the built bundle where there is one, and `assets/placeholder.html`—a page that says the bundle has not been built and how to build it—where there is not. The placeholder path prints a `cargo:warning`, so it is never silent. `cargo check`, clippy and the whole test suite pass either way, and the crate's own test holds the embedded page to the standard for whichever of the two it is.

A release never ships the placeholder. `./Release.ps1` builds the bundle, runs its tests, packages the crate, and reads the page out of the package that is about to be uploaded, refusing to go on unless it is the built editor: a doctype, the element the editor mounts on, the title and the marker the server writes the app into, no dev-server script tag, over 50 KB, no carriage return, and nothing fetched from the network. CI runs that same script on every change, without the switch that uploads, so the release path is exercised continuously rather than once a year.

## Developing the bundle

`examples/library` is a consumer to develop against: an app called Library with six tables carrying every column type and modifier between them, five views over those tables, and invented data in `examples/library/Data`. It binds 8791, which is picked to stay out of the way of a real editor on the same machine—each app takes a port of its own, and a launch refuses a port another app is serving rather than taking it.

The views are one of each body. All branches is a card per branch, grouped by whether it is open, each card linking to that branch's own page and, where the branch has a budget, carrying it as its figure; Branch is one branch in detail, with sections in both columns, a ranked one, one that folds on a phone, a link button, a button that cannot be pressed, and three actions that write to `Books.jsonl`: Lend it out, a gold button whose form carries the four one-line kinds of field, Withdraw, a plain undoable button beside it, and Mark returned, a gold undoable button on a book that is out; On loan is two sections of rows with notes, a link column, and four parameters—a select, a pair where the second's options follow the first's answer, and a typed one—under a card counting each section; and Spending is a year of each budgeted branch's spending by month, one frozen section per branch, wide enough to scroll sideways on a phone and long enough to scroll past the band of four docked cards below it. Its year is that of the latest purchase, and the months after that purchase are estimate rows, a month's Purchases cell carries a note listing what was bought that month from the Purchases table, so the note follows an edit there, and December's Events cell carries a note of two lines. All branches is the front page, and Branch is reached from a card, its one parameter being hidden and its `in_switcher` false, so the top bar does not offer it. The top bar goes by subject rather than by kind—All branches, Branches, Purchases, Spending, On loan, Books, Catalogue—so a table sits between two views, and ends with a link to a catalogue on another site. Book is a detail page with one hidden parameter, a title, and two sections, and names no way back of its own; its one action, Write the inscription, opens in a side panel headed with the book's title, carries an argument naming the book so that the panel and its draft follow the row when a save retitles it, and has the one multi-line kind of field, copyable, filled with the book's inscription or a draft of one, and writes it back exactly as it stands in the box. The Books table links each row to Book and the Branches table links each row to Branch, so a row link is checked against a page with no way back of its own and against one whose own is replaced by the table's. The Books table's Formats is a list chosen from three labelled options and its Keywords a list typed freely with three suggestions; the moss guide carries four keywords, so a list's `+N` chip can be looked at. The Books table mutes a book whose Withdrawn cell is true, and one of the books is withdrawn, so a muted row can be looked at in both themes and brought back by setting the cell. The Genres table, which the Books table's genres and subgenres are chosen from, is left out of the top bar and reached by its address, `?table=genres`, so the heading a hidden table's page carries can be looked at. The Purchases table shows one budget year at a time, chosen by a Year parameter offering each year the file has purchases in and opening on the latest, and a row added there is bought out of the year on screen. It is grouped by branch, a group for each branch in the Branches table's order, each headed with the branch's name, its code and what it spent, with what every branch spent in its footer. Its Cost is an `amount` column set in bold, money with a negative in the bad tone, so the archival boxes and the beanbags, typed as sums, carry the dotted line, a refund is drawn in the bad tone, and a display case not yet priced shows the joiner's quote as an underlay labelled by a note until a cost is typed over it; a cost over the 1,000.00 one purchase may cost without the board's sign-off is drawn in the bad tone with a note saying why; and a bay of shelving passed on from Central is read-only in every cell by its derivation, so its row has no delete button, and has no cost typed, its Cost showing what the transfer valued it at as a figure, plain beside the quote's tint, with a note saying where it came from. Its Item and Cost take notes: the atlas's item has a note of two lines and names its supplier, Nine Doors names its supplier and is a gift, which mark nothing on their own, and the reading lamps' cost has a note. The supplier, a select, and whether a purchase was a gift, a boolean, are drawn in the item's note rather than in the grid. Its Share is each purchase's share of the year's spending, shading the rows of the branches still open; Harbour Branch, closed and with no budget, has bought nothing, so its group is empty, carries a second fact and a note, and is where a first row is added to a group. Above its rows are a card of what was spent, which links to the front page, where the budgets are, and one of what is on order, which is what has not been received, and a small table of each branch's share of the spending, with another of what went to each supplier in a second row of sections beneath it, so the summary's figures can be watched following a cost as it is typed. A third card, Donated, is what the year's donations came to. Below the purchases are two tables kept out of the top bar and scoped by the same Year: Donations, headed with its title, whose Given dates are typed in a box with no calendar button, whose amounts the Donated card reads through the context, so the card follows a donation as it is typed, and whose Amount takes notes, one gift carrying one, so a lower table's notes can be read and written; and Allocations, with no heading, what each branch may spend that year, with Spent and Remaining columns worked out from the purchases above, so they follow a cost as it is typed there. Allocations keeps its rows in a fixed order and its rows fixed, its branch read-only, so only what each branch may spend is edited and its rows carry no controls at all.

Two of its books are there to be looked at rather than read: one whose title is a single unbroken 61-character word, and one whose link is a `javascript:` URL. They are what the claims about a wrapped title and a refused link are checked against, so a change to either rule shows up by opening the example at a narrow width. The second is lent from the Central branch, so its refused link is on that branch's page as well as in a table. Two of its dates are malformed, an Acquired of `2019-02-30` and a Checked of `2026-9-14`, so a marked date can be looked at. Three more fields hold line breaks for the same reason: two inscriptions in the Inscription column, one written with `\n` and one with `\r\n`, and a note of two lines in the one-line Notes column.

```
cargo run --example library -- web --api-only    # the API on 127.0.0.1:8791
bun run --cwd Web dev                            # Bun on 5173, proxying /api to 8791
```

Bun serves the UI with hot reloading and forwards `/api` to the example, so the editor is exercised against a real server. `cargo run --example library -- web` instead serves the embedded page and opens a browser on it, which is how to check what a consumer will actually get; `cargo run --example library -- web stop` shuts that one down. The page is embedded at build time, so a server started that way serves whatever the binary was built from: build the bundle, then the example, before looking at a change through it. In a checkout that has never built the bundle, what it serves is the placeholder, which says so.

The example writes to its own `Data/*.jsonl`, so edits made while developing show up as changes to those files. They are committed, and reverting them is how to get back to the data the example ships with.

Each of the example's hooks says on its standard error when it is called—`library: wrote Books.jsonl`—which a server run with `--api-only` shows. Where `LIBRARY_NOTICE` is set, every write answers with it as the sentence `after_write` has for the reader, so the notice beside the time of the last save, and after an action's own sentence, can be looked at. Where `LIBRARY_DOCK` is set, the Purchases table docks its overview's cards, so a table's docked cards can be looked at beside its summary's section.

## Versions

The crate is published to [crates.io](https://crates.io/crates/table-editor). Versions are semver, with one thing worth saying plainly: the JSON the server sends—the column schema, the view payload, the write format—is a contract between the crate and the page it ships, and the two always ship together. A consumer cannot mix a schema from one version with a page from another, so a change to that JSON is not a breaking change for a consumer the way a change to the Rust API is. What breaks a consumer is the Rust they compile against: the traits, their method signatures, the builder, the types re-exported from `lib.rs`.

So, before 1.0, each `0.x` is a compatibility line for the Rust API. A release that changes a trait, removes a method, or changes what an existing method means bumps the minor version. A release that adds a defaulted trait method, a builder, a column type, or a schema field bumps the patch version, as does one that only changes the page. After 1.0 the ordinary rules apply, with the wire format still understood as internal to the pair.

`0.1.0` is the first published version. `0.2.0` adds the card, detail, and action vocabulary and the two-palette theme. Everything it adds to `ViewLogic` has a default, nothing it moved is named from anywhere but the crate root, and every wire shape `0.1.0` sent is still sent, so a consumer of `0.1.0` compiles against it unchanged apart from the pin. The rule above would have made that a patch release; it takes a minor one because the page a consumer gets is a different page, and a version that reads like a bug fix is a poor way to say so.

`0.3.0` refuses a write of rows read before the file changed: a read carries the version of the file it read, a write states it back, and a write that states an older one is answered with a 409 rather than made. It also puts every way a write can fail ahead of the write itself, so a table whose `derive` or `validate` cannot run is left as it was rather than written and then reported as a failure. It adds the `multiline` column type, declared with `Column::multiline`, for a value of several lines, and edits a one-line cell whose stored value holds a line break as several lines rather than stripping the break. It lets a table link each row to a view's page about that row, and a detail page reached that way goes back to the table. To the Rust API it adds `Context::version`, `Column::multiline`, `ColumnType::Multiline`, and the defaulted `TableLogic::link` with the `RowLink` it returns, and marks `ColumnType` `#[non_exhaustive]`, so the next column type is not a breaking change. A `match` on `ColumnType` outside the crate now needs a wildcard arm, but nothing in the API hands a consumer one to match on. It changes nothing else there, so a consumer of `0.2.0` compiles against it unchanged apart from the pin; a write that states no version is written whatever the file holds, so a repository's scripts keep working as well. It takes a minor release for the reason `0.2.0` did: the page a consumer gets is a different page.

`0.4.0` lets a form open in a side panel over the page, rather than under its row, and ask for text of several lines with a Copy button beside it: a letter generated on the server, read over, edited, copied into another program, and saved. The panel slides out from the side on a wide screen and covers a phone's; what is typed into any form is kept when it is shut without being saved; a multi-line field keeps its default exactly and its line breaks by the rules a `multiline` cell follows; and the Copy button works on a plain `http:` address as well as a secure one. To the Rust API it adds `Form::in_panel`, `Form::heading`, `Field::multiline`, and `Field::copyable`. The kind of field is not public, so a new kind is not a breaking change. It changes nothing else there, so a consumer of `0.3.0` compiles against it unchanged apart from the pin, and a form that uses none of them is posted as before. It takes a minor release for the reason `0.2.0` did: the page a consumer gets is a different page.

`0.5.0` titles the page with the app's name and lets an app give it an icon, the one a browser shows in the tab, on a home screen and beside a bookmark. To the Rust API it adds `Icon` and the defaulted `App::icon`, and it reserves seven more names, those of the icon's files, which no table or view may take. It changes nothing else there, so a consumer of `0.4.0` compiles against it unchanged apart from the pin, and one without an icon gets the page it had with the app's name for a title. It takes a minor release for the reason `0.2.0` did: the page a consumer gets is a different page.

`0.5.1` makes the links to the icon's files relative, so an app served under a path prefix finds them, and answers `HEAD` for those files. It changes nothing in the Rust API.

`0.6.0` lets a table mute rows: `Schema::muted_by` names a field, and a row holding `true` there is drawn in the muted tone. It adds that builder and a `muted_by` key the schema sends only where a table sets it, so a consumer of `0.5.1` compiles against it unchanged apart from the pin and gets the page it had. It takes a minor release for the reason `0.2.0` did: the page a consumer gets is a different page.

`0.7.0` lets a `number` or `computed` column take a `Format`—fixed places, grouped thousands, a percentage, a unit—in a table and in a view, and edits a formatted number cell as the number it stores. A table can have `date` columns and `read_only` ones, and can stamp the fields an edit implies: the page says which fields the reader typed into, `TableLogic::stamp` sets what follows from them, a derive shows the stamp and a write stores it. A table can group its rows under headings, pin a footer beneath them, and put cards and small tables above itself, all built by `TableLogic::overview` from the rows each read, derive and write is about, so its figures follow the typing; `Card::figure` gives a card, in a view or above a table, the number it is about. A row can be muted by its derivation, and a table can stay out of the switcher. `Server::data_dir` names the directory the tables are in, and `App::before_write`, `App::after_write` and `App::page_opened` are called before a save or an action reads anything, once it has written, and when the page loads, which is what a repository committing its saves needs; `after_write` may return a sentence for the reader, which a save's answer carries as its `notice` and an action's after its own sentence. A consumer that uses none of this still gets a different page: the theme is chosen from one button that opens the three choices, a computed column of numbers sorts numerically, and a value typed over itself is derived again and not written; its top bar keeps its switcher, which goes only where nothing is listed. To the Rust API it adds `Format`, `Edits`, `Stamping`, `Overview`, `RowGroup`, `Footer`, `Written`, `ColumnType::Date`, the builders `Column::format`, `Column::date`, `Column::read_only`, `Schema::group_by`, `Schema::muted_by_derived`, `Card::figure` and `Server::data_dir`, the defaulted `TableLogic::in_switcher`, `TableLogic::stamp`, `TableLogic::overview` and `Table::listed`, the three defaulted `App` hooks, and `PartialEq` for `Card` and `Section`. It reserves no new name. The one break is theoretical: a type implementing both `TableLogic` and `ViewLogic` that calls `in_switcher`, or calls `listed` with `Table` and `View` both in scope, by method syntax now has to say which it means. Nothing else changes there, so a consumer of `0.6.0` compiles against it unchanged apart from the pin. Every answer keeps the keys it had and gains the new ones only where a table or the app uses them, and a write that lists no edits is not stamped, so a repository's scripts write as they did. It takes a minor release for the reason `0.2.0` did: the page a consumer gets is a different page.

`0.7.1` lets an app order its top bar: the defaulted `App::switcher` names the pages it offers, in order, and `Server::new` panics on an order that names a page the app does not serve, names one twice, or disagrees with `in_switcher` about which pages are offered. `GET /api/app` carries the order as `switcher` only where it differs from the views before the tables. It changes nothing else in the Rust API, so a consumer of `0.7.0` compiles against it unchanged apart from the pin, and one that does not override `switcher` gets the page it had.

`0.8.0` shows and takes dates as `02-Nov-2026`. A `date` column and a `date` form field are shown in that form on every page, whatever the reader's browser or language, and are edited in a text box with a button beside it that opens the browser's calendar, while files and the wire keep ISO. A `date` column can hold a `YYYY-MM` month as well, shown as `Nov-2026`, through the new builder `Column::allow_month`, which sends an `allow_month` key only where a table sets it. A `computed` column's value is shown as it is derived, since its schema does not say it is a date, and a date a server writes into its own text is shown as written. To the Rust API it adds only that builder, so a consumer of `0.7.1` compiles against it unchanged apart from the pin. It takes a minor release for the reason `0.2.0` did: the page a consumer gets is a different page.

`0.8.1` adds `Form::secondary`, which draws a form button in the plain outlined style, and `Button::undoable` with `Undoable`, a form button with no fields that hides its row, offers Undo in a toast and posts its action only when the wait is over. Gold marks the action a row exists for rather than any button that writes. Existing form buttons are drawn and behave as they were, so a consumer of `0.8.0` compiles against it unchanged apart from the pin.

`0.9.0` lets a table take parameters, as a view does: `TableLogic::params` declares them, `TableLogic::shows` picks the rows a page holds, the arguments reach every hook through `Context::args`, and a write puts the posted rows back among the rest of the file. `TableLogic::below` draws other tables beneath a table on one page, each with its own file and saves, and a derive or a write carries their rows `alongside` so the figures of each follow typing in any. `Column::amount` stores a figure as a number or a sum of plain arithmetic, read by `Amount::value` and `amount::evaluate` outside the `server` feature; `Format::negative` draws a negative figure in a tone; `Column::strong` and `Column::shaded_within` emphasise a column. `Schema::cells_from` takes a `CellSettings` per cell from the derivation—a tone, read-only, an underlay shown while the cell is blank, and a note—and `Schema::notes_in`, `Column::with_notes` and `Column::in_note_of` keep notes on cells, edited in a popover. A view can carry cards beside its sections with `ViewData::card`, and a view or an overview can dock its cards at the foot of the window with `dock_cards`; `Section::freeze`, `Section::estimate_by` and `Section::notes_in` draw a section as a frozen table, tint its estimates, and show notes on its cells. To the Rust API it adds those builders, `Amount`, `CellSettings`, `Below`, `Context::with_args`, `ViewArgs::new` and `ViewArgs::with`, and the defaulted `TableLogic::params`, `TableLogic::shows` and `TableLogic::below`. One break is theoretical, as 0.7.0's was: a type implementing both `TableLogic` and `ViewLogic` that calls `params` by method syntax must now say which it means, and since the two take different arguments the compiler says so rather than picking one. A table with no parameters is written exactly as before, so a consumer of `0.8.1` compiles against it unchanged apart from the pin. Every consumer still gets a different page: a cell that takes input rests in a faint well, Esc abandons the edit in a cell, a table's first column and its headings' titles stay in view as it scrolls sideways and the column is held under half a narrow window, and the top bar's switcher scrolls rather than pushing the theme button off a phone's screen. It takes a minor release for the reason `0.2.0` did.

`0.9.1` adds `CellSettings::figure`, a figure the derivation works out for an `amount` or `number` cell, drawn plain as a stored figure rather than in the estimate look an underlay has, which makes the cell read-only. `Schema::fixed_order` keeps a table's rows in the file's order, with no drag handles, and `Schema::fixed_rows` keeps the rows the file holds, with no control for adding a row and no delete buttons, while the cells stay editable. `Column::without_calendar` draws a `date` column's box with no calendar button. Each sends its key only where a table sets it, so a consumer of `0.9.0` compiles against it unchanged apart from the pin and gets the page it had, except that docked cards on a narrow screen now sit as many to a row as fit, up to four, rather than three.

`0.9.2` puts the closing slash on a page reached under a path prefix without one, so its icon's links resolve inside the prefix rather than against the proxy's root. It changes nothing in the Rust API.

`0.9.3` adds the `list` column type, an ordered array of distinct strings chosen from options or typed, through `Column::list`, `Column::allow_new_items` and `ColumnType::List`. `ColumnType` is `#[non_exhaustive]`, so a consumer of `0.9.2` compiles against it unchanged apart from the pin and gets the page it had.

`0.9.4` keeps a table wider than the page in a box that scrolls both ways under a summary, no taller than the window leaves below its top, so its sideways scrollbar is in view rather than at the foot of the rows. It changes nothing in the Rust API.

`0.9.5` reads a table again when its file changes on disk, while doing so takes nothing from the reader, and adds `GET /api/<table>/version`, which the page polls to find out. It changes nothing in the Rust API.

`0.9.6` moves between a grid's cells from the keyboard as a spreadsheet does, Tab to the right and Enter down, and gives up on an action the server has not answered in 30 seconds. It changes nothing in the Rust API.

`0.9.7` lets an app put links to any address in its top bar, placed among its pages by `App::switcher`: a workbook that opens in Excel, say. To the Rust API it adds `Link` and the defaulted `App::links`, and `GET /api/app` carries a `links` key only where an app has some, so a consumer of `0.9.6` compiles against it unchanged apart from the pin and gets the page it had.

`0.9.8` lets a table's overview draw its sections in more than one row, one beneath another. To the Rust API it adds `Overview::new_section_row`, and an overview carries a `section_rows` key only where it begins a second row, so a consumer of `0.9.7` compiles against it unchanged apart from the pin and gets the page it had.

`0.9.9` draws the sections of a row of a table's summary at one width, sharing the row equally and set apart as its cards are, where each was as wide as its content. It changes nothing in the Rust API or on the wire.

A published version is permanent. crates.io allows a version to be yanked, which stops new resolution picking it up, but never replaced and never deleted, and anything already depending on it keeps working. A mistake is fixed by publishing the next version, not by editing this one.

## Releasing

Run from the repository root, on `main`, with a clean tree:

- Bump `version` in `Cargo.toml`, and update the version in this README's dependency examples. Commit that on its own.
- `./Release.ps1` — builds and tests the bundle, packages, checks that the packaged page is the built editor, and dry-runs the publish. It changes no tracked file.
- Read what it packaged: `cargo package --list`, and the size it reports. Four warnings about `tests/api.rs`, `tests/head.rs`, `tests/hooks.rs` and `tests/stop.rs` not being included are expected; the integration tests are not published.
- `./Release.ps1 -Publish` — the same, and then uploads, tags the commit it published `v<version>`, and pushes the tag. It refuses on a dirty tree, on a packaged page that is the placeholder, and on a version whose tag already exists here or on origin, since that version has been released. This step is irreversible.

The tag is written after the upload, not before, because the upload is the step that cannot be undone: a version that never reached crates.io leaves no tag to delete, and a tag that fails to push is already here, so the push is all that is left to redo.

Publishing needs a crates.io token: create one at [crates.io/settings/tokens](https://crates.io/settings/tokens) with the publish scope, then `cargo login`. The token is stored by cargo, not by this repository.

## Commands

- `cargo build` — build the crate
- `cargo fmt --all` — format
- `cargo fmt --all -- --check` — format check (CI gate)
- `cargo clippy --all-targets -- -D warnings` — lint (CI gate)
- `cargo build --all-targets --release` — build everything optimised (CI gate)
- `cargo test --all-targets` — run tests (CI gate)
- `cargo test --doc` — run the doctests, which `--all-targets` leaves out (CI gate)
- `cargo clippy --no-default-features --all-targets -- -D warnings` — lint the file-format-only build (CI gate)
- `cargo test --no-default-features` — test the file-format-only build (CI gate)
- `bun install --cwd Web` — install the bundle's dependencies
- `bun test --cwd Web` — test the bundle's helpers (CI gate)
- `bun check --cwd Web` — type-check the bundle
- `bun run --cwd Web build` — type-check and build, writing `assets/index.html` (CI gate)
- `./Deploy.ps1` — install and build in one step
- `./Release.ps1` — build, test the bundle, package, check the packaged page, and dry-run the publish (CI gate)
- `./Release.ps1 -Publish` — the same, and then publish to crates.io and push the release tag

## Licence

MIT. See [LICENSE](https://github.com/RKeelan/TableEditor/blob/main/LICENSE).
