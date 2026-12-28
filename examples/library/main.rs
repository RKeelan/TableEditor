//! A worked consumer of the crate, for developing the browser bundle against
//! and for seeing every column type on a page at once.
//!
//! Run it with `cargo run --example library -- web --api-only`, which serves
//! the API in the foreground on port 8791, where Bun's dev server
//! (`Web/scripts/dev.ts`) proxies it. Without `--api-only` it launches a
//! browser on the embedded bundle.
//!
//! The tables it serves live in `examples/library/Data`, and the example moves
//! into that directory itself, so it can be run from anywhere in the checkout.

use std::collections::BTreeMap;

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use table_editor::{
    Amount, ApiError, App, Below, Button, Card, CardGroup, CellSettings, Column, Context, Datalist,
    Detail, DetailRow, DetailSection, Edits, Field, Fields, Footer, Form, Format, Front, Link,
    MapSpec, NewRow, OptionsBy, Overview, Param, RowGroup, RowLink, Schema, Section, SelectOption,
    Server, ServerArgs, Speak, Stamping, Status, Table, TableLogic, Tone, Undoable,
    ValidationError, View, ViewArgs, ViewData, ViewLink, ViewLogic, Written,
};

const BOOKS_FILE: &str = "Books.jsonl";
const GENRES_FILE: &str = "Genres.jsonl";
const BRANCHES_FILE: &str = "Branches.jsonl";
const PURCHASES_FILE: &str = "Purchases.jsonl";
const DONATIONS_FILE: &str = "Donations.jsonl";
const ALLOCATIONS_FILE: &str = "Allocations.jsonl";

const DEFAULT_PORT: u16 = 8791;

// ── Rows ────────────────────────────────────────────────────────────────────

/// A book. The fields that are always present are plain, and the ones a row may
/// leave out are optional and skipped when empty, which is what lets a cleared
/// cell be written as an absent field.
#[derive(Debug, Serialize, Deserialize)]
struct Book {
    title: String,
    author_first: String,
    author_last: String,
    genre: String,
    subgenre: String,
    publisher: String,
    donor: String,
    call_number: String,
    pronunciation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edition: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    year: Option<u32>,
    /// The day the library came by the book, as `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    acquired: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copies: Option<u32>,
    /// The day the copies were last counted, as `YYYY-MM-DD`. Typing into
    /// Copies or Lent is counting them, so the stamp sets it; it is never
    /// typed itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    checked: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rating: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lent: Option<bool>,
    /// Taken out of the collection for good, and kept as a record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    withdrawn: Option<bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    shelved: BTreeMap<String, String>,
    /// The forms the library holds the book in, chosen from a fixed list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    formats: Vec<String>,
    /// Words a reader might look the book up by, typed freely.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keywords: Vec<String>,
    /// When a lent book is due back, as `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    due: String,
    /// The catalogue entry a view links to.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    link: String,
    /// What is written inside the cover, which runs to several lines.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    inscription: String,
    notes: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Genre {
    genre: String,
    subgenre: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Branch {
    code: String,
    name: String,
    librarian_first: String,
    librarian_last: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    staff: Option<u32>,
    /// What the branch may spend on books in a year.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    budget: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open: Option<bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    hours: BTreeMap<String, String>,
}

/// A gift of money towards the year's purchases.
#[derive(Debug, Serialize, Deserialize)]
struct Donation {
    year: i32,
    #[serde(default)]
    donor: String,
    /// The day it was given, as `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    given: String,
    /// What was given, as a figure or as a sum of several gifts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    amount: Option<Amount>,
    /// Notes on its cells, by the field of the column each is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<BTreeMap<String, String>>,
}

/// What a branch may spend on purchases in a budget year.
#[derive(Debug, Serialize, Deserialize)]
struct Allocation {
    year: i32,
    #[serde(default)]
    branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    amount: Option<f64>,
}

/// Something a branch bought, under the code of the branch that bought it
/// and the budget year it was bought out of.
#[derive(Debug, Serialize, Deserialize)]
struct Purchase {
    year: i32,
    branch: String,
    item: String,
    /// What it cost, typed as a figure or as a sum such as `6.12*10`. A refund
    /// is below zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cost: Option<Amount>,
    /// The day it was ordered, as `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    ordered: String,
    /// When it is due, as `YYYY-MM-DD`, or `YYYY-MM` where the supplier has
    /// named only the month.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    expected: String,
    /// Whether it has arrived. Until it has, it is on order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    received: Option<bool>,
    /// Who supplied it, shown in the note on its item.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    supplier: String,
    /// Whether it was given rather than bought, shown in the note on its item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gift: Option<bool>,
    /// What a supplier quoted for it, which stands in for its cost until the
    /// invoice comes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quote: Option<f64>,
    /// Whether it is another branch's purchase passed on to this one, which
    /// is a record of the transfer and not edited here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transfer: Option<bool>,
    /// What a purchase passed on from another branch is worth, which the
    /// transfer sets and which stands as its cost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    valued_at: Option<f64>,
    /// Notes on its cells, by the field of the column each is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<BTreeMap<String, String>>,
}

// ── Books ───────────────────────────────────────────────────────────────────

struct Books;

impl Books {
    fn genres(ctx: &Context) -> Result<Vec<Genre>, ApiError> {
        ctx.optional_rows(GENRES_FILE)
    }

    fn branches(ctx: &Context) -> Result<Vec<Branch>, ApiError> {
        ctx.optional_rows(BRANCHES_FILE)
    }

    fn shelf_mark(row: &Book) -> String {
        let call = row.call_number.trim();
        let author = row.author_last.trim();
        match (call.is_empty(), author.is_empty()) {
            (true, true) => String::new(),
            (true, false) => author.to_string(),
            (false, true) => call.to_string(),
            (false, false) => format!("{call} {author}"),
        }
    }
}

impl TableLogic for Books {
    type Row = Book;

    fn name(&self) -> &'static str {
        "books"
    }

    fn file(&self) -> &'static str {
        BOOKS_FILE
    }

