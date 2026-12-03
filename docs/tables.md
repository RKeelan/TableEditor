# Tables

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

`group_by` names a field, and a bundle draws the rows in groups by what they hold there, under the headings the table's overview gives and in its order (see [Overviews](tables.md#overviews)). A group can have no rows, so that one can be added to it, and each group has a control of its own for adding a row, which starts the row in that group: after the group's last row in the file, with `carry_forward` taken from the group's rows and the focus in the first of its cells that can be typed into. Rows holding a value no group has are drawn all the same, in a group of their own after the others, headed with the value. The field need not be one of the table's columns, since the heading says what it is. A grouped table's rows are not dragged: a row belongs to its group. Sorting orders the rows within each group, and the filter finds a row by its group's heading as well as by its own cells. A table sets it with `Schema::group_by`:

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

`stamp` may return a sentence, which a write's answer carries in its `notice`, before whatever `after_write` has to say (see [Hooks](app.md#hooks)). It is for a stamp that is not what it should be—a rate that could not be fetched, taken from the file instead. A preview's sentence is not shown.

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

`Overview::dock_cards` puts the cards in a band along the foot of the window instead, where they stay in view however far the rows are scrolled, and sends `"dock_cards": true`. The band is drawn as a view's docked cards are (see [What the browser does with a view](views.md#what-the-browser-does-with-a-view)), and the table and its sections are drawn as though the overview had no cards.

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
