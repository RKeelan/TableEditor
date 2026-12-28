# Developing

## Work spanning this repository and a consumer

To try a change that is not released yet, point the registry name at a commit or a checkout from the consumer's own manifest:

```toml
[patch.crates-io]
table-editor = { git = "https://github.com/RKeelan/TableEditor.git", rev = "<sha>" }
# or, for a sibling checkout
table-editor = { path = "../TableEditor" }
```

The consumer's `table-editor = "=0.10.2"` stays as it is; the patch decides what that resolves to. The patched checkout's version has to match the pin, or cargo ignores the patch. A patched checkout serves whatever bundle that checkout has built, so run `./Deploy.ps1` there first or the editor's page is the placeholder. Keep the stanza in a gitignored `.cargo/config.toml` where it should not reach the consumer's history.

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

## How long drawing may take

Whatever a table's size, a reader should not have to wait for it. These are the longest times allowed, for a table of 12 columns holding every type of cell, in a window of 1600 by 1000 pixels. Each runs until the change has been painted:

- first draw, from the rows arriving: 1 s
- a keystroke in a cell, whether or not the table is sorted: 50 ms
- the longest that the page is held up in the pause after typing, when it derives and saves: 200 ms
- a scroll of 500 pixels: 100 ms
- a scroll from one end of the table to the other: 150 ms
- a change of sort: 200 ms
- the first letter typed in the filter box: 200 ms

They are the same at 1,000 and at 10,000 rows, flat or grouped, since the number of rows drawn is the same: see [Long tables](editor.md#long-tables). The exception is a change of sort in a table of up to 200 rows, which is drawn whole. Every row moves, so it may take 400 ms.

`bun run --cwd Web measure` times them. It serves tables of invented rows, opens each in headless Chrome, and drives it over the DevTools protocol. It fails where one is over its limit. What is done several times, such as a keystroke, is held to its limit by the middle time, and the slowest is printed beside it. Build the bundle first, since it opens `assets/index.html`, and run it on a machine that is otherwise idle.

- `bun run --cwd Web measure flat-5000` times the tables named, which are `flat`, `grouped` or `stacked` and a number of rows. Only the tables it times by default have limits.
- `--page <file>` opens another build of the page, to compare two.
- `--serve --port <port>` serves the tables and leaves them up, to look at in a browser.
- `CHROME_PATH` says where Chrome is, where it isn't found.

It isn't a CI gate, because the times depend on the machine and on what else it is running. The gate is `Web/test/drawn.test.ts`, which holds the number of rows drawn to a fixed bound at any size of table. What it can't show is that a keystroke draws only its own row, which is up to `TableRow` being given the same props as before. So run the timed check after a change to `TableEditor.tsx`, `useDrawnLines.ts` or anything they give a row.

## Releasing

Run from the repository root, on `main`, with a clean tree:

- Bump `version` in `Cargo.toml`, and update the version in the dependency examples in `README.md` and `AGENTS.md`, and add its entry to `CHANGELOG.md`. Commit that on its own.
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
- `bun run --cwd Web measure` — time the built page with thousands of rows, and fail where it is over a limit
- `bun run --cwd Web build` — type-check and build, writing `assets/index.html` (CI gate)
- `./Deploy.ps1` — install and build in one step
- `./Release.ps1` — build, test the bundle, package, check the packaged page, and dry-run the publish (CI gate)
- `./Release.ps1 -Publish` — the same, and then publish to crates.io and push the release tag