    fn title(&self) -> &'static str {
        "Books"
    }

    fn schema(&self, ctx: &Context) -> Result<Schema, ApiError> {
        let genres = Self::genres(ctx)?;
        let branches = Self::branches(ctx)?;

        let mut names: Vec<&str> = genres.iter().map(|g| g.genre.as_str()).collect();
        names.sort_unstable();
        names.dedup();

        let mut by_genre = OptionsBy::new("genre");
        for genre in &names {
            let subgenres: Vec<&str> = genres
                .iter()
                .filter(|g| g.genre == *genre)
                .map(|g| g.subgenre.as_str())
                .collect();
            by_genre.insert(*genre, subgenres);
        }

        // Wide enough for the longest subgenre there is, computed here so the
        // browser does not have to measure anything. It is the count of
        // characters, nothing more: what the control puts around them is the
        // bundle's business.
        let widest = genres.iter().map(|g| g.subgenre.len()).max().unwrap_or(0);
        let width_ch = u16::try_from(widest.max(8)).unwrap_or(u16::MAX);

        // A key that shows a branch's name and stores its code.
        let branch_keys: Vec<SelectOption> = branches
            .iter()
            .map(|b| SelectOption::labelled(&b.code, &b.name))
            .collect();

        let mut publishers: Vec<String> = ctx
            .optional_rows::<Book>(BOOKS_FILE)?
            .iter()
            .map(|b| b.publisher.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        publishers.sort_unstable();
        publishers.dedup();

        Ok(Schema::new([
            Column::string("title", "Title").width_ch(30),
            Column::string("author_first", "First").width_ch(12),
            Column::string("author_last", "Last").width_ch(14),
            Column::select("genre", "Genre", names)
                .allow_empty()
                .cascades_to(["subgenre"]),
            Column::select_by("subgenre", "Subgenre", by_genre)
                .allow_empty()
                .width_ch(width_ch),
            Column::select(
                "edition",
                "Edition",
                [
                    SelectOption::labelled("1", "First (1)"),
                    SelectOption::labelled("2", "Second (2)"),
                    SelectOption::labelled("3", "Third (3)"),
                ],
            )
            .allow_empty()
            .numeric_value(),
            // A year is a whole number; a rating is not, which is what the
            // absence of int_only means, and it reads to one place, so 3
            // reads 3.0 beside 4.5.
            Column::number("year", "Year").int_only().width_ch(4),
            Column::date("acquired", "Acquired"),
            Column::number("copies", "Copies").int_only().width_ch(3),
            Column::number("rating", "Rating")
                .format(Format::fixed(1))
                .width_ch(3),
            Column::boolean("lent", "Lent"),
            // Set by the stamp rather than typed.
            Column::date("checked", "Checked").read_only(),
            Column::boolean("withdrawn", "Withdrawn"),
            Column::string("publisher", "Publisher")
                .width_ch(20)
                .datalist("publishers"),
            Column::string("donor", "Donated by")
                .width_ch(20)
                .datalist("reader-names"),
            Column::spaced_string("call_number", "Call no.").width_ch(14),
            Column::string("pronunciation", "Say")
                .width_ch(16)
                .speak(Speak::new(
                    "http://127.0.0.1:8765/say?text={value}",
                    "table-editor-speech-url",
                )),
            Column::map(
                "shelved",
                "Shelved",
                MapSpec::new("Branch", "Copies")
                    .chips_show_key()
                    .key_options(branch_keys)
                    .value_options([
                        SelectOption::labelled("one", "One"),
                        SelectOption::labelled("several", "Several"),
                        SelectOption::labelled("many", "Many"),
                    ]),
            ),
            Column::string("due", "Due").width_ch(10),
            Column::list(
                "formats",
                "Formats",
                [
                    SelectOption::labelled("hb", "Hardback"),
                    SelectOption::labelled("pb", "Paperback"),
                    SelectOption::labelled("audio", "Audiobook"),
                ],
            ),
            Column::list("keywords", "Keywords", ["coast", "harbour", "moss"]).allow_new_items(),
            Column::string("link", "Catalogue").width_ch(30),
            Column::computed("shelf", "Shelf mark", "shelf").width_ch(18),
            Column::multiline("inscription", "Inscription").width_ch(24),
            Column::text("notes", "Notes").wide(),
        ])
        .sortable()
        // A withdrawn book stays in the table as a record, drawn muted, and
        // so does a book counted before the latest count, until it is
        // counted again.
        .muted_by("withdrawn")
        .muted_by_derived("stale")
        .datalist("publishers", Datalist::fixed(publishers))
        .datalist(
            "reader-names",
            Datalist::from_rows(["author_last", "author_first"], ", "),
        )
        .new_row(
            NewRow::new()
                .with("title", "")
                .with("author_first", "")
                .with("author_last", "")
                .with("genre", "")
                .with("subgenre", "")
                .with("publisher", "")
                .with("donor", "")
                .with("call_number", "")
                .with("pronunciation", "")
                .with("due", "")
                .with("link", "")
                .with("notes", "")
                .with("copies", 1)
                .carry_forward(["genre", "subgenre", "publisher"]),
        ))
    }

    fn validate(&self, rows: &[Book], ctx: &Context) -> Result<Vec<ValidationError>, ApiError> {
        let genres = Self::genres(ctx)?;
        let branches = Self::branches(ctx)?;
        let mut errors = Vec::new();

        for (idx, row) in rows.iter().enumerate() {
            let line = idx + 1;
            if row.title.trim().is_empty() {
                errors.push(ValidationError::field(
                    line,
                    "title",
                    "a book needs a title",
                ));
            }

            // A subgenre stands or falls with the genre it was chosen under.
            if !genres.is_empty() && !row.subgenre.is_empty() {
                let known = genres
                    .iter()
                    .any(|g| g.genre == row.genre && g.subgenre == row.subgenre);
                if !known {
                    errors.push(ValidationError::field(
                        line,
                        "subgenre",
                        format!("not a subgenre of {}", row.genre),
                    ));
                }
            }

            if !branches.is_empty() {
                for branch in row.shelved.keys() {
                    if !branches.iter().any(|b| b.code == *branch) {
                        errors.push(ValidationError::field(
                            line,
                            "shelved",
                            format!("no branch has the code {branch}"),
                        ));
                    }
                }
            }
        }

        Ok(errors)
    }

    /// The shelf mark, and whether the book was counted before the latest
    /// count in the table, which is what mutes it. A book never counted is
    /// not stale, so a row just added is not muted.
    fn derive(&self, rows: &[Book], _ctx: &Context) -> Result<Vec<Value>, ApiError> {
        let newest = rows
            .iter()
            .filter_map(|row| days_from_civil(&row.checked))
            .max();
        Ok(rows
            .iter()
            .map(|row| {
                let stale = matches!(
                    (days_from_civil(&row.checked), newest),
                    (Some(day), Some(newest)) if day < newest
                );
                json!({ "shelf": Self::shelf_mark(row), "stale": stale })
            })
            .collect())
    }

    /// Typing into Copies or Lent is counting the book, so it stamps the day
    /// it was counted: today, on the preview and on the write alike, since
    /// today asks nothing of the network.
    fn stamp(
        &self,
        rows: &mut [Book],
        edits: &Edits,
        _stamping: Stamping,
        _ctx: &Context,
    ) -> Result<Option<String>, ApiError> {
        let counted = civil_from_days(today());
        for index in edits.rows_touching(&["copies", "lent"]) {
            rows[index].checked = counted.clone();
        }
        Ok(None)
    }

    fn siblings(&self, ctx: &Context) -> Result<Value, ApiError> {
        Ok(json!({ "genres": Self::genres(ctx)? }))
    }

    /// Each book opens a page of its own, found by its title.
    fn link(&self) -> Option<RowLink> {
        Some(RowLink::new("book").arg("title", "title"))
    }
}

// ── Genres ──────────────────────────────────────────────────────────────────

struct Genres;

impl TableLogic for Genres {
    type Row = Genre;

    fn name(&self) -> &'static str {
        "genres"
    }

    fn file(&self) -> &'static str {
        GENRES_FILE
    }

    fn title(&self) -> &'static str {
        "Genres"
    }

    /// A lookup the Books table's genres and subgenres are chosen from, which
    /// is reached by address rather than from the top bar.
    fn in_switcher(&self) -> bool {
        false
    }

    fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
        Ok(Schema::new([
            Column::string("genre", "Genre").width_ch(18),
            Column::string("subgenre", "Subgenre").width_ch(22),
        ])
        .sortable()
        .new_row(
            NewRow::new()
                .with("genre", "")
                .with("subgenre", "")
                .carry_forward(["genre"]),
        ))
    }

    fn validate(&self, rows: &[Genre], _ctx: &Context) -> Result<Vec<ValidationError>, ApiError> {
        let mut errors = Vec::new();
        for (idx, row) in rows.iter().enumerate() {
            if row.genre.trim().is_empty() {
                errors.push(ValidationError::field(
                    idx + 1,
                    "genre",
                    "a genre is needed",
                ));
            }
            if row.subgenre.trim().is_empty() {
                errors.push(ValidationError::field(
                    idx + 1,
                    "subgenre",
                    "a subgenre is needed",
                ));
            }
        }
        Ok(errors)
    }
}

// ── Branches ────────────────────────────────────────────────────────────────

struct Branches;

impl TableLogic for Branches {
    type Row = Branch;

