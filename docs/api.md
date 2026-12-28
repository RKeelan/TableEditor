# Files and the API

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

A `subtitle` is included when the app supplies one, and omitted otherwise. So are `views`, for an app that serves none, `frames`, for one with no pages of its own HTML, `links`, for one that puts none in its top bar, `switcher`, for one that leaves the top bar's order alone, and `front`, for one that leaves its front page alone—which means the first table. An app of tables alone therefore sends `name`, `subtitle` and `tables`, and a bundle that knows nothing of views has everything it needs. A view carries `in_switcher` only when it is false, since being in the switcher is what a view that says nothing gets. A table carries `in_switcher` on the same terms, only when it is false.

`frames` lists the app's own pages, as in `"frames": [{ "frame": "map", "title": "Map" }]`: each one's name and the label the top bar draws. `GET /api/frames/<frame>` answers with the page's HTML. A frame nobody serves is a 404, and any method but GET on one is a 405.

`links` lists the links the top bar carries beside the pages, as in `"links": [{ "link": "catalogue", "title": "Catalogue", "url": "https://openlibrary.org/" }]`: each one's name, the label the top bar draws, and the address it leads to.

`switcher` names the pages and links the top bar offers, in the order it offers them, as in `"switcher": ["books", "on-loan"]`. A bundle looks each name up among the views, then the tables, then the frames, then the links, which is enough since no two of them share a name, and skips a name that is none of them. Without it, the top bar offers the views and then the tables, each in the order the payload lists them and only where `in_switcher` leaves them in, and then the frames and the links in the order the payload lists them, so the key is sent only where the app's order is something else. A bundle that knows nothing of it draws that order instead.

Four endpoints serve each table:

* `GET /api/<table>` returns `{ "schema": …, "rows": [ … ], "derived": [ … ], "errors": [ … ], "siblings": …, "version": "…" }`. `rows` is the stored table, or the rows of it the table's `shows` keeps, `derived` parallels it index for index, `errors` is the validation, `siblings` is whatever cross-table data the table supplies, and `version` is the whole file the rows were read from, as it was when they were read. Where the table's overview says anything, an `"overview": { … }` follows `errors` (see [Overviews](tables.md#overviews)). Where the table has parameters, `"params": [ … ]` and `"args": { … }` follow `version`, in the shapes a view's answer gives them (see [Table parameters](tables.md#table-parameters)).
* `PUT /api/<table>` takes `{ "rows": [ … ], "version": "…", "edited": [ { "line": 2, "fields": ["year"] } ] }`, stamps and writes those rows—in place of the rows a read under the same arguments sends, where the table has parameters (see [Table parameters](tables.md#table-parameters))—and returns `{ "derived": [ … ], "errors": [ … ], "version": "…" }`, with the `overview` of the rows as written after `errors` where it says anything. `edited` says which fields of which rows the reader typed into, and a body without it is not stamped (see [Stamps](tables.md#stamps)). The answer carries `"stamped": [ … ]` after the version where the stamp changed any row, and a `"notice": "…"` after that where the stamp or the app's `after_write` had a sentence for the reader about the write (see [Hooks](app.md#hooks)). A validation error never refuses the write: the editor persists what it is given and shows the errors beside the cells. A `stamp`, `derive` or `validate` that cannot run at all is a different thing and is a 500, with nothing written.
* `POST /api/<table>/derive` takes the same rows and `edited`, stamps the rows as a preview, and answers with the derivation and the errors alone, the `overview` of the rows it was sent where it says anything, and `stamped` where the stamp changed a row. It writes nothing, so it states no version and is answered with none; a version in its body is ignored.
* `GET /api/<table>/version` returns `{ "version": "…" }`, the version the whole file has now, in the form a read carries it. It reads the file and nothing else—no schema, no hooks, no arguments—so a page can ask it every few seconds to learn whether the file has changed since it read the table.

Each of the first three takes the table's arguments as its query string, `GET /api/purchases?year=2025`, and settles them against the table's parameters as a view settles its own.

A table with tables below it on its page names them in its read, after `args`, as `"below": [{ "table": "donations", "title": "Donations" }, { "table": "allocations" }]`, each with its title where it is headed with one; the key is absent where there are none. A derive or a write of any table on such a page may carry the rows the others have on screen, `"alongside": { "donations": [ … ] }`, which the server has the request's reads see (see [Several tables on one page](tables.md#several-tables-on-one-page)). A table that is not another table on the page of the one addressed is a 400, and so are rows that are not that table's rows.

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
