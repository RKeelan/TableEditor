# Views

## Writing a view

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

`App::frames` adds pages of the app's own HTML, such as a map or a chart, which the shell draws in a frame below its top bar. A frame is built as `Frame::new(name, title, html)`, where the title is the label the top bar draws, the name is its `?frame=` value and what `App::switcher` places it by, and `html` is a whole document. The document is served at `/api/frames/<name>`, so it reads a table with `fetch("../<table>")`, which also works under a path prefix. Like the shell, it should ask nothing of the network. The shell passes it nothing: it has its own styles, and it reads the reader's theme from the `table-editor-theme` entry in `localStorage` if it follows one. A frame's name follows a view's rules, and may not be a table's, a view's, or another frame's; building a `Server` over one that does not panics. The default is no frames.

```rust
fn frames(&self) -> Vec<Frame> {
    vec![Frame::new("map", "Map", include_str!("map.html"))]
}
```

`App::links` puts links in the top bar beside the pages: to a document another program opens, say, or to another site. A link is built as `Link::new(name, title, url)`, where the title is the label the top bar draws and the name is what `App::switcher` places it by. The name follows a view's rules: it may not be a reserved name, may hold only letters, digits, `-`, `_`, `.` and `~`, and may not be a table's, a view's, a frame's, or another link's. The address may take any scheme, including one that opens another program, such as `ms-excel:ofe|u|https://…/Accounts.xlsx` for a workbook in Excel, but not `javascript:`, `data:` or `vbscript:`, which would run in the page rather than lead away from it; the scheme is read as a browser reads it, ignoring case, leading spaces, and tabs and line breaks anywhere. Building a `Server` over any of those panics. The browser follows the link, so a server running as a service launches nothing. The default is no links.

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

It names the pages and links offered, views, tables, frames and links alike, in the order they are offered. Its default is the views and then the tables, each in the order `App::views` and `App::tables` give them and only where `in_switcher` leaves them in, then the frames, in the order `App::frames` gives them, and then the links, in the order `App::links` gives them. `in_switcher` still says which pages are offered, and the switcher says only where, so an app ordering them names each of those pages, each frame and each link once and nothing else. Building a `Server` panics on a name the app does not serve, on a name given twice, on a page whose `in_switcher` keeps it out, and on a page whose `in_switcher` keeps it in, a frame or a link that the switcher leaves out: a page added without a place in the order is caught there, rather than put somewhere nobody chose. `Front::FirstTable` is the first of `App::tables`, wherever the switcher puts it.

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