    fn name(&self) -> &'static str {
        "branches"
    }

    fn file(&self) -> &'static str {
        BRANCHES_FILE
    }

    fn title(&self) -> &'static str {
        "Branches"
    }

    fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
        // Row order here is the order the branches are listed in, which is a
        // choice the table makes, so this table is not sortable and rows are
        // dragged into place instead.
        Ok(Schema::new([
            Column::string("code", "Code").width_ch(3),
            Column::string("name", "Name").width_ch(22),
            Column::string("librarian_first", "Librarian").width_ch(8),
            Column::string("librarian_last", "Surname")
                .width_ch(8)
                .datalist("librarian-names"),
            Column::number("staff", "Staff").int_only().width_ch(2),
            // Money, with its currency drawn after it, and each branch's
            // share of the whole as a percentage, which the derivation holds
            // as a fraction.
            Column::number("budget", "Budget")
                .format(Format::money().unit("CAD"))
                .width_ch(9),
            Column::computed("share", "Share", "share")
                .format(Format::percent(1))
                .width_ch(6),
            Column::boolean("open", "Open"),
            Column::map(
                "hours",
                "Hours",
                MapSpec::new("Day", "Hours")
                    .key_options(["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"])
                    .value_options([
                        SelectOption::new("09:00-17:00"),
                        SelectOption::new("12:00-20:00"),
                    ])
                    .allow_new_keys()
                    .allow_new_values(),
            ),
        ])
        .datalist(
            "librarian-names",
            Datalist::from_rows(["librarian_last"], " "),
        )
        .new_row(
            NewRow::new()
                .with("code", "")
                .with("name", "")
                .with("librarian_first", "")
                .with("librarian_last", ""),
        ))
    }

    /// Each branch opens its own page, the same one its card on the front page
    /// opens.
    fn link(&self) -> Option<RowLink> {
        Some(RowLink::new("branch").arg("branch", "code"))
    }

    fn validate(&self, rows: &[Branch], _ctx: &Context) -> Result<Vec<ValidationError>, ApiError> {
        let mut errors = Vec::new();
        for (idx, row) in rows.iter().enumerate() {
            if row.code.trim().is_empty() {
                errors.push(ValidationError::field(
                    idx + 1,
                    "code",
                    "a branch needs a code",
                ));
            }
        }
        Ok(errors)
    }

    /// Each branch's budget as a fraction of every branch's together, left
    /// out where a branch has none.
    fn derive(&self, rows: &[Branch], _ctx: &Context) -> Result<Vec<Value>, ApiError> {
        let total: f64 = rows.iter().filter_map(|b| b.budget).sum();
        Ok(rows
            .iter()
            .map(|b| match b.budget {
                Some(budget) if total > 0.0 => json!({ "share": budget / total }),
                _ => json!({}),
            })
            .collect())
    }
}

// ── Purchases ───────────────────────────────────────────────────────────────

/// What each branch bought in one budget year, in a group of its own under a
/// heading with what it spent, and what every branch spent pinned at the
/// foot, under a summary of the spending and of each branch's share of it.
struct Purchases;

impl Purchases {
    /// The year a page of purchases is about, which the Year parameter has
    /// always settled by the time a hook asks.
    fn year(ctx: &Context) -> Option<i32> {
        ctx.args().get("year")?.parse().ok()
    }
}

impl Purchase {
    /// What the purchase cost, worked out where it was typed as a sum, or
    /// what the transfer valued it at where none is typed, or nothing where
    /// neither is given or what is typed is not a figure or a sum.
    fn spent(&self) -> Option<f64> {
        match &self.cost {
            Some(cost) => cost.value(),
            None => self.valued_at,
        }
    }
}

/// What one purchase may cost before the board has to sign it off.
const SIGN_OFF: f64 = 1000.0;

/// The suppliers a purchase can name in the note on its item.
fn suppliers() -> Vec<SelectOption> {
    vec![
        SelectOption::labelled("longacre", "Longacre Press"),
        SelectOption::labelled("sable", "Sable & Co"),
        SelectOption::labelled("joinery", "Harbour Joinery"),
    ]
}

/// How the example's money reads: two places, grouped, and a refund in the
/// bad tone.
fn money() -> Format {
    Format::money().negative(Tone::Bad)
}

impl TableLogic for Purchases {
    type Row = Purchase;

    fn name(&self) -> &'static str {
        "purchases"
    }

    fn file(&self) -> &'static str {
        PURCHASES_FILE
    }

    fn title(&self) -> &'static str {
        "Purchases"
    }

    /// The budget year, offering each year the file has purchases in, latest
    /// first, and opening on the latest.
    fn params(&self, ctx: &Context) -> Result<Vec<Param>, ApiError> {
        let rows: Vec<Purchase> = ctx.rows(PURCHASES_FILE)?;
        let mut years: Vec<String> = rows.iter().map(|row| row.year.to_string()).collect();
        years.sort_unstable_by(|a, b| b.cmp(a));
        years.dedup();
        let latest = years.first().cloned().unwrap_or_default();
        Ok(vec![Param::select("year", "Year", years).default(latest)])
    }

    fn shows(&self, row: &Purchase, ctx: &Context) -> bool {
        Self::year(ctx) == Some(row.year)
    }

    /// The year's donations, headed with their title, and what each branch
    /// may spend, whose column headers say what it is.
    fn below(&self) -> Vec<Below> {
        vec![
            Below::table("donations").titled(),
            Below::table("allocations"),
        ]
    }

    /// Grouped by branch, which is not a column: the heading says which
    /// branch a group is, and a row is added to a branch through its group.
    /// A new row is bought out of the year on screen. The cost is what the
    /// table is read by, so it is set in bold, and the share of all spending
    /// shades the rows of the branches still open. The item and the cost take
    /// notes, and the supplier and whether it was a gift are kept in the
    /// item's note rather than in columns of their own; the derivation sets
    /// what it says about each cell under `cells`.
    fn schema(&self, ctx: &Context) -> Result<Schema, ApiError> {
        let branches: Vec<Branch> = ctx.optional_rows(BRANCHES_FILE)?;
        let open = branches
            .iter()
            .filter(|branch| branch.open != Some(false))
            .map(|branch| branch.code.clone());
        Ok(Schema::new([
            Column::string("item", "Item").wide().with_notes(),
            Column::select("supplier", "Supplier", suppliers())
                .allow_empty()
                .in_note_of("item"),
            Column::boolean("gift", "Gift").in_note_of("item"),
            Column::amount("cost", "Cost")
                .format(money())
                .width_ch(9)
                .strong()
                .with_notes(),
            Column::computed("share", "Share", "share")
                .format(Format::percent(1))
                .width_ch(6)
                .shaded_within(open),
            Column::date("ordered", "Ordered"),
            Column::date("expected", "Expected").allow_month(),
            Column::boolean("received", "Received"),
        ])
        .group_by("branch")
        .notes_in("notes")
        .cells_from("cells")
        .sortable()
        .new_row(
            NewRow::new()
                .with("item", "")
                .with("year", Self::year(ctx))
                .carry_forward(["ordered"]),
        ))
    }

    fn validate(
        &self,
        rows: &[Purchase],
        _ctx: &Context,
    ) -> Result<Vec<ValidationError>, ApiError> {
        Ok(rows
            .iter()
            .enumerate()
            .flat_map(|(idx, row)| {
                let unnamed = row
                    .item
                    .trim()
                    .is_empty()
                    .then(|| ValidationError::field(idx + 1, "item", "say what was bought"));
                let unworked = (row.cost.is_some() && row.spent().is_none())
                    .then(|| ValidationError::field(idx + 1, "cost", "not a figure or a sum"));
                unnamed.into_iter().chain(unworked)
            })
            .collect())
    }

    /// Each purchase's share of what every branch spent, left out where it
    /// has no cost or nothing was spent, and what is said about its cells: a
    /// cost over what one purchase may cost without the board's sign-off is
    /// in the bad tone; a quote stands in for a cost not yet invoiced; a
    /// purchase passed on from another branch is read-only in every cell; and
    /// the value a transfer sets is shown as its cost.
    fn derive(&self, rows: &[Purchase], _ctx: &Context) -> Result<Vec<Value>, ApiError> {
        let total: f64 = rows.iter().filter_map(Purchase::spent).sum();
        Ok(rows
            .iter()
            .map(|row| {
                let mut derived = match row.spent() {
                    Some(spent) if total > 0.0 => json!({ "share": spent / total }),
                    _ => json!({}),
                };
                let mut cells = BTreeMap::new();
                if row.spent().is_some_and(|spent| spent > SIGN_OFF) {
                    cells.insert(
                        "cost",
                        CellSettings::new().tone(Tone::Bad).note(
                            "Over the 1,000.00 a purchase may cost without the board's sign-off.",
                        ),
                    );
                }
                if let (None, Some(quote)) = (&row.cost, row.quote) {
                    cells.insert(
                        "cost",
                        CellSettings::new()
                            .underlay(quote)
                            .note("Quoted, not yet invoiced."),
                    );
                }
                if let (None, Some(value)) = (&row.cost, row.valued_at) {
                    cells.insert(
                        "cost",
                        CellSettings::new()
                            .figure(value)
                            .note("Valued by the transfer from Central."),
                    );
                }
                if row.transfer == Some(true) {
                    for field in ["item", "cost", "ordered", "expected", "received"] {
                        let settings = cells.remove(field).unwrap_or_default();
                        cells.insert(field, settings.read_only());
                    }
                }
                if !cells.is_empty() {
                    derived["cells"] = json!(cells);
                }
                derived
            })
            .collect())
    }

    /// A group for every branch, in the order the Branches table lists them,
    /// whether or not it has bought anything, so the first purchase of one
    /// that has not can be added. Each heading carries the branch's name, its
    /// code, and what it spent; a closed branch says so, and one with no
    /// budget notes that what it spent was spent without one.
    ///
    /// Above the table, a card of what was spent, one of what has not arrived
    /// yet, and one of what the year's donations came to, read from the
    /// Donations table below, a small table of each branch's share of the
    /// spending, and another, in a row of its own, of what went to each supplier.
    /// Where `LIBRARY_DOCK` is set, the cards are docked at the foot of the
    /// window instead.
    fn overview(&self, rows: &[Purchase], ctx: &Context) -> Result<Overview, ApiError> {
        let branches: Vec<Branch> = ctx.optional_rows(BRANCHES_FILE)?;
        let spent = |code: Option<&str>| -> f64 {
            rows.iter()
                .filter(|row| code.is_none_or(|code| row.branch == code))
                .filter_map(Purchase::spent)
                .sum()
        };
        let total = spent(None);
        let waiting: Vec<&Purchase> = rows
            .iter()
            .filter(|row| row.received != Some(true))
            .collect();
        let on_order: f64 = waiting.iter().filter_map(|row| row.spent()).sum();
        let year = Self::year(ctx);
        let donated: f64 = ctx
            .optional_rows::<Donation>(DONATIONS_FILE)?
            .iter()
            .filter(|row| Some(row.year) == year)
            .filter_map(|row| row.amount.as_ref().and_then(Amount::value))
            .sum();
        let in_cad = || money().unit("CAD");

        // A branch's name may wrap, so the table fits a phone.
        let by_branch = Section::new([
            Column::string("branch", "Branch").wide(),
            Column::number("spent", "Spent").format(money()),
            Column::number("share", "Share of all spending").format(Format::percent(1)),
        ])
        .rows(branches.iter().map(|branch| {
            let here = spent(Some(&branch.code));
            // A share of nothing is no share at all, and is left empty.
            let share = (total > 0.0).then_some(here / total);
            json!({ "branch": branch.name, "spent": here, "share": share })
        }))?;

        // A row of its own, beneath the branches.
        let by_supplier = Section::new([
            Column::string("supplier", "Supplier").wide(),
            Column::number("spent", "Spent").format(money()),
        ])
        .rows(
            suppliers()
                .iter()
                .map(|option| (option.value.as_str(), option.label.as_deref()))
                .chain([("", Some("Not recorded"))])
                .map(|(code, label)| {
                    let here: f64 = rows
                        .iter()
                        .filter(|row| row.supplier == code)
                        .filter_map(Purchase::spent)
                        .sum();
                    json!({ "supplier": label.unwrap_or(code), "spent": here })
                }),
        )?;

        let overview =
            Overview::new()
                .groups(branches.iter().map(|branch| {
                    let mut group = RowGroup::new(&branch.code, &branch.name)
                        .fact(&branch.code)
                        .value("cost", spent(Some(&branch.code)));
                    if branch.open == Some(false) {
                        group = group.fact("closed");
                    }
                    if branch.budget.is_none() {
                        group = group.note("unbudgeted");
                    }
                    group
                }))
                .footer(Footer::new("All branches").value("cost", total))
                // What was spent is read against the budgets, which the front
                // page's cards carry.
                .card(
                    Card::new("Spent")
                        .figure(total, in_cad())
                        .link(ViewLink::new("all-branches")),
                )
                .card(Card::new("On order").figure(on_order, in_cad()).subtitle(
                    match waiting.len() {
                        1 => "1 purchase not yet received".to_string(),
                        n => format!("{n} purchases not yet received"),
                    },
                ))
                .card(Card::new("Donated").figure(donated, in_cad()))
                .section(by_branch)
                .new_section_row()
                .section(by_supplier);
        Ok(if std::env::var_os("LIBRARY_DOCK").is_some() {
            overview.dock_cards()
        } else {
            overview
        })
    }
}

// ── Donations and Allocations, below Purchases ──────────────────────────────

/// The gifts towards one year's purchases, drawn below Purchases on its page
/// and asked the year that page is.
struct Donations;

impl TableLogic for Donations {
    type Row = Donation;

    fn name(&self) -> &'static str {
        "donations"
    }

    fn file(&self) -> &'static str {
        DONATIONS_FILE
    }

    fn title(&self) -> &'static str {
        "Donations"
    }

    fn in_switcher(&self) -> bool {
        false
    }

    fn shows(&self, row: &Donation, ctx: &Context) -> bool {
        Purchases::year(ctx) == Some(row.year)
    }

    fn schema(&self, ctx: &Context) -> Result<Schema, ApiError> {
        Ok(Schema::new([
            Column::string("donor", "Donor").width_ch(24),
            Column::date("given", "Given").without_calendar(),
            Column::amount("amount", "Amount")
                .format(money())
                .width_ch(9)
                .with_notes(),
        ])
        .notes_in("notes")
        .new_row(
            NewRow::new()
                .with("donor", "")
                .with("year", Purchases::year(ctx)),
        ))
    }

    fn validate(
        &self,
        rows: &[Donation],
        _ctx: &Context,
    ) -> Result<Vec<ValidationError>, ApiError> {
        Ok(rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.donor.trim().is_empty())
            .map(|(idx, _)| ValidationError::field(idx + 1, "donor", "say who gave it"))
            .collect())
    }
}

/// What each branch may spend in one year, against what its purchases on the
/// page above come to, which it reads through the context and so follows a
/// cost as it is typed there. Its rows are the budgeted branches, set in the
/// file, so only what each may spend is edited on the page.
struct Allocations;

impl TableLogic for Allocations {
    type Row = Allocation;

    fn name(&self) -> &'static str {
        "allocations"
    }

    fn file(&self) -> &'static str {
        ALLOCATIONS_FILE
    }

    fn title(&self) -> &'static str {
        "Allocations"
    }

    fn in_switcher(&self) -> bool {
        false
    }

    fn shows(&self, row: &Allocation, ctx: &Context) -> bool {
        Purchases::year(ctx) == Some(row.year)
    }

    fn schema(&self, ctx: &Context) -> Result<Schema, ApiError> {
        let branches: Vec<Branch> = ctx.optional_rows(BRANCHES_FILE)?;
        let options: Vec<SelectOption> = branches
            .iter()
            .map(|b| SelectOption::labelled(&b.code, &b.name))
            .collect();
        Ok(Schema::new([
            Column::select("branch", "Branch", options).read_only(),
            Column::number("amount", "Allocated")
                .format(Format::money())
                .width_ch(9),
            Column::computed("spent", "Spent", "spent").format(money()),
            Column::computed("remaining", "Remaining", "remaining").format(money()),
        ])
        .fixed_order()
        .fixed_rows())
    }

    fn validate(
        &self,
        _rows: &[Allocation],
        _ctx: &Context,
    ) -> Result<Vec<ValidationError>, ApiError> {
        Ok(Vec::new())
    }

    fn derive(&self, rows: &[Allocation], ctx: &Context) -> Result<Vec<Value>, ApiError> {
        let year = Purchases::year(ctx);
        let purchases: Vec<Purchase> = ctx.optional_rows(PURCHASES_FILE)?;
        Ok(rows
            .iter()
            .map(|row| {
                let spent: f64 = purchases
                    .iter()
                    .filter(|p| Some(p.year) == year && p.branch == row.branch)
                    .filter_map(Purchase::spent)
                    .sum();
                let remaining = row.amount.map(|amount| amount - spent);
                json!({ "spent": spent, "remaining": remaining })
            })
            .collect())
    }
}

// ── The On loan view ────────────────────────────────────────────────────────

/// What is out on loan from one branch, in two sections: the books still
/// within their time, and the ones past it.
///
/// A view computes its rows rather than storing them, so nothing here is in a
/// file: the counts, the days, and which section a book falls into are worked
/// out per request from the tables the example already ships. The due dates
/// are fixed in the data, so as real time passes more of them fall overdue,
/// which is what an example of an overdue list should do.
struct OnLoan;

/// Days since 1970-01-01 for a `YYYY-MM-DD` date, or nothing for text that is
/// not one. Howard Hinnant's civil-days algorithm, which needs no calendar
/// library and no dependency.
fn days_from_civil(date: &str) -> Option<i64> {
    let mut parts = date.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }

    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// The `YYYY-MM-DD` date `days` days after 1970-01-01, which is the inverse of
/// `days_from_civil` and the other half of the same algorithm.
fn civil_from_days(days: i64) -> String {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn today() -> i64 {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    seconds / 86_400
}

impl OnLoan {
    fn branches(ctx: &Context) -> Result<Vec<Branch>, ApiError> {
        ctx.optional_rows(BRANCHES_FILE)
    }

    /// The columns both sections show. They are the same in each, so the two
    /// line up; a section that wanted a column of its own would say so here.
    fn columns() -> Vec<Column> {
        vec![
            Column::string("title", "Title").width_ch(30).href("link"),
            Column::string("author", "Author").width_ch(18),
            Column::string("due", "Due").width_ch(10),
            Column::number("days", "Days")
                .format(Format::fixed(0).unit("days"))
                .width_ch(4),
        ]
    }

    fn row(book: &Book, days: i64) -> Loan {
        Loan {
            title: book.title.clone(),
            author: format!("{} {}", book.author_first, book.author_last)
                .trim()
                .to_string(),
            due: if book.due.is_empty() {
                "—".to_string()
            } else {
                book.due.clone()
            },
            days: days.abs(),
            link: book.link.clone(),
        }
    }

    /// A list of options with "any of them" in front of it, whose value is
    /// empty. Choosing it clears the parameter, which is an answer of its own.
    fn any<'a>(label: &str, values: impl IntoIterator<Item = &'a str>) -> Vec<SelectOption> {
        std::iter::once(SelectOption::labelled("", label))
            .chain(values.into_iter().map(SelectOption::from))
            .collect()
    }
}

/// A row of either section. A view hands over its own type, so the shape of a
/// row is written down once here rather than assembled field by field.
#[derive(Serialize)]
struct Loan {
    title: String,
    author: String,
    due: String,
    days: i64,
    link: String,
}

impl ViewLogic for OnLoan {
    fn name(&self) -> &'static str {
        "on-loan"
    }

    fn title(&self) -> &'static str {
        "On loan"
    }

    fn params(&self, ctx: &Context, asked: &ViewArgs) -> Result<Vec<Param>, ApiError> {
        let branches = Self::branches(ctx)?;
        let options: Vec<SelectOption> = branches
            .iter()
            .map(|b| SelectOption::labelled(&b.code, &b.name))
            .collect();
        let first = branches.first().map(|b| b.code.clone()).unwrap_or_default();

        // A genre and one of its subgenres. The second list follows the first
        // one's answer, which is why `params` is told what was asked before
        // anything is settled. A subgenre belonging to the genre chosen last
        // time is no answer to the question being asked now, and falls back to
        // every subgenre of the genre chosen this time.
        let genres: Vec<Genre> = ctx.optional_rows(GENRES_FILE)?;
        let mut named: Vec<&str> = genres.iter().map(|g| g.genre.as_str()).collect();
        named.sort_unstable();
        named.dedup();

        let chosen = asked.get_or("genre", "");
        let mut subgenres: Vec<&str> = genres
            .iter()
            .filter(|g| g.genre == chosen)
            .map(|g| g.subgenre.as_str())
            .collect();
        subgenres.sort_unstable();

        Ok(vec![
            Param::select("branch", "Branch", options).default(first),
            Param::select("genre", "Genre", Self::any("Every genre", named)).default(""),
            Param::select(
                "subgenre",
                "Subgenre",
                Self::any("Every subgenre", subgenres),
            )
            .default(""),
            Param::string("author", "Author"),
        ])
    }

    fn render(&self, args: &ViewArgs, ctx: &Context) -> Result<ViewData, ApiError> {
        let books: Vec<Book> = ctx.optional_rows(BOOKS_FILE)?;
        let branches = Self::branches(ctx)?;
        let code = args.get_or("branch", "");
        let branch = branches.iter().find(|b| b.code == code);
        let named = branch.map(|b| b.name.as_str()).unwrap_or(code);

        let genre = args.get_or("genre", "");
        let subgenre = args.get_or("subgenre", "");
        let author = args.get_or("author", "").trim().to_lowercase();

        // The books this branch holds that answer the rest of the question,
        // whether they are out or not. A parameter left empty asks nothing.
        let held: Vec<&Book> = books
            .iter()
            .filter(|b| b.shelved.contains_key(code))
            .filter(|b| genre.is_empty() || b.genre == genre)
            .filter(|b| subgenre.is_empty() || b.subgenre == subgenre)
            .filter(|b| {
                author.is_empty()
                    || format!("{} {}", b.author_first, b.author_last)
                        .to_lowercase()
                        .contains(&author)
            })
            .collect();

        let now = today();
        let mut out = Vec::new();
        let mut overdue = Vec::new();
        for book in held.iter().filter(|b| b.lent.unwrap_or(false)) {
            let days = days_from_civil(&book.due).map(|due| now - due).unwrap_or(0);
            if days > 0 {
                overdue.push(OnLoan::row(book, days));
            } else {
                out.push(OnLoan::row(book, days));
            }
        }

        let lent = out.len() + overdue.len();
        let books = |n: usize| Format::fixed(0).unit(if n == 1 { "book" } else { "books" });
        Ok(ViewData::new()
            .note(format!(
                "{lent} of {} book(s) at {named} are out on loan. A title links to its catalogue entry.",
                held.len()
            ))
            .card(Card::new("Out").figure(out.len() as f64, books(out.len())))
            .card(Card::new("Overdue").figure(overdue.len() as f64, books(overdue.len())))
            .section(
                Section::new(OnLoan::columns())
                    .heading("Out")
                    .note("Days left before they are due.")
                    .rows(out)?,
            )
            .section(
                Section::new(OnLoan::columns())
                    .heading("Overdue")
                    .note("Days past due. Chase these.")
                    .rows(overdue)?,
            ))
    }
}

// ── The Spending view, a year of each branch's spending by month ────────────

/// What each branch with a budget spends in each month of the year of the latest
/// purchase: what it bought, from the Purchases table, and its standing costs,
/// worked out from its budget. The months after that purchase are estimates. Each branch is a frozen section, wide enough to scroll sideways
/// on a phone, and the year's figures are cards docked at the foot of the
/// window.
struct Spending;

/// The standing costs, each a share of a branch's budget spent every month.
const STANDING: [(&str, &str, f64); 5] = [
    ("periodicals", "Periodicals", 0.020),
    ("binding", "Binding", 0.012),
    ("repairs", "Repairs", 0.008),
    ("utilities", "Utilities", 0.015),
    ("events", "Events", 0.010),
];

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

impl Spending {
    fn columns() -> Vec<Column> {
        let figure = |field: &str, label: &str| Column::number(field, label).format(money());
        let mut columns = vec![
            Column::string("month", "Month"),
            figure("purchases", "Purchases"),
        ];
        columns.extend(
            STANDING
                .iter()
                .map(|(field, label, _)| figure(field, label)),
        );
        columns.push(figure("total", "Total"));
        columns.push(figure("to_date", "Year to date"));
        columns
    }
}

impl ViewLogic for Spending {
    fn name(&self) -> &'static str {
        "spending"
    }

    fn title(&self) -> &'static str {
        "Spending"
    }

    fn render(&self, _args: &ViewArgs, ctx: &Context) -> Result<ViewData, ApiError> {
        let branches: Vec<Branch> = ctx.optional_rows(BRANCHES_FILE)?;
        let purchases: Vec<Purchase> = ctx.optional_rows(PURCHASES_FILE)?;
        // The latest purchase is what says how far the records go, so the page
        // reads the same whenever it is opened.
        let latest = purchases
            .iter()
            .map(|p| p.ordered.as_str())
            .filter(|ordered| days_from_civil(ordered).is_some())
            .max()
            .map_or_else(|| civil_from_days(today()), str::to_string);
        let year = &latest[..4];
        let last_month: usize = latest[5..7].parse().unwrap_or(12);

        let mut data = ViewData::new().note(format!(
            "Each branch's spending in {year}, by month. The months after the latest purchase are estimates."
        ));
        let (mut spent, mut forecast, mut budgets) = (0.0, 0.0, 0.0);
        for (k, branch) in branches.iter().enumerate() {
            let Some(budget) = branch.budget else {
                continue;
            };
            budgets += budget;
            let mut to_date = 0.0;
            let mut rows = Vec::new();
            for (m, month) in MONTHS.iter().enumerate() {
                let prefix = format!("{year}-{:02}", m + 1);
                let bought: Vec<&Purchase> = purchases
                    .iter()
                    .filter(|p| p.branch == branch.code && p.ordered.starts_with(&prefix))
                    .collect();
                let mut row = json!({ "month": format!("{month} {year}") });
                let mut total = 0.0;
                if !bought.is_empty() {
                    let cost: f64 = bought.iter().filter_map(|p| p.spent()).sum();
                    total += cost;
                    row["purchases"] = json!(cost);
                    let items: Vec<&str> = bought.iter().map(|p| p.item.as_str()).collect();
                    row["notes"] = json!({ "purchases": items.join("\n") });
                }
                // Each standing cost wanders a little from month to month.
                for (j, (field, _, share)) in STANDING.iter().enumerate() {
                    let wobble = ((m * 7 + j * 3 + k * 5) % 9) as f64 - 4.0;
                    let cost = (budget * share * (1.0 + wobble / 50.0) * 100.0).round() / 100.0;
                    total += cost;
                    row[*field] = json!(cost);
                }
                if m == 11 {
                    row["notes"]["events"] =
                        json!("Winter reading night, with a\nstoryteller and cocoa.");
                }
                to_date += total;
                row["total"] = json!(total);
                row["to_date"] = json!(to_date);
                if m + 1 > last_month {
                    row["forecast"] = json!(true);
                    forecast += total;
                } else {
                    spent += total;
                }
                rows.push(row);
            }
            data = data.section(
                Section::new(Spending::columns())
                    .heading(&branch.name)
                    .freeze()
                    .estimate_by("forecast")
                    .notes_in("notes")
                    .rows(rows)?,
            );
        }

        let in_cad = || money().unit("CAD");
        Ok(data
            .card(Card::new("Spent").figure(spent, in_cad()))
            .card(Card::new("Still to spend").figure(forecast, in_cad()))
            .card(Card::new("Budget").figure(budgets, in_cad()))
            .card(Card::new("Left at year end").figure(budgets - spent - forecast, in_cad()))
            .dock_cards())
    }
}

// ── The Branches view, which is a card per branch ────────────────────────────

/// Every branch as a card, grouped by whether it is open.
///
/// A card is what a view answers with when the question is "how do these things
/// stand" rather than "what are the values of these fields": there are no
/// columns here, and each card says how one branch stands, what it is called,
/// and two counts, with the whole card a link to the branch's own page.
struct BranchCards;

/// How many of the books a branch holds, and how many of those are out.
fn shelf_counts(books: &[Book], code: &str) -> (usize, usize) {
    let here: Vec<&Book> = books
        .iter()
        .filter(|b| b.shelved.contains_key(code))
        .collect();
    let out = here.iter().filter(|b| b.lent.unwrap_or(false)).count();
    (here.len(), out)
}

fn librarian(branch: &Branch) -> String {
    format!("{} {}", branch.librarian_first, branch.librarian_last)
        .trim()
        .to_string()
}

impl ViewLogic for BranchCards {
    fn name(&self) -> &'static str {
        "all-branches"
    }

    fn title(&self) -> &'static str {
        "All branches"
    }

    fn render(&self, _args: &ViewArgs, ctx: &Context) -> Result<ViewData, ApiError> {
        let branches: Vec<Branch> = ctx.optional_rows(BRANCHES_FILE)?;
        let books: Vec<Book> = ctx.optional_rows(BOOKS_FILE)?;

        let card = |branch: &Branch| {
            let (here, out) = shelf_counts(&books, &branch.code);
            let open = branch.open.unwrap_or(false);
            let mut card = Card::new(branch.name.as_str())
                .status(if open {
                    Status::new("Open", Tone::Good)
                } else {
                    // A shut branch is a fact about it rather than a fault, so
                    // it is neutral—which is also what reads quieter.
                    Status::new("Shut", Tone::Neutral)
                })
                .identifier(branch.code.as_str())
                .subtitle(format!(
                    "{}, {} staff",
                    librarian(branch),
                    branch.staff.unwrap_or(0)
                ))
                .row("Books here", here)
                .row("Out on loan", out)
                .link(ViewLink::new("branch").arg("branch", &branch.code));
            // What a branch may spend is the number its card is about, where
            // it has a budget at all.
            if let Some(budget) = branch.budget {
                card = card.figure(budget, Format::money().unit("CAD"));
            }
            if branch.hours.is_empty() {
                card = card.sentence(
                    "No opening hours are recorded, so nothing here says when it can be visited.",
                );
            }
            card
        };

        let group = |heading: &str, open: bool| {
            CardGroup::new(heading).cards(
                branches
                    .iter()
                    .filter(|b| b.open.unwrap_or(false) == open)
                    .map(&card),
            )
        };

        Ok(ViewData::new()
            .note("A card is a branch. Open one for what it holds and what is out.")
            .group(group("Open", true))
            .group(group("Shut", false)))
    }
}

// ── The Branch view, which is one branch in detail ───────────────────────────

/// One branch: what it has out, what is on its shelves, and when it is open.
///
/// It is reached from a card rather than from the switcher, so its one
/// parameter is hidden: the page draws no control for it, and the card's link
/// is what answers it. The parameter is a select all the same, so a link to a
/// branch that has since gone falls back to the first one rather than to a page
/// about nothing.
struct BranchDetail;

impl BranchDetail {
    /// The books a branch holds, best rated first, which is the order the
    /// numbered section is a ranking in.
    fn by_rating<'a>(books: &'a [Book], code: &str, lent: bool) -> Vec<&'a Book> {
        let mut held: Vec<&Book> = books
            .iter()
            .filter(|b| b.shelved.contains_key(code) && b.lent.unwrap_or(false) == lent)
            .collect();
        held.sort_by(|a, b| {
            b.rating
                .unwrap_or(0.0)
                .total_cmp(&a.rating.unwrap_or(0.0))
                .then_with(|| a.title.cmp(&b.title))
        });
        held
    }

    /// What a form asks before a book goes out. The four one-line kinds of field
    /// are here, and the multi-line kind is on the Book page: these are the
    /// pages the bundle's form controls are developed against.
    fn loan_form(title: &str) -> Form {
        Form::new("lend-a-book")
            .arg("title", title)
            .field(Field::text("borrower", "Borrower"))
            .field(Field::number("days", "Days out").default(21))
            .field(Field::date("from", "Date lent").default(civil_from_days(today())))
            .field(
                Field::one_of(
                    "condition",
                    "Condition it left in",
                    ["As new", "Good", "Worn"],
                )
                .default("Good"),
            )
    }
}

impl ViewLogic for BranchDetail {
    fn name(&self) -> &'static str {
        "branch"
    }

    fn title(&self) -> &'static str {
        "Branch"
    }

    /// This page is about one branch, and which one arrives through a card's
    /// link. A switcher entry for it would open whichever branch the parameter
    /// happens to default to, which is nobody's question.
    fn in_switcher(&self) -> bool {
        false
    }

    fn params(&self, ctx: &Context, _asked: &ViewArgs) -> Result<Vec<Param>, ApiError> {
        let branches: Vec<Branch> = ctx.optional_rows(BRANCHES_FILE)?;
        let codes: Vec<SelectOption> = branches
            .iter()
            .map(|b| SelectOption::labelled(&b.code, &b.name))
            .collect();
        let first = branches.first().map(|b| b.code.clone()).unwrap_or_default();
        Ok(vec![
            Param::select("branch", "Branch", codes)
                .default(first)
                .hidden(),
        ])
    }

    fn render(&self, args: &ViewArgs, ctx: &Context) -> Result<ViewData, ApiError> {
        let branches: Vec<Branch> = ctx.optional_rows(BRANCHES_FILE)?;
        let books: Vec<Book> = ctx.optional_rows(BOOKS_FILE)?;
        let code = args.get_or("branch", "");
        let branch = branches
            .iter()
            .find(|b| b.code == code)
            .ok_or_else(|| ApiError::new(404, format!("no branch has the code \"{code}\"")))?;

        let (here, out) = shelf_counts(&books, code);
        let now = today();

        // What is out, with how it stands against its due date. A row's own
        // link is the catalogue entry, and one book's link is a `javascript:`
        // URL, which the page shows as text rather than following.
        let mut lent = DetailSection::main("Out on loan");
        for book in BranchDetail::by_rating(&books, code, true) {
            let late = days_from_civil(&book.due).map(|due| now - due);
            let mut row = DetailRow::new(book.title.as_str()).link(book.link.as_str());
            if !book.due.is_empty() {
                row = row.fact(format!("due {}", book.due));
            }
            row = match late {
                Some(days) if days > 0 => row.fact(format!("{days} day(s) late")),
                Some(days) => row.fact(format!("{} day(s) to go", -days)),
                None => row.note("No due date is recorded."),
            };
            lent = lent.row(
                row.button(Button::disabled("Chase the borrower", "Not built yet"))
                    .button(Button::undoable(
                        "Mark returned",
                        Undoable::new("return-a-book", format!("Marked {} returned.", book.title))
                            .arg("title", book.title.as_str()),
                    )),
            );
        }
        if out == 0 {
            lent = lent.note("Everything this branch holds is on the shelf.");
        }

        // What can go out, ranked. Lending is what the row is for, so that
        // button is gold; withdrawing a book writes too, and is drawn plain.
        let mut shelf = DetailSection::main("On the shelf")
            .numbered()
            .note("Best rated first.");
        let shelved = BranchDetail::by_rating(&books, code, false);
        for book in shelved.iter().filter(|b| !b.withdrawn.unwrap_or(false)) {
            let mut row = DetailRow::new(book.title.as_str());
            if let Some(rating) = book.rating {
                row = row.fact(format!("rated {rating}"));
            }
            if let Some(year) = book.year {
                row = row.fact(year);
            }
            if !book.notes.trim().is_empty() {
                row = row.note(book.notes.as_str());
            }
            shelf = shelf.row(
                row.button(Button::link("Catalogue", book.link.as_str()))
                    .button(Button::form(
                        "Lend it out",
                        BranchDetail::loan_form(&book.title),
                    ))
                    .button(Button::undoable(
                        "Withdraw",
                        Undoable::new("withdraw-book", format!("Withdrew {}.", book.title))
                            .arg("title", book.title.as_str())
                            .secondary(),
                    )),
            );
        }
        if here == out {
            shelf = shelf.note("Nothing this branch holds is on the shelf today.");
        }

        let mut hours = DetailSection::side("When it is open").collapsed_on_phone();
        for (day, open) in &branch.hours {
            hours = hours.row(DetailRow::new(day.as_str()).fact(open.as_str()));
        }
        if branch.hours.is_empty() {
            hours = hours.note("No hours are recorded for this branch.");
        }

        // A count per genre, which is a section of facts rather than of things
        // to do, so it sits beside the page rather than in it.
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for book in books.iter().filter(|b| b.shelved.contains_key(code)) {
            *counts.entry(book.genre.as_str()).or_default() += 1;
        }
        let mut genres = DetailSection::side("Genres here");
        for (genre, count) in counts {
            genres = genres.row(DetailRow::new(genre).fact(count));
        }

        Ok(ViewData::new().detail(
            Detail::new(branch.name.as_str())
                .status(if branch.open.unwrap_or(false) {
                    Status::new("Open", Tone::Good)
                } else {
                    Status::new("Shut", Tone::Neutral)
                })
                .subtitle(format!(
                    "{}, {} staff, {here} book(s) here, {out} out",
                    librarian(branch),
                    branch.staff.unwrap_or(0)
                ))
                .back(ViewLink::new("all-branches"))
                .section(lent)
                .section(shelf)
                .section(hours)
                .section(genres),
        ))
    }

    /// Which action was asked for. `View::handle_action` lets through only
    /// a name a button on this page offers, so the arm at the end is unreachable; it is
    /// written all the same, because a page with two actions on it decides
    /// between them here and that is what a consumer copies.
    fn act(
        &self,
        name: &str,
        fields: &Fields,
        args: &ViewArgs,
        ctx: &Context,
    ) -> Result<String, ApiError> {
        match name {
            "lend-a-book" => BranchDetail::lend(fields, args, ctx),
            "return-a-book" => BranchDetail::mark_returned(args, ctx),
            "withdraw-book" => BranchDetail::withdraw(args, ctx),
            _ => Err(ApiError::new(
                404,
                format!("this page has no action called \"{name}\""),
            )),
        }
    }
}

impl BranchDetail {
    /// Lend a book out: mark it lent, work out when it is due back, and write
    /// the loan into the row's notes.
    ///
    /// The note is the loan's, so it replaces whatever the row said. An example
    /// that appended would grow its own committed data file every time the
    /// action was tried.
    fn lend(fields: &Fields, args: &ViewArgs, ctx: &Context) -> Result<String, ApiError> {
        let borrower = fields.text("borrower");
        let days = fields.integer("days")?;
        let from = fields.date("from")?;
        let condition = fields.text("condition").to_lowercase();

        if borrower.is_empty() {
            return Err(ApiError::bad_request("a loan needs a borrower"));
        }
        if days < 1 {
            return Err(ApiError::bad_request("a loan is at least one day long"));
        }
        let start = days_from_civil(from).ok_or_else(|| {
            ApiError::bad_request(format!("{from} is not a date in the calendar"))
        })?;
        let due = civil_from_days(start + days);

        change_book(args, ctx, |book| {
            if book.lent.unwrap_or(false) {
                return Err(format!("\"{}\" is already out", book.title));
            }
            book.lent = Some(true);
            book.due = due.clone();
            book.notes = format!("Lent to {borrower} on {from}, {condition}.");
            Ok(format!(
                "\"{}\" is out to {borrower} until {due}.",
                book.title
            ))
        })
    }

    /// Put a lent book back on the shelf, which ends the loan the note was
    /// about.
    fn mark_returned(args: &ViewArgs, ctx: &Context) -> Result<String, ApiError> {
        change_book(args, ctx, |book| {
            if !book.lent.unwrap_or(false) {
                return Err(format!("\"{}\" is not out", book.title));
            }
            book.lent = Some(false);
            book.due.clear();
            book.notes.clear();
            Ok(format!("\"{}\" is back on the shelf.", book.title))
        })
    }

    /// Take a book out of the collection. It stays in the table as a record.
    fn withdraw(args: &ViewArgs, ctx: &Context) -> Result<String, ApiError> {
        change_book(args, ctx, |book| {
            if book.withdrawn.unwrap_or(false) {
                return Err(format!("\"{}\" is already withdrawn", book.title));
            }
            book.withdrawn = Some(true);
            Ok(format!("\"{}\" is withdrawn.", book.title))
        })
    }
}

/// Change the book the action's `title` argument names and write the table
/// back. What `change` refuses is a 400 carrying its reason.
///
/// The write is the one a table's save makes: the rows are read through the
/// same context the page was rendered from, the table's own `serialize`
/// turns them back into JSONL, and `Context::write` replaces the file
/// through a temporary one. The rows are validated first and a write that
/// would leave an error is refused, because an action has no cell to show the
/// error beside.
fn change_book(
    args: &ViewArgs,
    ctx: &Context,
    change: impl FnOnce(&mut Book) -> Result<String, String>,
) -> Result<String, ApiError> {
    let title = args.get_or("title", "");
    let mut books: Vec<Book> = ctx.rows(BOOKS_FILE)?;
    let book = books
        .iter_mut()
        .find(|b| b.title == title)
        .ok_or_else(|| ApiError::bad_request(format!("no book is called \"{title}\"")))?;
    let sentence = change(book).map_err(ApiError::bad_request)?;

    let problems = Books.validate(&books, ctx)?;
    if let Some(first) = problems.first() {
        return Err(ApiError::bad_request(format!(
            "the change would leave row {} in a state the table refuses: {}",
            first.line, first.message
        )));
    }

    let text = Books
        .serialize(&books)
        .map_err(|e| ApiError::server(format!("could not serialize {BOOKS_FILE}: {e}")))?;
    ctx.write(BOOKS_FILE, &text)?;
    Ok(sentence)
}

// ── The Book view, which is one book in detail ───────────────────────────────

/// One book, who wrote it, and what is written inside its cover.
///
/// It is reached from a row of the Books table, whose link answers its one
/// parameter with the row's title, so the parameter is hidden and the view is
/// not in the switcher. It names no way back of its own: the page goes back to
/// the table it was reached from.
///
/// Its one action writes the inscription, in a form that opens in a panel: a
/// box of several lines, filled with the inscription the book has or a draft
/// of one where it has none, which can be copied as well as saved.
struct BookDetail;

impl ViewLogic for BookDetail {
    fn name(&self) -> &'static str {
        "book"
    }

    fn title(&self) -> &'static str {
        "Book"
    }

    fn in_switcher(&self) -> bool {
        false
    }

    fn params(&self, _ctx: &Context, _asked: &ViewArgs) -> Result<Vec<Param>, ApiError> {
        Ok(vec![Param::string("title", "Title").hidden()])
    }

    fn render(&self, args: &ViewArgs, ctx: &Context) -> Result<ViewData, ApiError> {
        let books: Vec<Book> = ctx.optional_rows(BOOKS_FILE)?;
        let title = args.get_or("title", "");
        let book = books
            .iter()
            .find(|b| b.title == title)
            .ok_or_else(|| ApiError::new(404, format!("no book is called \"{title}\"")))?;

        let author = format!("{} {}", book.author_first, book.author_last);
        let author = match author.trim() {
            "" => "No author is recorded",
            named => named,
        };
        let inside = if book.inscription.is_empty() {
            DetailRow::new("Nothing is written inside the cover")
        } else {
            let lines = book.inscription.lines().count();
            DetailRow::new(book.inscription.lines().next().unwrap_or(""))
                .fact(format!("{lines} line{}", if lines == 1 { "" } else { "s" }))
        };
        let draft = if book.inscription.is_empty() {
            format!("For whoever borrows this next,\n\nwith the good wishes of\n{author}")
        } else {
            book.inscription.clone()
        };
        let inside = inside.button(Button::form(
            "Write the inscription",
            Form::new("write-inscription")
                // The row is titled with the inscription's first line, which a
                // save changes, so the form says which row it is by argument:
                // an open panel and a kept draft follow the row through that.
                .arg("inside", book.title.as_str())
                .in_panel()
                .heading(format!("Inscription in \"{}\"", book.title))
                .field(
                    Field::multiline("inscription", "Inscription")
                        .default(draft)
                        .copyable(),
                ),
        ));

        Ok(ViewData::new().detail(
            Detail::new(book.title.as_str())
                .section(DetailSection::main("Written by").row(DetailRow::new(author)))
                .section(DetailSection::main("Inside the cover").row(inside)),
        ))
    }

    /// Write the inscription exactly as it stands in the box, line breaks and
    /// spacing included, which is why it is read with `get` rather than the
    /// trimming `text`. An empty box clears it.
    fn act(
        &self,
        _name: &str,
        fields: &Fields,
        args: &ViewArgs,
        ctx: &Context,
    ) -> Result<String, ApiError> {
        let inscription = fields.get("inscription").unwrap_or("");

        change_book(args, ctx, |book| {
            book.inscription = inscription.to_string();
            Ok(if inscription.is_empty() {
                format!(
                    "\"{}\" has nothing written inside the cover now.",
                    book.title
                )
            } else {
                format!("The inscription in \"{}\" is written.", book.title)
            })
        })
    }
}

// ── The app ─────────────────────────────────────────────────────────────────

struct Library {
    books: Books,
    genres: Genres,
    branches: Branches,
    purchases: Purchases,
    donations: Donations,
    allocations: Allocations,
    on_loan: OnLoan,
    spending: Spending,
    branch_cards: BranchCards,
    branch_detail: BranchDetail,
    book_detail: BookDetail,
}

impl App for Library {
    fn name(&self) -> &str {
        "Library"
    }

    fn subtitle(&self) -> Option<&str> {
        Some("Example")
    }

    fn tables(&self) -> Vec<&dyn Table> {
        vec![
            &self.books,
            &self.genres,
            &self.branches,
            &self.purchases,
            &self.donations,
            &self.allocations,
        ]
    }

    fn views(&self) -> Vec<&dyn View> {
        vec![
            &self.branch_cards,
            &self.branch_detail,
            &self.book_detail,
            &self.on_loan,
            &self.spending,
        ]
    }

    /// A catalogue kept elsewhere, which the top bar offers beside the
    /// books.
    fn links(&self) -> Vec<Link> {
        vec![Link::new(
            "catalogue",
            "Catalogue",
            "https://openlibrary.org/",
        )]
    }

    /// The top bar goes by subject rather than by kind: the branches, what
    /// they bought and spent, then what is out on loan, the books themselves,
    /// and the catalogue.
    fn switcher(&self) -> Vec<&'static str> {
        vec![
            "all-branches",
            "branches",
            "purchases",
            "spending",
            "on-loan",
            "books",
            "catalogue",
        ]
    }

    /// The reading happens on the views, so one of them is what a bare address
    /// opens; the tables are where the typing happens.
    fn front(&self) -> Front {
        Front::View("all-branches")
    }

    /// A repository keeping its tables in git would pull here, commit after a
    /// write, and pull when the page is opened. The example keeps no history,
    /// so each hook says on stderr that it was called, which is how someone
    /// running it with `--api-only` sees them fire.
    fn before_write(&self, _ctx: &Context) {
        eprintln!("library: about to write");
    }

    /// Every write answers with `LIBRARY_NOTICE`, where it is set, so the
    /// sentence a failed push would put beside the time of the last save can
    /// be looked at without a push to fail.
    fn after_write(&self, _ctx: &Context, written: &Written<'_>) -> Option<String> {
        let files = written.files().collect::<Vec<_>>().join(", ");
        match written.action() {
            Some((view, action)) => eprintln!("library: {view}/{action} wrote {files}"),
            None => eprintln!("library: wrote {files}"),
        }
        std::env::var("LIBRARY_NOTICE").ok()
    }

    fn page_opened(&self, _ctx: &Context) {
        eprintln!("library: the page was opened");
    }
}

#[derive(Parser)]
#[command(name = "library", about = "An example consumer of the table editor")]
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
    // The tables belong to the example, not to whoever ran it.
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/library"))?;

    let command = ServerArgs::augment_help(Cli::command(), "the front page", DEFAULT_PORT);
    let cli = Cli::from_arg_matches(&command.get_matches())?;

    match cli.command {
        Command::Web(args) => Server::new(Library {
            books: Books,
            genres: Genres,
            branches: Branches,
            purchases: Purchases,
            donations: Donations,
            allocations: Allocations,
            on_loan: OnLoan,
            spending: Spending,
            branch_cards: BranchCards,
            branch_detail: BranchDetail,
            book_detail: BookDetail,
        })
        .child_env("LIBRARY_EXAMPLE_CHILD")
        .default_port(DEFAULT_PORT)
        .run(args),
    }
}
