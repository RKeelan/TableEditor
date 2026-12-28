//! What a repository implements, and what the router holds.
//!
//! A repository implements [`TableLogic`] once per table and [`App`] once for
//! the collection. [`Table`] is the object-safe façade the router dispatches
//! through; a type implementing [`TableLogic`] gets it from a blanket
//! implementation, and a wrapper that does not implement `TableLogic` may
//! implement it itself. Its methods are named apart from
//! `TableLogic`'s so that a type implementing both can call either without
//! disambiguation.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::context::Context;
use crate::error::{ApiError, ParseError, ValidationError};
use crate::head::Icon;
use crate::jsonl;
use crate::overview::Overview;
use crate::schema::{RowLink, Schema};
use crate::view::{Param, View, ViewArgs};

/// Where the editor opens when the address names nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Front {
    /// The first table the app lists, which is what an app that says nothing
    /// gets.
    FirstTable,
    Table(&'static str),
    View(&'static str),
}

/// An entry in the top bar that is not one of the app's pages: a link to any
/// address, such as a document another program opens. The browser follows it,
/// so the server launches nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    name: &'static str,
    title: String,
    url: String,
}

impl Link {
    /// A link named `name`, which is what [`App::switcher`] places it by,
    /// labelled `title` in the top bar, and leading to `url`.
    ///
    /// The name follows a page's rules: no reserved name, no character an
    /// address would have to escape, and none of the app's tables, views or
    /// other links. The address may take any scheme but `javascript:`,
    /// `data:` and `vbscript:`, which run in the page rather than leading
    /// away from it. [`Server::new`](crate::Server::new) panics on either.
    pub fn new(name: &'static str, title: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            name,
            title: title.into(),
            url: url.into(),
        }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

/// A page of the app's own HTML, such as a map or a chart, which the shell
/// draws in a frame below its top bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    name: &'static str,
    title: String,
    html: &'static str,
}

impl Frame {
    /// A frame named `name`, which is its `?frame=` value and what
    /// [`App::switcher`] places it by, labelled `title` in the top bar, and
    /// showing `html`, a whole document.
    ///
    /// The document is served at `/api/frames/<name>`, so it reads a table at
    /// the relative address `../<table>`. The name follows a link's rules.
    pub fn new(name: &'static str, title: impl Into<String>, html: &'static str) -> Self {
        Self {
            name,
            title: title.into(),
            html,
        }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn html(&self) -> &'static str {
        self.html
    }
}

/// One repository's editor: a name for the shell, the tables it serves, and
/// the views it computes.
pub trait App: Send + Sync + 'static {
    fn name(&self) -> &str;

    fn subtitle(&self) -> Option<&str> {
        None
    }

    /// The tables in the order the shell lists them, unless
    /// [`App::switcher`] orders them otherwise. The first is what the editor
    /// opens when nothing else is named.
    fn tables(&self) -> Vec<&dyn Table>;

    /// The views in the order the shell lists them, before the tables, unless
    /// [`App::switcher`] orders them otherwise. An app of tables alone leaves
    /// this alone and serves none.
    fn views(&self) -> Vec<&dyn View> {
        Vec::new()
    }

    /// The pages of the app's own HTML, in the order the top bar offers them,
    /// after the tables, unless [`App::switcher`] orders them otherwise. An
    /// app with none leaves this alone.
    fn frames(&self) -> Vec<Frame> {
        Vec::new()
    }

    /// The links the top bar offers beside the pages, in the order it offers
    /// them, after the frames, unless [`App::switcher`] orders them
    /// otherwise. An app with none leaves this alone.
    fn links(&self) -> Vec<Link> {
        Vec::new()
    }

    /// The names of the pages and links the top bar offers, in the order it
    /// offers them. The default is each view its `in_switcher` leaves in, in
    /// the order of [`App::views`], then each such table, in the order of
    /// [`App::tables`], then each frame, in the order of [`App::frames`], then
    /// each link, in the order of [`App::links`].
    ///
    /// `in_switcher` says which pages are offered, and this says only where,
    /// so an app ordering them otherwise names each of those pages, each
    /// frame and each link once and nothing else. A name is enough, since no two of them
    /// share one.
    fn switcher(&self) -> Vec<&'static str> {
        listed_in_order(&self.views(), &self.tables(), &self.frames(), &self.links())
    }

    /// What a bare address opens.
    fn front(&self) -> Front {
        Front::FirstTable
    }

    /// The icon a browser shows for the page: in the tab, on a home screen,
    /// and in a bookmark. An app with none gets the browser's default, and the
    /// paths the icon is served at are not found.
    fn icon(&self) -> Option<Icon> {
        None
    }

    /// Called before a request that writes—a table's save, or an
    /// action—reads anything, so whatever it changes on disk is what the
    /// request sees: pulling what was pushed from elsewhere, say. A save
    /// stating the version it read is then refused where this changed the
    /// file, as it would be after any other change.
    fn before_write(&self, _ctx: &Context) {}

    /// Called once a request has written, with the files it wrote: committing
    /// them, say. It is called whether or not the request went on to fail,
    /// since what it is told is what is on disk. It runs inside the request,
    /// which the server answers before any other, and before the request's
    /// answer is built.
    ///
    /// It may return a sentence for the reader, such as a push that failed.
    /// A save's answer carries it as its `notice`, and an action's puts it
    /// after the sentence the action answered with, or after the failure that
    /// stopped it.
    fn after_write(&self, _ctx: &Context, _written: &Written<'_>) -> Option<String> {
        None
    }

    /// Called when the page is opened: on `GET /api/app`, which the page
    /// asks once as it loads. It is not called where no data directory can be
    /// found.
    fn page_opened(&self, _ctx: &Context) {}

    fn table(&self, route: &str) -> Option<&dyn Table> {
        self.tables().into_iter().find(|t| t.route() == route)
    }

    fn view(&self, route: &str) -> Option<&dyn View> {
        self.views().into_iter().find(|v| v.route() == route)
    }
}

/// What a top bar offers where the app does not order it: each view that is
/// listed, then each table that is, then every frame, then every link.
pub(crate) fn listed_in_order(
    views: &[&dyn View],
    tables: &[&dyn Table],
    frames: &[Frame],
    links: &[Link],
) -> Vec<&'static str> {
    views
        .iter()
        .filter(|view| view.listed())
        .map(|view| view.route())
        .chain(
            tables
                .iter()
                .filter(|table| table.listed())
                .map(|table| table.route()),
        )
        .chain(frames.iter().map(Frame::name))
        .chain(links.iter().map(Link::name))
        .collect()
}

/// What one request wrote, as [`App::after_write`] is told it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written<'a> {
    files: &'a [String],
    by: By<'a>,
}

/// Which request wrote: a table's save, or an action on a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By<'a> {
    Table(&'a str),
    Action { view: &'a str, action: &'a str },
}

impl<'a> Written<'a> {
    pub(crate) fn new(files: &'a [String], by: By<'a>) -> Self {
        Self { files, by }
    }

    /// The files written, each once, in the order they were first written.
    pub fn files(&self) -> impl Iterator<Item = &'a str> {
        self.files.iter().map(String::as_str)
    }

    /// The table whose save this was.
    pub fn table(&self) -> Option<&'a str> {
        match self.by {
            By::Table(table) => Some(table),
            By::Action { .. } => None,
        }
    }

    /// The view and the action, for an action.
    pub fn action(&self) -> Option<(&'a str, &'a str)> {
        match self.by {
            By::Table(_) => None,
            By::Action { view, action } => Some((view, action)),
        }
    }
}

/// One sentence after another, with a full stop between them where the first
/// does not end in one, as a failure's message seldom does.
pub(crate) fn join_sentences(first: &str, second: &str) -> String {
    let ended = first
        .trim_end_matches(['"', '\'', '\u{201d}', '\u{2019}', ')'])
        .ends_with(['.', '!', '?']);
    match first {
        "" => second.to_string(),
        _ if ended => format!("{first} {second}"),
        _ => format!("{first}. {second}"),
    }
}

/// The failure of a request that wrote, with the sentence the app had about
/// the write, if any, after its own message.
pub(crate) fn told(mut failure: ApiError, sentence: Option<&str>) -> ApiError {
    if let Some(sentence) = sentence {
        failure.message = join_sentences(&failure.message, sentence);
    }
    failure
}

/// One table's per-repository logic.
///
/// `parse` and `serialize` default to plain JSONL, so a table whose row type
/// serializes the way it is stored implements neither. `derive` and `siblings`
/// default to nothing, so a table with no derived values and no cross-table
/// data implements neither.
pub trait TableLogic: Send + Sync + 'static {
    type Row: Serialize + DeserializeOwned + Send + Sync;

    /// The route segment and `?table=` value, such as `books`. The Reserved
    /// names section of `docs/app.md` lists the names a table may not take;
    /// `stop` is among them because it is the `stop` subcommand, which clap
    /// takes before the positional table name.
    fn name(&self) -> &'static str;

    /// The file under `Data/`, such as `Books.jsonl`.
    ///
    /// It is a bare file name: no directory separators, nothing absolute, and
    /// not `.` or `..`. Building a [`crate::Server`] over a table that names
    /// anything else panics. It must exist before the editor can open the
    /// table; the editor edits a table, it does not create one.
    fn file(&self) -> &'static str;

    /// The heading the shell shows, such as `Books`.
    fn title(&self) -> &'static str;

    /// Whether the shell's switcher lists this table. A table that says no is
    /// served, opened by address and by name from the command line, and may
    /// be the front page; the top bar simply does not offer it.
    fn in_switcher(&self) -> bool {
        true
    }

    /// The controls in the table's toolbar, in the shape a view's take, such
    /// as the year a budget shows. The default is none.
    ///
    /// They are rebuilt on every read, write and derive, as a schema is, so a
    /// select can be filled from the file. The query string of each request
    /// is settled against them as a view's is: a select's answer it does not
    /// offer falls back to the default, and keys no parameter declares are
    /// kept. What they settle to is [`Context::args`] for every other hook
    /// the request calls. While this is being asked, `ctx.args()` is what the
    /// address carried, not yet settled, so one parameter's options may follow
    /// another's answer.
    ///
    /// A type implementing both this and [`crate::ViewLogic`] has two methods
    /// called `params`, and calls either by naming its trait.
    fn params(&self, _ctx: &Context) -> Result<Vec<Param>, ApiError> {
        Ok(Vec::new())
    }

    /// Whether the table's page shows `row` under the arguments in
    /// `ctx.args()`. The default shows every row.
    ///
    /// A read sends the rows this keeps, in file order, and they are what
    /// `derive`, `validate`, `overview` and `stamp` are handed, so an error's
    /// line counts within them. A write to a table that declares parameters
    /// keeps every row of the file this rejects and puts the rows it was sent
    /// where the first row this keeps was, or at the end of the file where it
    /// keeps none; a row sent is written whether or not this would keep it.
    /// The whole file then goes through `serialize`, which may order it as it
    /// likes. A write to a table that declares none replaces the file with
    /// the rows it was sent, without reading it, unless it is below another
    /// table.
    fn shows(&self, _row: &Self::Row, _ctx: &Context) -> bool {
        true
    }

    /// Rebuilt on every read, so sibling-derived options and widths are
    /// current.
    fn schema(&self, ctx: &Context) -> Result<Schema, ApiError>;

    fn parse(&self, text: &str) -> Result<Vec<Self::Row>, ParseError> {
        jsonl::parse(text)
    }

    fn serialize(&self, rows: &[Self::Row]) -> Result<String, serde_json::Error> {
        jsonl::serialize(rows)
    }

    /// Problems with the rows, each reported against the row's one-based
    /// position in the set. A write is not refused because of them: the editor
    /// persists what it is given and shows the errors beside the cells.
    fn validate(&self, rows: &[Self::Row], ctx: &Context)
    -> Result<Vec<ValidationError>, ApiError>;

    /// Values the editor displays but does not store, parallelling `rows` index
    /// for index. A `computed` column reads one of the keys of each row's
    /// object through its `from`.
    fn derive(
        &self,
        _rows: &[Self::Row],
        _ctx: &Context,
    ) -> Result<Vec<serde_json::Value>, ApiError> {
        Ok(Vec::new())
    }

    /// Set the fields that follow from what the reader typed: the day a value
    /// was checked, the rate it was converted at.
    ///
    /// It is called on a derive and on a write whose body lists edits, before
    /// the rows are derived, validated or written, and it changes the rows in
    /// place. `edits` says which fields of which rows were typed into since
    /// each row was last written. A derive stamps with [`Stamping::Preview`],
    /// so the page can show a stamp as it is typed, and a write with
    /// [`Stamping::Write`], whose stamp is what the file will hold.
    ///
    /// It may return a sentence for the reader, which a write's answer carries
    /// as its notice, before whatever [`App::after_write`] says: for a stamp
    /// that is not what it should be, such as a rate that could not be
    /// fetched and was taken from the file instead. A preview's sentence is
    /// not shown. A stamp that fails fails the request, and a write's leaves
    /// the file as it was.
    fn stamp(
        &self,
        _rows: &mut [Self::Row],
        _edits: &Edits,
        _stamping: Stamping,
        _ctx: &Context,
    ) -> Result<Option<String>, ApiError> {
        Ok(None)
    }

    /// The headings of the table's groups, its footer, and the cards and
    /// sections above it. Rebuilt with every read, derive and write, from the
    /// rows each is about, so its figures follow the rows as they are typed.
    /// The default is none of them.
    ///
    /// Two groups with one key fail the request, and so, on a read, does a
    /// value under a field none of the columns is.
    fn overview(&self, _rows: &[Self::Row], _ctx: &Context) -> Result<Overview, ApiError> {
        Ok(Overview::new())
    }

    /// Cross-table data a bespoke editor needs. The schema-driven editor
    /// ignores it.
    fn siblings(&self, _ctx: &Context) -> Result<serde_json::Value, ApiError> {
        Ok(serde_json::json!({}))
    }

    /// The view each row links into, asked about that row.
    ///
    /// It is declared here rather than in the schema because it does not
    /// depend on the data, and so it can be checked when the [`crate::Server`]
    /// is built: a link naming a view the app does not serve, or a parameter
    /// that view does not declare, panics there. It is sent to the browser as
    /// the schema's `link`.
    fn link(&self) -> Option<RowLink> {
        None
    }

    /// The tables drawn beneath this one on its page, in order. The default
    /// is none.
    ///
    /// A table named here is still a table, with its own route, file,
    /// version, overview and hooks, and its own page when opened by address.
    /// On this table's page it is read, derived and written with this table's
    /// arguments, and a write to it puts what it was sent among the rows of
    /// its file its `shows` rejects, as a write to a table with parameters
    /// does. Building a [`crate::Server`] panics where a name is not a table
    /// the app serves, is this table, is named twice, is below two tables, or
    /// has tables below it itself.
    fn below(&self) -> Vec<Below> {
        Vec::new()
    }
}

/// A table drawn beneath another on that table's page, as
/// [`TableLogic::below`] names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Below {
    table: String,
    titled: bool,
}

impl Below {
    /// The table called `name`, drawn with no heading, its column headers
    /// saying what it is.
    pub fn table(name: impl Into<String>) -> Self {
        Self {
            table: name.into(),
            titled: false,
        }
    }

    /// Head the table with its title.
    pub fn titled(mut self) -> Self {
        self.titled = true;
        self
    }

    /// The name of the table.
    pub fn name(&self) -> &str {
        &self.table
    }

    /// Whether the table is headed with its title.
    pub fn is_titled(&self) -> bool {
        self.titled
    }
}

/// Where the table a request is about sits on its page, which the server
/// works out from the app and puts on the request's context.
#[derive(Debug, Clone, Default)]
pub(crate) struct Placement {
    /// For a table below another: that table's parameters, which are the
    /// page's, so the table is asked what the page is asked.
    pub(crate) above: Option<Vec<Param>>,
    /// For a table with tables below it: each of them, as a read sends them.
    pub(crate) below: Vec<Lower>,
}

/// A table below another, as the upper table's read names it.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Lower {
    pub(crate) table: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) title: Option<&'static str>,
}

/// Which fields of which rows the reader typed into since each row was last
/// written, by the row's zero-based index into the rows at hand.
///
/// A request names the rows by their one-based line, as validation errors do,
/// and the crate turns each line into the index of the row in the slice
/// [`TableLogic::stamp`] is handed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edits {
    rows: BTreeMap<usize, BTreeSet<String>>,
}

impl Edits {
    /// No edits. With [`Edits::with`], it is how a repository's own tests
    /// build the edits a stamp is asked about.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same edits, with `fields` of the row at `index` typed into as
    /// well. A row with no fields is no edit.
    pub fn with(
        mut self,
        index: usize,
        fields: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        let fields: BTreeSet<String> = fields.into_iter().map(Into::into).collect();
        if !fields.is_empty() {
            self.rows.entry(index).or_default().extend(fields);
        }
        self
    }

    /// Whether nothing was typed into.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Each edited row's index and the fields typed into, in row order.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &BTreeSet<String>)> {
        self.rows.iter().map(|(index, fields)| (*index, fields))
    }

    /// Whether `field` of the row at `index` was typed into.
    pub fn touched(&self, index: usize, field: &str) -> bool {
        self.rows
            .get(&index)
            .is_some_and(|fields| fields.contains(field))
    }

    /// The rows where any of `fields` was typed into, in row order.
    pub fn rows_touching<'a>(&'a self, fields: &'a [&'a str]) -> impl Iterator<Item = usize> + 'a {
        self.rows
            .iter()
            .filter(|(_, typed)| fields.iter().any(|field| typed.contains(*field)))
            .map(|(index, _)| *index)
    }
}

/// Why rows are being stamped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stamping {
    /// A derive: the page is showing what a write would store. Nothing is
    /// written, so a stamp here should be quick and ask nothing of the
    /// network.
    Preview,
    /// A write: what is stamped is what the file will hold.
    Write,
}

/// The object-safe façade the router holds. Each method returns the JSON body
/// of one endpoint.
pub trait Table: Send + Sync {
    /// The route segment, from [`TableLogic::name`].
    fn route(&self) -> &'static str;

    /// The shell's heading, from [`TableLogic::title`].
    fn heading(&self) -> &'static str;

    /// Whether the switcher lists this table, from
    /// [`TableLogic::in_switcher`]. The default lists it, so a type that
    /// implements `Table` itself rather than through `TableLogic`, such as a
    /// wrapper around another table, is listed unless it forwards this.
    fn listed(&self) -> bool {
        true
    }

    /// The file under `Data/`, from [`TableLogic::file`].
    fn data_file(&self) -> &'static str;

    /// The view each row links into, from [`TableLogic::link`].
    fn row_link(&self) -> Option<RowLink>;

    /// The parameters this table declares, from [`TableLogic::params`],
    /// which are its page's where tables are below it. The server checks their
    /// keys against the ones the address itself uses. The default is none, so a
    /// wrapper around another table that does not forward this goes unchecked.
    fn controls(&self, _ctx: &Context) -> Result<Vec<Param>, ApiError> {
        Ok(Vec::new())
    }

    /// The tables below this one on its page, from [`TableLogic::below`].
    /// The default is none.
    fn tables_below(&self) -> Vec<Below> {
        Vec::new()
    }

    /// Have the context answer reads of this table's file as though `rows`
    /// were written into it, as a write of them would put them, for the rest
    /// of the request; nothing is written. It is how a derive or a write of
    /// one table on a page sees what the others have on screen.
    ///
    /// The default refuses, since a type implementing this trait itself has no
    /// row type to read the rows as.
    fn overlay(&self, _ctx: &Context, _rows: serde_json::Value) -> Result<(), ApiError> {
        Err(ApiError::server(format!(
            "the table \"{}\" cannot take the rows of its page alongside another's",
            self.route()
        )))
    }

    /// `GET /api/<table>`: the schema, the stored rows the table's `shows`
    /// keeps, their derivation, their validation errors, their overview, any
    /// sibling data, the version of the whole file the rows were read from,
    /// and the table's parameters with what they settled to.
    ///
    /// Each of the three takes the query string it was asked with as
    /// [`Context::args`], and settles it against the table's parameters.
    fn handle_get(&self, ctx: &Context) -> Result<String, ApiError>;

    /// `PUT /api/<table>`: write the posted rows, stamped where the body lists
    /// edits, into the rows of the file the table's `shows` rejects where it
    /// declares parameters, and return their derivation and overview, the version the file now has,
    /// and the rows the stamp changed.
    ///
    /// A body that states the version its rows were read at is refused with a
    /// 409 where the file now holds something else, so a client holding a whole
    /// table cannot write its older rows over a change made since. A body that
    /// states no version is written whatever the file holds.
    ///
    /// The write is the last thing the request does, so a failure means the
    /// file was left as it was and the request can be made again.
    ///
    /// Once the request has done whatever it was going to, the context tells
    /// the app what was written, and the answer carries what the app said
    /// about it: as its `notice`, after the stamp's, or after the failure.
    fn handle_put(&self, ctx: &Context, body: &str) -> Result<String, ApiError>;

    /// `POST /api/<table>/derive`: stamp the posted rows as a preview where
    /// the body lists edits, then derive and validate them and build their
    /// overview, without writing.
    fn handle_derive(&self, ctx: &Context, body: &str) -> Result<String, ApiError>;
}

impl<T: TableLogic> Table for T {
    fn route(&self) -> &'static str {
        self.name()
    }

    fn heading(&self) -> &'static str {
        self.title()
    }

    fn listed(&self) -> bool {
        self.in_switcher()
    }

    fn data_file(&self) -> &'static str {
        self.file()
    }

    fn row_link(&self) -> Option<RowLink> {
        self.link()
    }

    fn controls(&self, ctx: &Context) -> Result<Vec<Param>, ApiError> {
        self.params(ctx)
    }

    fn tables_below(&self) -> Vec<Below> {
        self.below()
    }

    fn overlay(&self, ctx: &Context, rows: serde_json::Value) -> Result<(), ApiError> {
        let rows: Vec<T::Row> = serde_json::from_value(rows).map_err(|e| {
            ApiError::bad_request(format!(
                "the rows alongside for \"{}\" are not its rows: {e}",
                self.name()
            ))
        })?;
        let (_, settled) = &self.settle(ctx)?;
        let text = self.whole_file(settled, rows)?;
        ctx.overlay(self.file(), text);
        Ok(())
    }

    fn handle_get(&self, ctx: &Context) -> Result<String, ApiError> {
        let (params, ctx) = &self.settle(ctx)?;
        let file = self.file();
        let text = ctx.read(file)?;
        let rows: Vec<T::Row> = self
            .parse(&text)
            .map_err(|e| ApiError::from_parse(file, &e))?
            .into_iter()
            .filter(|row| self.shows(row, ctx))
            .collect();

        let mut schema = self.schema(ctx)?;
        schema.identify(self.name(), self.title());
        schema.link_rows(self.link())?;
        schema.check_shading()?;
        schema.check_notes()?;

        // The values of the headings and the footer are checked against the
        // columns here, since a read is what builds the schema; a derive or a
        // write builds none.
        let (derived, errors, overview) = self.derivation(ctx, &rows)?;
        overview.check_fields(self.name(), &schema)?;

        to_json(&GetPayload {
            schema,
            rows: &rows,
            derived,
            errors,
            overview,
            siblings: self.siblings(ctx)?,
            version: ctx.version(file)?,
            args: (!params.is_empty()).then(|| ctx.args().clone()),
            params: params.clone(),
            below: ctx.placement().below.clone(),
        })
    }

    fn handle_put(&self, ctx: &Context, body: &str) -> Result<String, ApiError> {
        // Settling the arguments writes nothing, so a failure there has
        // nothing to tell the app.
        let (params, ctx) = &self.settle(ctx)?;
        let saved = save(self, ctx, params, body);
        // The app is told what was written whether or not the save went
        // through, since what it is told is what is on disk, and before the
        // answer is built, so that what it says is part of the answer.
        let told_app = ctx.after_write(By::Table(self.name()));
        let mut answer = saved.map_err(|failure| told(failure, told_app.as_deref()))?;
        // The stamp's sentence is about the rows, and the app's about what
        // became of the write, so the stamp's comes first.
        answer.notice = match (answer.notice.take(), told_app) {
            (Some(stamp), Some(app)) => Some(join_sentences(&stamp, &app)),
            (stamp, app) => stamp.or(app),
        };
        to_json(&answer)
    }

    fn handle_derive(&self, ctx: &Context, body: &str) -> Result<String, ApiError> {
        let (_, ctx) = &self.settle(ctx)?;
        let request: RowsRequest<T::Row> = parse_body(body)?;
        let mut rows = request.rows;
        let edits = edits_of(&request.edited, rows.len())?;
        // A preview's sentence is not shown: the write says what it has to.
        let (stamped, _) = self.stamping(ctx, &mut rows, &edits, Stamping::Preview)?;
        let (derived, errors, overview) = self.derivation(ctx, &rows)?;
        to_json(&DeriveResponse {
            derived,
            errors,
            overview,
            stamped,
        })
    }
}

/// A save, up to what the app is told of it: the posted rows stamped and
/// written, and the answer that says so, with the stamp's notice and not yet
/// the app's.
fn save<T: TableLogic>(
    table: &T,
    ctx: &Context,
    params: &[Param],
    body: &str,
) -> Result<PutResponse, ApiError> {
    let file = table.file();
    let request: RowsRequest<T::Row> = parse_body(body)?;
    let mut rows = request.rows;
    let edits = edits_of(&request.edited, rows.len())?;

    // The check and the write are one request, and the server serves one
    // request at a time, so nothing lands between them: the file compared
    // against is the file replaced. A refused write is refused before it is
    // stamped, so a stamp that fetches something is not asked to for a write
    // that will not happen.
    if let Some(loaded) = request.version.as_deref()
        && loaded != ctx.version(file)?
    {
        return Err(ApiError::new(
            409,
            format!("{file} changed on disk after it was loaded; read it again before writing"),
        ));
    }

    // The write is last, so a request either answers for a write it made or
    // leaves the file as it was. A write that landed under an answer that
    // failed would be retried by a client stating the version that write
    // moved on from, and the retry would be refused over a write that had in
    // fact gone through.
    let (stamped, notice) = table.stamping(ctx, &mut rows, &edits, Stamping::Write)?;
    let (derived, errors, overview) = table.derivation(ctx, &rows)?;
    let text = if table.scopes_rows(params, ctx) {
        table.whole_file(ctx, rows)?
    } else {
        table
            .serialize(&rows)
            .map_err(|e| ApiError::server(format!("could not serialize {file}: {e}")))?
    };
    ctx.write(file, &text)?;

    Ok(PutResponse {
        derived,
        errors,
        overview,
        version: ctx.version(file)?,
        stamped,
        notice,
    })
}

/// The edits a body lists, by the index of each row in the body. A line the
/// body does not have is a 400, since a stamp handed it would index past the
/// rows.
fn edits_of(edited: &[EditedLine], rows: usize) -> Result<Edits, ApiError> {
    let mut edits = Edits::new();
    for line in edited {
        if line.line == 0 || line.line > rows {
            let count = match rows {
                1 => "1 row".to_string(),
                n => format!("{n} rows"),
            };
            return Err(ApiError::bad_request(format!(
                "edited names line {}, and the body has {count}",
                line.line
            )));
        }
        edits = edits.with(line.line - 1, line.fields.iter().cloned());
    }
    Ok(edits)
}

/// The shared tail of a read, a write and a derivation: what the rows in hand
/// derive to, what is wrong with them, and what is said of them taken
/// together, all of one set of rows; and before that, for a write and a
/// derivation, what they are stamped with.
trait Derivation: TableLogic {
    /// The table's parameters, and the request's context with the arguments
    /// it carries settled against them. A table below another is asked its
    /// page's parameters first, then its own.
    fn settle(&self, ctx: &Context) -> Result<(Vec<Param>, Context), ApiError> {
        let mut params = ctx.placement().above.clone().unwrap_or_default();
        params.extend(self.params(ctx)?);
        let args = ctx.args().settled(&params);
        Ok((params, ctx.under(args)))
    }

    /// Whether the table's page holds some of its file's rows rather than all
    /// of them, so that a write has to put what it was sent in among the rest.
    /// A table that has parameters does, and so does one below another, which
    /// shows what its page is asked about without parameters of its own. Any
    /// other holds the whole file, and a write replaces the file with what it
    /// was sent without reading it.
    fn scopes_rows(&self, params: &[Param], ctx: &Context) -> bool {
        !params.is_empty() || ctx.placement().above.is_some()
    }

    /// The text of the whole file once `rows` are put into it: every row of
    /// the file as the disk holds it that `shows` rejects, in its place,
    /// with `rows` where the first row it keeps was, or at the end where it
    /// keeps none, all through `serialize`. Nothing is written.
    ///
    /// A file that is not there holds no rows, so a first write makes it.
    fn whole_file(&self, ctx: &Context, rows: Vec<Self::Row>) -> Result<String, ApiError> {
        let file = self.file();
        let stored = match ctx.read_stored(file)? {
            Some(text) => self
                .parse(&text)
                .map_err(|e| ApiError::from_parse(file, &e))?,
            None => Vec::new(),
        };
        let mut posted = Some(rows);
        let mut whole = Vec::with_capacity(stored.len());
        for row in stored {
            if !self.shows(&row, ctx) {
                whole.push(row);
            } else if let Some(rows) = posted.take() {
                whole.extend(rows);
            }
        }
        if let Some(rows) = posted {
            whole.extend(rows);
        }
        self.serialize(&whole)
            .map_err(|e| ApiError::server(format!("could not serialize {file}: {e}")))
    }

    fn derivation(
        &self,
        ctx: &Context,
        rows: &[Self::Row],
    ) -> Result<(Vec<serde_json::Value>, Vec<ValidationError>, Overview), ApiError> {
        let derived = self.derive(rows, ctx)?;
        let errors = self.validate(rows, ctx)?;
        let overview = self.overview(rows, ctx)?;
        overview.check_keys(self.name())?;
        Ok((derived, errors, overview))
    }

    /// Stamp the rows, and say which the stamp changed, each whole under its
    /// line, with the sentence the stamp had for the reader.
    ///
    /// Rows no edit is listed for are not stamped at all, so a body from a
    /// script that lists none is written as it was sent. What changed is found
    /// by comparing each row's JSON before and after, rather than by asking
    /// the stamp, so a stamp that sets a field to what it already held reports
    /// nothing.
    fn stamping(
        &self,
        ctx: &Context,
        rows: &mut [Self::Row],
        edits: &Edits,
        stamping: Stamping,
    ) -> Result<(Vec<Stamped>, Option<String>), ApiError> {
        if edits.is_empty() {
            return Ok((Vec::new(), None));
        }
        let before = self.as_values(rows)?;
        let notice = self.stamp(rows, edits, stamping, ctx)?;
        let after = self.as_values(rows)?;
        let stamped = before
            .into_iter()
            .zip(after)
            .enumerate()
            .filter(|(_, (was, now))| was != now)
            .map(|(index, (_, row))| Stamped {
                line: index + 1,
                row,
            })
            .collect();
        Ok((
            stamped,
            notice.filter(|sentence| !sentence.trim().is_empty()),
        ))
    }

    /// Each row as the JSON it serializes to.
    fn as_values(&self, rows: &[Self::Row]) -> Result<Vec<serde_json::Value>, ApiError> {
        rows.iter()
            .map(|row| {
                serde_json::to_value(row).map_err(|e| {
                    ApiError::server(format!("could not serialize a row of {}: {e}", self.file()))
                })
            })
            .collect()
    }
}

impl<T: TableLogic> Derivation for T {}

/// The body of a PUT or derive request: the full set of rows for a table,
/// for a write the version those rows were read at, and the fields the reader
/// typed into.
#[derive(Deserialize)]
struct RowsRequest<T> {
    rows: Vec<T>,
    /// Absent from a write that states no version, which is then written
    /// whatever the file holds, and from a derive, which writes nothing.
    #[serde(default)]
    version: Option<String>,
    /// Absent where nothing was typed into, and from a script's body, which
    /// is then not stamped.
    #[serde(default)]
    edited: Vec<EditedLine>,
}

/// The fields of one row the reader typed into since it was last written,
/// by the row's one-based line.
#[derive(Deserialize)]
struct EditedLine {
    line: usize,
    fields: Vec<String>,
}

/// A row the stamp changed, whole, under its one-based line.
#[derive(Serialize)]
struct Stamped {
    line: usize,
    row: serde_json::Value,
}

/// `GET /api/<table>`. `rows` is borrowed to avoid a clone.
#[derive(Serialize)]
struct GetPayload<'a, R> {
    schema: Schema,
    rows: &'a [R],
    derived: Vec<serde_json::Value>,
    errors: Vec<ValidationError>,
    /// Absent where the table's overview says nothing, as it is in the PUT
    /// and derive answers.
    #[serde(skip_serializing_if = "Overview::is_empty")]
    overview: Overview,
    siblings: serde_json::Value,
    /// The version of the file `rows` were read from, which a write states
    /// back.
    version: String,
    /// The table's parameters, absent where it declares none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    params: Vec<Param>,
    /// What the parameters settled to, with every key the address carried;
    /// absent with them.
    #[serde(skip_serializing_if = "Option::is_none")]
    args: Option<ViewArgs>,
    /// The tables below this one on its page, absent where there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    below: Vec<Lower>,
}

/// `PUT /api/<table>`.
#[derive(Serialize)]
struct PutResponse {
    derived: Vec<serde_json::Value>,
    errors: Vec<ValidationError>,
    #[serde(skip_serializing_if = "Overview::is_empty")]
    overview: Overview,
    /// The version the file now has, which the next write states.
    version: String,
    /// The rows the stamp changed, as they were written.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stamped: Vec<Stamped>,
    /// What the stamp and the app's `after_write` had to say to the reader
    /// about the write.
    #[serde(skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
}

/// `POST /api/<table>/derive`, which writes nothing and so has no version to
/// report.
#[derive(Serialize)]
struct DeriveResponse {
    derived: Vec<serde_json::Value>,
    errors: Vec<ValidationError>,
    #[serde(skip_serializing_if = "Overview::is_empty")]
    overview: Overview,
    /// The rows the preview's stamp changed, as it left them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stamped: Vec<Stamped>,
}

/// Read the posted rows and the version they were read at, mapping a malformed
/// body to a 400.
fn parse_body<T: DeserializeOwned>(body: &str) -> Result<RowsRequest<T>, ApiError> {
    serde_json::from_str(body)
        .map_err(|e| ApiError::bad_request(format!("invalid request body: {e}")))
}

/// Serialize a response value, mapping failure to a 500.
fn to_json<T: Serialize>(value: &T) -> Result<String, ApiError> {
    serde_json::to_string(value).map_err(|e| ApiError::server(e.to_string()))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::Value;

    use super::*;
    use crate::fixture::{self, BOOKS_FILE, Book, Books, GENRES_FILE, Genre, Genres};
    use crate::overview::{Footer, RowGroup};
    use crate::schema::{Column, NewRow};
    use crate::view::{ViewArgs, ViewData, ViewLogic};

    #[test]
    fn get_shapes_schema_rows_derived_errors_and_siblings() {
        let dir = fixture::temp_dir();
        dir.write(GENRES_FILE, fixture::NATURAL_HISTORY);
        dir.write(BOOKS_FILE, fixture::MOSS);

        let v: Value = serde_json::from_str(&Books.handle_get(&dir.context()).unwrap()).unwrap();

        assert_eq!(v["rows"].as_array().unwrap().len(), 1);
        assert_eq!(v["rows"][0]["title"], "A Field Guide to Moss");
        assert_eq!(
            v["derived"][0]["shelf"],
            "A Field Guide to Moss, Natural History"
        );
        assert!(v["errors"].as_array().unwrap().is_empty());
        assert_eq!(v["siblings"]["genres"][0]["subgenre"], "Natural History");
    }

    #[test]
    fn get_carries_the_view_a_row_links_into() {
        struct Linked;
        impl TableLogic for Linked {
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
            fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
                Ok(Schema::new([Column::string("title", "Title")]))
            }
            fn validate(
                &self,
                _rows: &[Book],
                _ctx: &Context,
            ) -> Result<Vec<ValidationError>, ApiError> {
                Ok(Vec::new())
            }
            fn link(&self) -> Option<RowLink> {
                Some(RowLink::new("book").arg("title", "title"))
            }
        }

        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);

        let v: Value = serde_json::from_str(&Linked.handle_get(&dir.context()).unwrap()).unwrap();
        assert_eq!(
            v["schema"]["link"],
            serde_json::json!({ "view": "book", "args": { "title": "title" } })
        );

        let plain: Value =
            serde_json::from_str(&Books.handle_get(&dir.context()).unwrap()).unwrap();
        assert!(plain["schema"].get("link").is_none());
    }

    #[test]
    fn get_names_the_schema_after_the_table() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);

        let v: Value = serde_json::from_str(&Books.handle_get(&dir.context()).unwrap()).unwrap();
        assert_eq!(v["schema"]["table"], Books.route());
        assert_eq!(v["schema"]["title"], Books.heading());
    }

    #[test]
    fn get_builds_dependent_options_from_the_sibling_table() {
        let dir = fixture::temp_dir();
        dir.write(GENRES_FILE, fixture::NATURAL_HISTORY);
        dir.write(BOOKS_FILE, fixture::MOSS);

        let v: Value = serde_json::from_str(&Books.handle_get(&dir.context()).unwrap()).unwrap();
        let subgenre = &v["schema"]["columns"][2];

        assert_eq!(subgenre["field"], "subgenre");
        assert_eq!(subgenre["options_by"]["field"], "genre");
        assert_eq!(
            subgenre["options_by"]["options"]["Reference"][0]["value"],
            "Natural History"
        );
        // max(8, len("Natural History")) + 4
        assert_eq!(subgenre["width_ch"], 19);
    }

    #[test]
    fn get_cross_checks_against_the_sibling_table() {
        let dir = fixture::temp_dir();
        dir.write(GENRES_FILE, fixture::NATURAL_HISTORY);
        dir.write(
            BOOKS_FILE,
            r#"{"title":"A Field Guide to Moss","genre":"Reference","subgenre":"Field Guides"}"#,
        );

        let v: Value = serde_json::from_str(&Books.handle_get(&dir.context()).unwrap()).unwrap();
        assert!(v["errors"].as_array().unwrap().iter().any(|e| {
            e["field"] == "subgenre" && e["message"].as_str().unwrap().contains("not found")
        }));
    }

    #[test]
    fn get_skips_cross_checks_when_the_sibling_file_is_missing() {
        let dir = fixture::temp_dir();
        dir.write(
            BOOKS_FILE,
            r#"{"title":"A Field Guide to Moss","genre":"Reference","subgenre":"Field Guides"}"#,
        );

        let v: Value = serde_json::from_str(&Books.handle_get(&dir.context()).unwrap()).unwrap();
        assert!(v["errors"].as_array().unwrap().is_empty());
        assert!(v["siblings"]["genres"].as_array().unwrap().is_empty());
    }

    #[test]
    fn get_of_a_plain_table_has_no_derivation_and_no_siblings() {
        let dir = fixture::temp_dir();
        dir.write(GENRES_FILE, fixture::NATURAL_HISTORY);

        let v: Value = serde_json::from_str(&Genres.handle_get(&dir.context()).unwrap()).unwrap();

        assert_eq!(v["rows"][0]["subgenre"], "Natural History");
        assert!(v["derived"].as_array().unwrap().is_empty());
        assert!(v["siblings"].as_object().unwrap().is_empty());
    }

    #[test]
    fn one_request_sees_one_version_of_a_sibling_table() {
        let dir = fixture::temp_dir();
        dir.write(GENRES_FILE, fixture::NATURAL_HISTORY);
        dir.write(BOOKS_FILE, fixture::MOSS);
        let ctx = dir.context();

        let first: Value = serde_json::from_str(&Books.handle_get(&ctx).unwrap()).unwrap();
        assert!(first["errors"].as_array().unwrap().is_empty());

        // The sibling is rewritten under the request. The schema, the
        // validation, and the sibling payload are built from one read of it,
        // so they still agree with each other and with what was served.
        dir.write(
            GENRES_FILE,
            r#"{"genre":"Travel","subgenre":"Field Guides"}"#,
        );
        let again: Value = serde_json::from_str(&Books.handle_get(&ctx).unwrap()).unwrap();
        assert_eq!(again["schema"], first["schema"]);
        assert_eq!(again["siblings"], first["siblings"]);
        assert!(again["errors"].as_array().unwrap().is_empty());

        // The request after it reads the sibling afresh.
        let later: Value =
            serde_json::from_str(&Books.handle_get(&dir.context()).unwrap()).unwrap();
        assert_eq!(later["siblings"]["genres"][0]["genre"], "Travel");
        assert!(!later["errors"].as_array().unwrap().is_empty());
    }

    #[test]
    fn get_of_a_missing_file_is_a_server_error() {
        let dir = fixture::temp_dir();
        assert_eq!(Books.handle_get(&dir.context()).unwrap_err().status, 500);
    }

    #[test]
    fn put_writes_the_file_and_returns_the_derivation() {
        let dir = fixture::temp_dir();
        dir.write(GENRES_FILE, fixture::NATURAL_HISTORY);
        let body = format!(r#"{{"rows":[{}]}}"#, fixture::MOSS);

        let json = Books.handle_put(&dir.context(), &body).unwrap();
        let v: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            v["derived"][0]["shelf"],
            "A Field Guide to Moss, Natural History"
        );
        assert!(v["errors"].as_array().unwrap().is_empty());

        let written = dir.read(BOOKS_FILE);
        assert!(written.contains("A Field Guide to Moss"));
        assert!(written.ends_with('\n'));
    }

    #[test]
    fn put_writes_even_with_validation_errors() {
        let dir = fixture::temp_dir();
        let body = r#"{"rows":[{"title":"","genre":"Reference","subgenre":"Natural History"}]}"#;

        let json = Books.handle_put(&dir.context(), body).unwrap();
        let v: Value = serde_json::from_str(&json).unwrap();
        assert!(!v["errors"].as_array().unwrap().is_empty());
        assert!(dir.path().join(BOOKS_FILE).exists());
    }

    #[test]
    fn derive_does_not_write() {
        let dir = fixture::temp_dir();
        let body = format!(r#"{{"rows":[{}]}}"#, fixture::MOSS);

        let json = Books.handle_derive(&dir.context(), &body).unwrap();
        let v: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            v["derived"][0]["shelf"],
            "A Field Guide to Moss, Natural History"
        );
        assert!(!dir.path().join(BOOKS_FILE).exists());
    }

    #[test]
    fn put_round_trips_through_get() {
        let dir = fixture::temp_dir();
        let body = format!(r#"{{"rows":[{}]}}"#, fixture::NATURAL_HISTORY);

        Genres.handle_put(&dir.context(), &body).unwrap();
        let v: Value = serde_json::from_str(&Genres.handle_get(&dir.context()).unwrap()).unwrap();
        assert_eq!(v["rows"][0]["genre"], "Reference");
        assert_eq!(v["rows"][0]["subgenre"], "Natural History");
    }

    /// The status a body was refused with, or nothing where it was read. The
    /// request itself is not compared, so a row type need not print.
    fn refusal(body: &str) -> Option<u16> {
        parse_body::<Book>(body).err().map(|e| e.status)
    }

    #[test]
    fn parse_body_rejects_a_malformed_body() {
        assert_eq!(refusal("not json"), Some(400));
    }

    #[test]
    fn parse_body_rejects_a_body_without_rows() {
        assert_eq!(refusal("{}"), Some(400));
    }

    #[test]
    fn a_body_that_states_no_version_states_none() {
        let body = format!(r#"{{"rows":[{}]}}"#, fixture::MOSS);
        assert!(parse_body::<Book>(&body).unwrap().version.is_none());

        let stated = format!(
            r#"{{"rows":[{}],"version":"0123456789abcdef"}}"#,
            fixture::MOSS
        );
        assert_eq!(
            parse_body::<Book>(&stated).unwrap().version.as_deref(),
            Some("0123456789abcdef")
        );
    }

    #[test]
    fn get_sends_the_version_of_the_file_it_read() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);

        let v: Value = serde_json::from_str(&Books.handle_get(&dir.context()).unwrap()).unwrap();
        assert_eq!(
            v["version"],
            dir.context().version(BOOKS_FILE).unwrap().as_str()
        );
    }

    #[test]
    fn put_refuses_rows_read_before_the_file_changed() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);
        let read_at = dir.context().version(BOOKS_FILE).unwrap();

        // Something else writes the table: an action on a detail page, another
        // tab, or the owner editing the file by hand.
        let outside = r#"{"title":"The Harbour Road","genre":"Travel","subgenre":"Field Guides"}"#;
        dir.write(BOOKS_FILE, outside);

        let body = format!(r#"{{"rows":[{}],"version":"{read_at}"}}"#, fixture::MOSS);
        let err = Books.handle_put(&dir.context(), &body).unwrap_err();
        assert_eq!(err.status, 409);
        assert!(err.message.contains("changed on disk"), "{}", err.message);
        // The change that was there is still there.
        assert!(dir.read(BOOKS_FILE).contains("The Harbour Road"));
    }

    #[test]
    fn put_takes_the_version_the_get_sent_and_answers_with_the_next_one() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);

        let got: Value = serde_json::from_str(&Books.handle_get(&dir.context()).unwrap()).unwrap();
        let read_at = got["version"].as_str().unwrap();

        let body = format!(
            r#"{{"rows":[{}],"version":"{read_at}"}}"#,
            r#"{"title":"The Harbour Road","genre":"Travel","subgenre":"Field Guides"}"#
        );
        let put: Value =
            serde_json::from_str(&Books.handle_put(&dir.context(), &body).unwrap()).unwrap();

        // What the write answered with is the version of what is now stored, so
        // the next write states it and is not refused.
        let written = dir.context().version(BOOKS_FILE).unwrap();
        assert_eq!(put["version"], written.as_str());
        assert_ne!(put["version"], read_at);

        let again = format!(r#"{{"rows":[{}],"version":"{written}"}}"#, fixture::MOSS);
        assert!(Books.handle_put(&dir.context(), &again).is_ok());
    }

    #[test]
    fn put_without_a_version_writes_whatever_the_file_holds() {
        let dir = fixture::temp_dir();
        dir.write(
            BOOKS_FILE,
            r#"{"title":"The Harbour Road","genre":"Travel","subgenre":"Field Guides"}"#,
        );

        let body = format!(r#"{{"rows":[{}]}}"#, fixture::MOSS);
        assert!(Books.handle_put(&dir.context(), &body).is_ok());
        assert!(dir.read(BOOKS_FILE).contains("A Field Guide to Moss"));
    }

    #[test]
    fn put_refuses_rows_read_from_a_file_since_deleted() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);
        let read_at = dir.context().version(BOOKS_FILE).unwrap();
        std::fs::remove_file(dir.path().join(BOOKS_FILE)).unwrap();

        let body = format!(r#"{{"rows":[{}],"version":"{read_at}"}}"#, fixture::MOSS);
        assert_eq!(
            Books.handle_put(&dir.context(), &body).unwrap_err().status,
            409
        );
        assert!(!dir.path().join(BOOKS_FILE).exists());
    }

    #[test]
    fn put_creates_a_table_for_rows_read_from_a_file_that_was_not_there() {
        let dir = fixture::temp_dir();
        let absent = dir.context().version(BOOKS_FILE).unwrap();

        // The editor cannot open a table whose file is missing, but a script
        // can read one as absent and write the file it means to create.
        let body = format!(r#"{{"rows":[{}],"version":"{absent}"}}"#, fixture::MOSS);
        let put: Value =
            serde_json::from_str(&Books.handle_put(&dir.context(), &body).unwrap()).unwrap();

        assert!(dir.read(BOOKS_FILE).contains("A Field Guide to Moss"));
        assert_eq!(
            put["version"],
            dir.context().version(BOOKS_FILE).unwrap().as_str()
        );
        assert_ne!(put["version"], absent.as_str());
    }

    #[test]
    fn put_of_the_same_rows_again_leaves_the_version_where_it_was() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);
        let read_at = dir.context().version(BOOKS_FILE).unwrap();

        // Writing the same bytes back moves nothing, so the version a client
        // holds is still the file's and its next write is not refused. This is
        // what a hash of the contents buys over a timestamp.
        let body = format!(r#"{{"rows":[{}],"version":"{read_at}"}}"#, fixture::MOSS);
        let put: Value =
            serde_json::from_str(&Books.handle_put(&dir.context(), &body).unwrap()).unwrap();
        assert_eq!(put["version"], read_at.as_str());

        let again = format!(r#"{{"rows":[{}],"version":"{read_at}"}}"#, fixture::MOSS);
        assert!(Books.handle_put(&dir.context(), &again).is_ok());
    }

    #[test]
    fn put_leaves_the_file_alone_when_the_derivation_fails() {
        /// A table whose derivation cannot run: a sibling it needs is
        /// unreadable, say.
        struct Brittle;

        impl TableLogic for Brittle {
            type Row = Genre;

            fn name(&self) -> &'static str {
                "brittle"
            }

            fn file(&self) -> &'static str {
                GENRES_FILE
            }

            fn title(&self) -> &'static str {
                "Brittle"
            }

            fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
                Ok(Schema::new([Column::string("genre", "Genre")]))
            }

            fn validate(
                &self,
                _rows: &[Genre],
                _ctx: &Context,
            ) -> Result<Vec<ValidationError>, ApiError> {
                Ok(Vec::new())
            }

            fn derive(
                &self,
                _rows: &[Genre],
                _ctx: &Context,
            ) -> Result<Vec<serde_json::Value>, ApiError> {
                Err(ApiError::server("the almanac is unreadable"))
            }
        }

        let dir = fixture::temp_dir();
        dir.write(GENRES_FILE, fixture::NATURAL_HISTORY);
        let read_at = dir.context().version(GENRES_FILE).unwrap();

        let body = format!(
            r#"{{"rows":[{}],"version":"{read_at}"}}"#,
            r#"{"genre":"Travel","subgenre":"Memoir"}"#
        );
        assert_eq!(
            Brittle
                .handle_put(&dir.context(), &body)
                .unwrap_err()
                .status,
            500
        );

        // The rows were not written, so the version the client holds is still
        // the file's and the request can simply be made again.
        assert!(dir.read(GENRES_FILE).contains("Natural History"));
        assert_eq!(dir.context().version(GENRES_FILE).unwrap(), read_at);
    }

    /// A context that tells what it wrote to a hook recording each telling and
    /// answering with `sentence`, and the record.
    fn telling(
        dir: &fixture::TempDir,
        sentence: Option<&'static str>,
    ) -> (Context, Arc<Mutex<Vec<String>>>) {
        let told = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&told);
        let ctx = dir.context().telling(move |_, written| {
            let files: Vec<&str> = written.files().collect();
            log.lock().unwrap().push(format!(
                "{:?} {:?}: {}",
                written.table(),
                written.action(),
                files.join(", ")
            ));
            sentence.map(str::to_string)
        });
        (ctx, told)
    }

    #[test]
    fn a_save_tells_the_app_what_it_wrote_and_carries_what_it_said_as_the_notice() {
        let dir = fixture::temp_dir();
        let (ctx, told) = telling(&dir, Some("The push to origin failed."));
        let body = format!(r#"{{"rows":[{}]}}"#, fixture::MOSS);

        let put: Value = serde_json::from_str(&Books.handle_put(&ctx, &body).unwrap()).unwrap();
        assert_eq!(put["notice"], "The push to origin failed.");
        assert_eq!(
            *told.lock().unwrap(),
            [r#"Some("books") None: Books.jsonl"#]
        );
    }

    #[test]
    fn a_save_the_app_says_nothing_about_carries_no_notice() {
        let dir = fixture::temp_dir();
        let body = format!(r#"{{"rows":[{}]}}"#, fixture::MOSS);

        for (ctx, _) in [telling(&dir, None), (dir.context(), Default::default())] {
            let put: Value = serde_json::from_str(&Books.handle_put(&ctx, &body).unwrap()).unwrap();
            let keys: Vec<&str> = put
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(keys, ["derived", "errors", "version"]);
        }
    }

    #[test]
    fn a_save_refused_before_it_wrote_tells_the_app_nothing() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);
        let (ctx, told) = telling(&dir, Some("The push to origin failed."));

        let body = format!(r#"{{"rows":[{}],"version":"stale"}}"#, fixture::MOSS);
        let refused = Books.handle_put(&ctx, &body).unwrap_err();
        assert_eq!(refused.status, 409);
        assert!(!refused.message.contains("push"), "{}", refused.message);
        assert!(told.lock().unwrap().is_empty());
    }

    #[test]
    fn one_sentence_follows_another() {
        assert_eq!(
            join_sentences("Lent.", "The push failed."),
            "Lent. The push failed."
        );
        assert_eq!(
            join_sentences("\"Moss\" is out until \"2026-10-12.\"", "The push failed."),
            "\"Moss\" is out until \"2026-10-12.\" The push failed."
        );
        // A failure's message is seldom a sentence of its own.
        assert_eq!(
            join_sentences("could not write Loans.jsonl", "The push failed."),
            "could not write Loans.jsonl. The push failed."
        );
        assert_eq!(join_sentences("", "The push failed."), "The push failed.");
    }

    #[test]
    fn derive_answers_with_no_version() {
        let dir = fixture::temp_dir();
        let body = format!(r#"{{"rows":[{}]}}"#, fixture::MOSS);

        let v: Value =
            serde_json::from_str(&Books.handle_derive(&dir.context(), &body).unwrap()).unwrap();
        assert!(v["version"].is_null());
        // A version in a derive body is ignored, since nothing is written.
        let stated = format!(r#"{{"rows":[{}],"version":"nonsense"}}"#, fixture::MOSS);
        assert!(Books.handle_derive(&dir.context(), &stated).is_ok());
    }

    // ── Stamps ─────────────────────────────────────────────────────────────

    const READINGS_FILE: &str = "Readings.jsonl";

    /// A value, and the day it was last checked, which a stamp sets.
    #[derive(Debug, Serialize, Deserialize)]
    struct Reading {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checked: Option<String>,
    }

    /// How a stamp was called: why, and each edited row's index and fields.
    type Call = (Stamping, Vec<(usize, Vec<String>)>);

    /// A table whose stamp records how it was called and sets `checked` on
    /// each row whose `value` was typed into: to one day for a preview and
    /// another for a write, so that the two can be told apart. It fails, or
    /// has a sentence for the reader, where it is made to.
    #[derive(Default)]
    struct Readings {
        calls: Mutex<Vec<Call>>,
        fails: bool,
        notice: Option<&'static str>,
    }

    const PREVIEW_DAY: &str = "2026-09-29";
    const WRITE_DAY: &str = "2026-09-30";

    impl Readings {
        fn calls(&self) -> Vec<Call> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl TableLogic for Readings {
        type Row = Reading;

        fn name(&self) -> &'static str {
            "readings"
        }

        fn file(&self) -> &'static str {
            READINGS_FILE
        }

        fn title(&self) -> &'static str {
            "Readings"
        }

        fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
            Ok(Schema::new([
                Column::string("title", "Title"),
                Column::number("value", "Value"),
                Column::date("checked", "Checked").read_only(),
            ]))
        }

        fn validate(
            &self,
            _rows: &[Reading],
            _ctx: &Context,
        ) -> Result<Vec<ValidationError>, ApiError> {
            Ok(Vec::new())
        }

        fn derive(&self, rows: &[Reading], _ctx: &Context) -> Result<Vec<Value>, ApiError> {
            Ok(rows
                .iter()
                .map(|row| serde_json::json!({ "checked": row.checked }))
                .collect())
        }

        fn stamp(
            &self,
            rows: &mut [Reading],
            edits: &Edits,
            stamping: Stamping,
            _ctx: &Context,
        ) -> Result<Option<String>, ApiError> {
            let edited = edits
                .iter()
                .map(|(index, fields)| (index, fields.iter().cloned().collect()))
                .collect();
            self.calls.lock().unwrap().push((stamping, edited));
            if self.fails {
                return Err(ApiError::server("the rate could not be had"));
            }
            let day = match stamping {
                Stamping::Preview => PREVIEW_DAY,
                Stamping::Write => WRITE_DAY,
            };
            for index in edits.rows_touching(&["value"]) {
                rows[index].checked = Some(day.to_string());
            }
            Ok(self.notice.map(str::to_string))
        }
    }

    const MOSS_READING: &str = r#"{"title":"Moss","value":12.5,"checked":"2026-08-01"}"#;
    const FERN_READING: &str = r#"{"title":"Fern","value":3.5,"checked":"2026-08-01"}"#;

    /// A body of the two readings, with `rest` after the rows.
    fn readings_body(rest: &str) -> String {
        format!(r#"{{"rows":[{MOSS_READING},{FERN_READING}]{rest}}}"#)
    }

    #[test]
    fn a_derive_stamps_the_rows_it_was_told_were_edited() {
        let dir = fixture::temp_dir();
        let table = Readings {
            notice: Some("Rates are from the file."),
            ..Default::default()
        };
        let body = readings_body(r#","edited":[{"line":2,"fields":["value"]}]"#);

        let v: Value =
            serde_json::from_str(&table.handle_derive(&dir.context(), &body).unwrap()).unwrap();
        assert_eq!(
            v["stamped"],
            serde_json::json!([{ "line": 2,
                                 "row": { "title": "Fern", "value": 3.5, "checked": PREVIEW_DAY } }])
        );
        // The derivation is of the rows as stamped.
        assert_eq!(v["derived"][0]["checked"], "2026-08-01");
        assert_eq!(v["derived"][1]["checked"], PREVIEW_DAY);
        // A preview's sentence is not shown.
        assert!(v.get("notice").is_none());
        assert_eq!(
            table.calls(),
            [(Stamping::Preview, vec![(1, vec!["value".to_string()])])]
        );
        assert!(!dir.path().join(READINGS_FILE).exists());
    }

    #[test]
    fn a_write_stamps_with_write_and_writes_what_it_stamped() {
        let dir = fixture::temp_dir();
        dir.write(READINGS_FILE, MOSS_READING);
        let read_at = dir.context().version(READINGS_FILE).unwrap();
        let table = Readings {
            notice: Some("Rates are from the file."),
            ..Default::default()
        };
        let body = readings_body(&format!(
            r#","version":"{read_at}","edited":[{{"line":1,"fields":["title","value"]}}]"#
        ));

        let v: Value =
            serde_json::from_str(&table.handle_put(&dir.context(), &body).unwrap()).unwrap();
        assert_eq!(
            v["stamped"],
            serde_json::json!([{ "line": 1,
                                 "row": { "title": "Moss", "value": 12.5, "checked": WRITE_DAY } }])
        );
        assert_eq!(v["derived"][0]["checked"], WRITE_DAY);
        assert_eq!(v["notice"], "Rates are from the file.");
        assert_eq!(
            dir.read(READINGS_FILE),
            format!(
                "{{\"title\":\"Moss\",\"value\":12.5,\"checked\":\"{WRITE_DAY}\"}}\n{FERN_READING}\n"
            )
        );
        assert_eq!(
            v["version"],
            dir.context().version(READINGS_FILE).unwrap().as_str()
        );
        assert_eq!(
            table.calls(),
            [(
                Stamping::Write,
                vec![(0, vec!["title".to_string(), "value".to_string()])]
            )]
        );
    }

    #[test]
    fn a_write_says_what_the_stamp_said_and_then_what_the_app_said() {
        let dir = fixture::temp_dir();
        let (ctx, _) = telling(&dir, Some("The push to origin failed."));
        let table = Readings {
            notice: Some("Rates are from the file."),
            ..Default::default()
        };
        let body = readings_body(r#","edited":[{"line":1,"fields":["value"]}]"#);

        let v: Value = serde_json::from_str(&table.handle_put(&ctx, &body).unwrap()).unwrap();
        assert_eq!(
            v["notice"],
            "Rates are from the file. The push to origin failed."
        );
    }

    #[test]
    fn a_body_that_lists_no_edits_is_not_stamped() {
        let dir = fixture::temp_dir();
        // A stamp that fails proves it was not called by the request not
        // failing.
        let table = Readings {
            fails: true,
            ..Default::default()
        };

        for rest in [
            "",
            r#","edited":[]"#,
            r#","edited":[{"line":1,"fields":[]}]"#,
        ] {
            let body = readings_body(rest);
            let derived: Value =
                serde_json::from_str(&table.handle_derive(&dir.context(), &body).unwrap()).unwrap();
            assert!(derived.get("stamped").is_none(), "{rest}");
            let put: Value =
                serde_json::from_str(&table.handle_put(&dir.context(), &body).unwrap()).unwrap();
            assert!(put.get("stamped").is_none(), "{rest}");
            assert_eq!(
                dir.read(READINGS_FILE),
                format!("{MOSS_READING}\n{FERN_READING}\n"),
                "{rest}"
            );
        }
        assert!(table.calls().is_empty());
    }

    #[test]
    fn a_stamp_that_changes_nothing_reports_nothing() {
        let dir = fixture::temp_dir();
        let table = Readings::default();
        // The title was typed into, which this stamp does nothing about.
        let body = readings_body(r#","edited":[{"line":1,"fields":["title"]}]"#);

        let derived: Value =
            serde_json::from_str(&table.handle_derive(&dir.context(), &body).unwrap()).unwrap();
        assert!(derived.get("stamped").is_none());
        let put: Value =
            serde_json::from_str(&table.handle_put(&dir.context(), &body).unwrap()).unwrap();
        let keys: Vec<&str> = put
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, ["derived", "errors", "version"]);
        assert_eq!(table.calls().len(), 2);

        // Nor does one that sets a field to what it already held.
        let checked = format!(
            r#"{{"rows":[{{"title":"Moss","value":1,"checked":"{WRITE_DAY}"}}],"edited":[{{"line":1,"fields":["value"]}}]}}"#
        );
        let put: Value =
            serde_json::from_str(&table.handle_put(&dir.context(), &checked).unwrap()).unwrap();
        assert!(put.get("stamped").is_none());
    }

    #[test]
    fn an_edit_on_a_line_the_body_does_not_have_is_a_bad_request() {
        let dir = fixture::temp_dir();
        dir.write(READINGS_FILE, MOSS_READING);
        let table = Readings::default();

        for line in [0, 3] {
            let body = readings_body(&format!(
                r#","edited":[{{"line":1,"fields":["value"]}},{{"line":{line},"fields":["value"]}}]"#
            ));
            let refused = table.handle_derive(&dir.context(), &body).unwrap_err();
            assert_eq!(refused.status, 400);
            assert_eq!(
                refused.message,
                format!("edited names line {line}, and the body has 2 rows")
            );
            let refused = table.handle_put(&dir.context(), &body).unwrap_err();
            assert_eq!(refused.status, 400);
        }
        assert!(table.calls().is_empty());
        assert_eq!(dir.read(READINGS_FILE), format!("{MOSS_READING}\n"));

        let one =
            format!(r#"{{"rows":[{MOSS_READING}],"edited":[{{"line":2,"fields":["value"]}}]}}"#);
        assert_eq!(
            table
                .handle_derive(&dir.context(), &one)
                .unwrap_err()
                .message,
            "edited names line 2, and the body has 1 row"
        );
    }

    #[test]
    fn a_stamp_that_fails_leaves_the_file_as_it_was() {
        let dir = fixture::temp_dir();
        dir.write(READINGS_FILE, MOSS_READING);
        let read_at = dir.context().version(READINGS_FILE).unwrap();
        let (ctx, told) = telling(&dir, Some("The push to origin failed."));
        let table = Readings {
            fails: true,
            ..Default::default()
        };

        let body = readings_body(&format!(
            r#","version":"{read_at}","edited":[{{"line":2,"fields":["value"]}}]"#
        ));
        let failed = table.handle_put(&ctx, &body).unwrap_err();
        assert_eq!(failed.status, 500);
        assert!(failed.message.contains("rate"), "{}", failed.message);

        // Nothing was written, so the app was told nothing, and the version
        // the client holds is still the file's.
        assert!(told.lock().unwrap().is_empty());
        assert_eq!(dir.read(READINGS_FILE), format!("{MOSS_READING}\n"));
        assert_eq!(dir.context().version(READINGS_FILE).unwrap(), read_at);
    }

    #[test]
    fn a_refused_write_is_not_stamped() {
        let dir = fixture::temp_dir();
        dir.write(READINGS_FILE, MOSS_READING);
        let table = Readings::default();

        let body = readings_body(r#","version":"stale","edited":[{"line":1,"fields":["value"]}]"#);
        assert_eq!(
            table.handle_put(&dir.context(), &body).unwrap_err().status,
            409
        );
        assert!(table.calls().is_empty());
    }

    #[test]
    fn edits_say_which_fields_of_which_rows_were_typed_into() {
        let edits = Edits::new()
            .with(4, ["value"])
            .with(1, ["currency", "value"])
            .with(4, ["title"])
            .with(2, Vec::<String>::new());

        assert!(!edits.is_empty());
        assert!(Edits::new().is_empty());
        let rows: Vec<(usize, Vec<&str>)> = edits
            .iter()
            .map(|(index, fields)| (index, fields.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(
            rows,
            [(1, vec!["currency", "value"]), (4, vec!["title", "value"])]
        );

        assert!(edits.touched(1, "currency"));
        assert!(!edits.touched(1, "title"));
        assert!(!edits.touched(2, "value"));
        assert_eq!(edits.rows_touching(&["value"]).collect::<Vec<_>>(), [1, 4]);
        assert_eq!(edits.rows_touching(&["title"]).collect::<Vec<_>>(), [4]);
        assert_eq!(
            edits
                .rows_touching(&["currency", "title"])
                .collect::<Vec<_>>(),
            [1, 4]
        );
        assert_eq!(edits.rows_touching(&["fx"]).count(), 0);
    }

    #[test]
    fn edits_built_by_hand_are_what_a_request_would_build() {
        let request: RowsRequest<Reading> = parse_body(&format!(
            r#"{{"rows":[{MOSS_READING},{FERN_READING}],
                "edited":[{{"line":2,"fields":["value"]}},{{"line":1,"fields":["title"]}},
                          {{"line":2,"fields":["title"]}}]}}"#
        ))
        .unwrap();
        assert_eq!(
            edits_of(&request.edited, request.rows.len()).unwrap(),
            Edits::new().with(0, ["title"]).with(1, ["title", "value"])
        );
    }

    // ── Overviews ──────────────────────────────────────────────────────────

    const PURCHASES_FILE: &str = "Purchases.jsonl";

    #[derive(Debug, Serialize, Deserialize)]
    struct Purchase {
        branch: String,
        item: String,
        cost: f64,
    }

    /// A table grouped by branch, a group for each of `branches` headed with
    /// what it spent under `under`, and a footer with what all of them spent.
    struct Purchases {
        branches: &'static [&'static str],
        under: &'static str,
    }

    impl Default for Purchases {
        fn default() -> Self {
            Self {
                branches: &["cen", "est"],
                under: "cost",
            }
        }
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

        fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
            Ok(Schema::new([
                Column::string("item", "Item"),
                Column::number("cost", "Cost"),
            ])
            .group_by("branch"))
        }

        fn validate(
            &self,
            _rows: &[Purchase],
            _ctx: &Context,
        ) -> Result<Vec<ValidationError>, ApiError> {
            Ok(Vec::new())
        }

        fn overview(&self, rows: &[Purchase], _ctx: &Context) -> Result<Overview, ApiError> {
            let spent = |branch: Option<&str>| -> f64 {
                rows.iter()
                    .filter(|row| branch.is_none_or(|b| row.branch == b))
                    .map(|row| row.cost)
                    .sum()
            };
            Ok(Overview::new()
                .groups(self.branches.iter().map(|branch| {
                    RowGroup::new(*branch, branch.to_uppercase())
                        .value(self.under, spent(Some(branch)))
                }))
                .footer(Footer::new("All branches").value(self.under, spent(None))))
        }
    }

    const ATLAS: &str = r#"{"branch":"cen","item":"Atlas","cost":40.0}"#;
    const GLOBE: &str = r#"{"branch":"est","item":"Globe","cost":12.5}"#;

    /// The overview of a central branch that spent `cen` and an eastern one
    /// that spent `est`.
    fn spent(cen: f64, est: f64) -> Value {
        serde_json::json!({
            "groups": [{ "key": "cen", "title": "CEN", "values": { "cost": cen } },
                       { "key": "est", "title": "EST", "values": { "cost": est } }],
            "footer": { "title": "All branches", "values": { "cost": cen + est } } })
    }

    #[test]
    fn every_answer_carries_the_overview_of_the_rows_it_is_about() {
        let dir = fixture::temp_dir();
        dir.write(PURCHASES_FILE, ATLAS);
        let table = Purchases::default();

        let got: Value = serde_json::from_str(&table.handle_get(&dir.context()).unwrap()).unwrap();
        assert_eq!(got["overview"], spent(40.0, 0.0));
        assert_eq!(got["schema"]["group_by"], "branch");

        // A derive's and a write's are of the rows they were sent, so a total
        // follows what is typed before anything is written.
        let body = format!(r#"{{"rows":[{ATLAS},{GLOBE}]}}"#);
        let derived: Value =
            serde_json::from_str(&table.handle_derive(&dir.context(), &body).unwrap()).unwrap();
        assert_eq!(derived["overview"], spent(40.0, 12.5));
        assert_eq!(dir.read(PURCHASES_FILE), format!("{ATLAS}\n"));

        let put: Value =
            serde_json::from_str(&table.handle_put(&dir.context(), &body).unwrap()).unwrap();
        assert_eq!(put["overview"], spent(40.0, 12.5));
        assert_eq!(dir.read(PURCHASES_FILE), format!("{ATLAS}\n{GLOBE}\n"));
    }

    #[test]
    fn an_overview_that_says_nothing_adds_no_key_to_any_answer() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);
        let body = format!(r#"{{"rows":[{}]}}"#, fixture::MOSS);
        let keys = |answer: String| -> Vec<String> {
            let v: Value = serde_json::from_str(&answer).unwrap();
            v.as_object().unwrap().keys().cloned().collect()
        };

        // The keys a table that leaves `overview` alone answers with.
        assert_eq!(
            keys(Books.handle_get(&dir.context()).unwrap()),
            ["derived", "errors", "rows", "schema", "siblings", "version"]
        );
        assert_eq!(
            keys(Books.handle_derive(&dir.context(), &body).unwrap()),
            ["derived", "errors"]
        );
        assert_eq!(
            keys(Books.handle_put(&dir.context(), &body).unwrap()),
            ["derived", "errors", "version"]
        );

        // A table with groups to head adds the one key.
        dir.write(PURCHASES_FILE, ATLAS);
        let grouped = format!(r#"{{"rows":[{ATLAS}]}}"#);
        let table = Purchases::default();
        assert_eq!(
            keys(table.handle_derive(&dir.context(), &grouped).unwrap()),
            ["derived", "errors", "overview"]
        );
    }

    #[test]
    fn two_groups_with_one_key_fail_every_request_that_builds_them() {
        let dir = fixture::temp_dir();
        dir.write(PURCHASES_FILE, ATLAS);
        let table = Purchases {
            branches: &["cen", "est", "cen"],
            ..Default::default()
        };
        let body = format!(r#"{{"rows":[{ATLAS},{GLOBE}]}}"#);

        for failed in [
            table.handle_get(&dir.context()).unwrap_err(),
            table.handle_derive(&dir.context(), &body).unwrap_err(),
            table.handle_put(&dir.context(), &body).unwrap_err(),
        ] {
            assert_eq!(failed.status, 500);
            for named in ["\"purchases\"", "\"cen\""] {
                assert!(failed.message.contains(named), "{}", failed.message);
            }
        }
        // The write that failed left the file as it was.
        assert_eq!(dir.read(PURCHASES_FILE), format!("{ATLAS}\n"));
    }

    #[test]
    fn a_value_under_a_field_no_column_has_fails_a_read() {
        let dir = fixture::temp_dir();
        dir.write(PURCHASES_FILE, ATLAS);
        let table = Purchases {
            under: "spent",
            ..Default::default()
        };

        let failed = table.handle_get(&dir.context()).unwrap_err();
        assert_eq!(failed.status, 500);
        for named in ["\"purchases\"", "\"spent\""] {
            assert!(failed.message.contains(named), "{}", failed.message);
        }

        // A derive and a write build no schema to check it against, and are
        // answered; the page that read the table first was refused.
        let body = format!(r#"{{"rows":[{ATLAS}]}}"#);
        assert!(table.handle_derive(&dir.context(), &body).is_ok());
        assert!(table.handle_put(&dir.context(), &body).is_ok());
    }

    #[test]
    fn every_computed_column_names_a_key_the_derivation_emits() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);

        let v: Value = serde_json::from_str(&Books.handle_get(&dir.context()).unwrap()).unwrap();
        let derived = v["derived"][0].as_object().unwrap();

        let mut checked = 0;
        for column in v["schema"]["columns"].as_array().unwrap() {
            if column["type"] == "computed" {
                let from = column["from"].as_str().unwrap();
                assert!(derived.contains_key(from), "derivation lacks {from}");
                checked += 1;
            }
        }
        assert!(checked > 0, "the fixture has no computed column to check");
    }

    #[test]
    fn the_switcher_defaults_to_the_listed_views_then_the_listed_tables() {
        struct Story;
        impl ViewLogic for Story {
            fn name(&self) -> &'static str {
                "story"
            }
            fn title(&self) -> &'static str {
                "Story"
            }
            fn in_switcher(&self) -> bool {
                false
            }
            fn render(&self, _args: &ViewArgs, _ctx: &Context) -> Result<ViewData, ApiError> {
                Ok(ViewData::new())
            }
        }

        struct Lookup;
        impl TableLogic for Lookup {
            type Row = Genre;
            fn name(&self) -> &'static str {
                "lookup"
            }
            fn file(&self) -> &'static str {
                GENRES_FILE
            }
            fn title(&self) -> &'static str {
                "Lookup"
            }
            fn in_switcher(&self) -> bool {
                false
            }
            fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
                Ok(Schema::new([Column::string("genre", "Genre")]))
            }
            fn validate(
                &self,
                _rows: &[Genre],
                _ctx: &Context,
            ) -> Result<Vec<ValidationError>, ApiError> {
                Ok(Vec::new())
            }
        }

        struct Mixed;
        impl App for Mixed {
            fn name(&self) -> &str {
                "Mixed"
            }
            fn tables(&self) -> Vec<&dyn Table> {
                vec![&Books, &Lookup, &Genres]
            }
            fn views(&self) -> Vec<&dyn View> {
                vec![&Story, &fixture::OnLoan, &fixture::Shelf]
            }
        }

        assert_eq!(Mixed.switcher(), ["on-loan", "shelf", "books", "genres"]);
        assert_eq!(fixture::Plain::new().switcher(), ["books"]);

        struct Linked;
        impl App for Linked {
            fn name(&self) -> &str {
                "Linked"
            }
            fn tables(&self) -> Vec<&dyn Table> {
                vec![&Books]
            }
            fn views(&self) -> Vec<&dyn View> {
                vec![&fixture::OnLoan]
            }
            fn links(&self) -> Vec<Link> {
                vec![
                    Link::new(
                        "ledger",
                        "Ledger",
                        "ms-excel:ofe|u|https://example.com/L.xlsx",
                    ),
                    Link::new("catalogue", "Catalogue", "https://example.com/"),
                ]
            }
        }
        assert_eq!(
            Linked.switcher(),
            ["on-loan", "books", "ledger", "catalogue"]
        );
    }

    /// A table whose page shows one genre at a time, chosen by a parameter,
    /// and which notes the genre each of its hooks was asked under.
    #[derive(Default)]
    struct ByGenre {
        seen: Mutex<Vec<(&'static str, Option<String>)>>,
    }

    impl ByGenre {
        fn note(&self, hook: &'static str, ctx: &Context) {
            let genre = ctx.args().get("genre").map(str::to_string);
            self.seen.lock().unwrap().push((hook, genre));
        }

        /// The genre each hook was asked under, the last time it was asked.
        fn asked(&self, hook: &str) -> Option<String> {
            self.seen
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|(seen, _)| *seen == hook)
                .and_then(|(_, genre)| genre.clone())
        }
    }

    impl TableLogic for ByGenre {
        type Row = Book;
        fn name(&self) -> &'static str {
            "by-genre"
        }
        fn file(&self) -> &'static str {
            BOOKS_FILE
        }
        fn title(&self) -> &'static str {
            "By genre"
        }
        fn params(&self, ctx: &Context) -> Result<Vec<Param>, ApiError> {
            self.note("params", ctx);
            Ok(vec![
                Param::select("genre", "Genre", ["Reference", "Travel", "Poetry"])
                    .default("Reference"),
            ])
        }
        fn shows(&self, row: &Book, ctx: &Context) -> bool {
            ctx.args().get("genre") == Some(row.genre.as_str())
        }
        fn schema(&self, ctx: &Context) -> Result<Schema, ApiError> {
            self.note("schema", ctx);
            let genre = ctx.args().get_or("genre", "");
            Ok(Schema::new([Column::string("title", "Title")])
                .new_row(NewRow::new().with("title", "").with("genre", genre)))
        }
        fn validate(&self, rows: &[Book], ctx: &Context) -> Result<Vec<ValidationError>, ApiError> {
            self.note("validate", ctx);
            Ok(rows
                .iter()
                .enumerate()
                .filter(|(_, row)| row.title.is_empty())
                .map(|(idx, _)| ValidationError::field(idx + 1, "title", "say what it is"))
                .collect())
        }
        fn derive(&self, rows: &[Book], ctx: &Context) -> Result<Vec<Value>, ApiError> {
            self.note("derive", ctx);
            Ok(rows.iter().map(|_| serde_json::json!({})).collect())
        }
        fn stamp(
            &self,
            _rows: &mut [Book],
            _edits: &Edits,
            _stamping: Stamping,
            ctx: &Context,
        ) -> Result<Option<String>, ApiError> {
            self.note("stamp", ctx);
            Ok(None)
        }
        fn overview(&self, _rows: &[Book], ctx: &Context) -> Result<Overview, ApiError> {
            self.note("overview", ctx);
            Ok(Overview::new().footer(Footer::new(ctx.args().get_or("genre", "none"))))
        }
        fn siblings(&self, ctx: &Context) -> Result<Value, ApiError> {
            self.note("siblings", ctx);
            Ok(serde_json::json!({}))
        }
    }

    /// Four books, two of each of two genres, alternating.
    const MIXED: &str = concat!(
        r#"{"title":"Atlas","genre":"Travel","subgenre":"Maps"}"#,
        "\n",
        r#"{"title":"Bestiary","genre":"Reference","subgenre":"Nature"}"#,
        "\n",
        r#"{"title":"Coastline","genre":"Travel","subgenre":"Walks"}"#,
        "\n",
        r#"{"title":"Dictionary","genre":"Reference","subgenre":"Words"}"#,
        "\n",
    );

    fn asked(pairs: &[(&str, &str)]) -> ViewArgs {
        pairs.iter().fold(ViewArgs::new(), |args, (key, value)| {
            args.with(*key, *value)
        })
    }

    fn titles(file: &str) -> Vec<String> {
        file.lines()
            .map(|line| {
                serde_json::from_str::<Value>(line).unwrap()["title"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn settled_arguments_reach_every_hook_of_a_read() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, MIXED);
        let table = ByGenre::default();

        let ctx = dir.context().with_args(asked(&[("genre", "Travel")]));
        let v: Value = serde_json::from_str(&table.handle_get(&ctx).unwrap()).unwrap();
        for hook in ["schema", "validate", "derive", "overview", "siblings"] {
            assert_eq!(table.asked(hook).as_deref(), Some("Travel"), "{hook}");
        }
        assert_eq!(v["schema"]["new_row"]["defaults"]["genre"], "Travel");
        assert_eq!(v["overview"]["footer"]["title"], "Travel");

        // An address that names no genre is answered with the default, which
        // `params` itself is asked before it is filled in.
        let v: Value = serde_json::from_str(&table.handle_get(&dir.context()).unwrap()).unwrap();
        assert_eq!(table.asked("params"), None);
        assert_eq!(table.asked("schema").as_deref(), Some("Reference"));
        assert_eq!(v["args"], serde_json::json!({ "genre": "Reference" }));
    }

    #[test]
    fn settled_arguments_reach_the_stamp_of_a_derive_and_a_write() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, MIXED);
        let table = ByGenre::default();
        let body = r#"{"rows":[{"title":"Atlas","genre":"Travel","subgenre":"Maps"}],
                       "edited":[{"line":1,"fields":["title"]}]}"#;

        let ctx = dir.context().with_args(asked(&[("genre", "Travel")]));
        table.handle_derive(&ctx, body).unwrap();
        assert_eq!(table.asked("stamp").as_deref(), Some("Travel"));
        assert_eq!(table.asked("derive").as_deref(), Some("Travel"));

        // An answer the select does not offer falls back to the default.
        let ctx = dir.context().with_args(asked(&[("genre", "Opera")]));
        table.handle_put(&ctx, body).unwrap();
        assert_eq!(table.asked("stamp").as_deref(), Some("Reference"));
        assert_eq!(table.asked("overview").as_deref(), Some("Reference"));
    }

    #[test]
    fn a_read_sends_the_rows_shows_keeps_in_file_order() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, MIXED);
        let ctx = dir
            .context()
            .with_args(asked(&[("genre", "Travel"), ("from", "card")]));

        let v: Value = serde_json::from_str(&ByGenre::default().handle_get(&ctx).unwrap()).unwrap();
        let shown: Vec<&str> = v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["title"].as_str().unwrap())
            .collect();
        assert_eq!(shown, ["Atlas", "Coastline"]);
        assert_eq!(v["derived"].as_array().unwrap().len(), 2);
        assert_eq!(v["params"][0]["key"], "genre");
        // A key no parameter declares is kept.
        assert_eq!(
            v["args"],
            serde_json::json!({ "genre": "Travel", "from": "card" })
        );
        // The version is of the whole file.
        assert_eq!(v["version"], dir.context().version(BOOKS_FILE).unwrap());
    }

    #[test]
    fn an_error_counts_its_line_within_the_rows_shown() {
        let dir = fixture::temp_dir();
        dir.write(
            BOOKS_FILE,
            &format!(
                "{MIXED}{}\n",
                r#"{"title":"","genre":"Travel","subgenre":"Maps"}"#
            ),
        );
        let ctx = dir.context().with_args(asked(&[("genre", "Travel")]));

        let v: Value = serde_json::from_str(&ByGenre::default().handle_get(&ctx).unwrap()).unwrap();
        assert_eq!(v["errors"][0]["line"], 3);
    }

    #[test]
    fn a_table_with_no_parameters_sends_neither_params_nor_args() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, fixture::MOSS);
        let ctx = dir.context().with_args(asked(&[("genre", "Travel")]));

        let v: Value = serde_json::from_str(&Books.handle_get(&ctx).unwrap()).unwrap();
        assert!(v.get("params").is_none());
        assert!(v.get("args").is_none());
        assert_eq!(v["rows"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_write_puts_the_rows_it_was_sent_where_the_first_row_shown_was() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, MIXED);
        let ctx = dir.context().with_args(asked(&[("genre", "Reference")]));
        let body = r#"{"rows":[
            {"title":"Encyclopaedia","genre":"Reference","subgenre":"All"},
            {"title":"Dictionary","genre":"Reference","subgenre":"Words"},
            {"title":"Field guide","genre":"Travel","subgenre":"Walks"}]}"#;

        ByGenre::default().handle_put(&ctx, body).unwrap();
        // The rows the page did not show stay where they were; what it sent
        // replaces the two it did, from where the first of them was, and a
        // row of another genre is written all the same.
        assert_eq!(
            titles(&dir.read(BOOKS_FILE)),
            [
                "Atlas",
                "Encyclopaedia",
                "Dictionary",
                "Field guide",
                "Coastline"
            ]
        );
    }

    #[test]
    fn a_write_where_no_row_was_shown_appends_the_rows_it_was_sent() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, MIXED);
        let ctx = dir.context().with_args(asked(&[("genre", "Poetry")]));
        let body = r#"{"rows":[{"title":"Elegies","genre":"Poetry","subgenre":"Verse"}]}"#;

        ByGenre::default().handle_put(&ctx, body).unwrap();
        assert_eq!(
            titles(&dir.read(BOOKS_FILE)),
            ["Atlas", "Bestiary", "Coastline", "Dictionary", "Elegies"]
        );
    }

    #[test]
    fn a_write_of_no_rows_takes_out_only_the_rows_shown() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, MIXED);
        let ctx = dir.context().with_args(asked(&[("genre", "Travel")]));

        ByGenre::default()
            .handle_put(&ctx, r#"{"rows":[]}"#)
            .unwrap();
        assert_eq!(titles(&dir.read(BOOKS_FILE)), ["Bestiary", "Dictionary"]);
    }

    #[test]
    fn a_write_is_refused_after_a_change_to_rows_it_did_not_show() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, MIXED);
        let travel = || dir.context().with_args(asked(&[("genre", "Travel")]));
        let read: Value =
            serde_json::from_str(&ByGenre::default().handle_get(&travel()).unwrap()).unwrap();
        let version = read["version"].as_str().unwrap();

        // Another genre's row changes after the read.
        dir.write(BOOKS_FILE, &MIXED.replace("Bestiary", "Herbal"));
        let body = format!(
            r#"{{"rows":[{{"title":"Atlas","genre":"Travel","subgenre":"Maps"}}],"version":"{version}"}}"#
        );
        let refused = ByGenre::default().handle_put(&travel(), &body).unwrap_err();
        assert_eq!(refused.status, 409);
        assert!(dir.read(BOOKS_FILE).contains("Herbal"));
    }

    #[test]
    fn a_table_with_no_parameters_writes_over_a_file_it_cannot_read() {
        let dir = fixture::temp_dir();
        dir.write(GENRES_FILE, "not a row\n");
        let body = format!(r#"{{"rows":[{}]}}"#, fixture::NATURAL_HISTORY);

        Genres.handle_put(&dir.context(), &body).unwrap();
        assert_eq!(
            dir.read(GENRES_FILE),
            format!("{}\n", fixture::NATURAL_HISTORY)
        );
    }

    #[test]
    fn a_table_with_parameters_refuses_to_write_into_a_file_it_cannot_read() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, "not a row\n");
        let ctx = dir.context().with_args(asked(&[("genre", "Travel")]));
        let body = r#"{"rows":[{"title":"Atlas","genre":"Travel","subgenre":"Maps"}]}"#;

        let refused = ByGenre::default().handle_put(&ctx, body).unwrap_err();
        assert_eq!(refused.status, 500);
        assert!(refused.message.contains(BOOKS_FILE));
        assert_eq!(dir.read(BOOKS_FILE), "not a row\n");
    }

    #[test]
    fn the_merge_writes_nothing_itself() {
        let dir = fixture::temp_dir();
        dir.write(BOOKS_FILE, MIXED);
        let ctx = dir.context().with_args(asked(&[("genre", "Travel")]));

        let text = ByGenre::default().whole_file(&ctx, Vec::new()).unwrap();
        assert_eq!(titles(&text), ["Bestiary", "Dictionary"]);
        assert_eq!(dir.read(BOOKS_FILE), MIXED);
    }

    #[test]
    #[should_panic(expected = "has a parameter keyed \"table\"")]
    fn a_table_parameter_keyed_like_the_address_is_refused() {
        struct Clashing;
        impl TableLogic for Clashing {
            type Row = Book;
            fn name(&self) -> &'static str {
                "clashing"
            }
            fn file(&self) -> &'static str {
                BOOKS_FILE
            }
            fn title(&self) -> &'static str {
                "Clashing"
            }
            fn params(&self, _ctx: &Context) -> Result<Vec<Param>, ApiError> {
                Ok(vec![Param::string("table", "Table")])
            }
            fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
                Ok(Schema::new([Column::string("title", "Title")]))
            }
            fn validate(
                &self,
                _rows: &[Book],
                _ctx: &Context,
            ) -> Result<Vec<ValidationError>, ApiError> {
                Ok(Vec::new())
            }
        }
        struct Clash;
        impl App for Clash {
            fn name(&self) -> &str {
                "Clash"
            }
            fn tables(&self) -> Vec<&dyn Table> {
                vec![&Clashing]
            }
        }

        let _ = crate::Server::new(Clash);
    }

    #[test]
    fn the_arguments_are_empty_outside_a_table_request() {
        struct Asking(Mutex<Option<usize>>);
        impl ViewLogic for Asking {
            fn name(&self) -> &'static str {
                "asking"
            }
            fn title(&self) -> &'static str {
                "Asking"
            }
            fn render(&self, _args: &ViewArgs, ctx: &Context) -> Result<ViewData, ApiError> {
                *self.0.lock().unwrap() = Some(ctx.args().len());
                Ok(ViewData::new())
            }
        }

        let dir = fixture::temp_dir();
        assert!(dir.context().args().is_empty());

        let view = Asking(Mutex::new(None));
        let query = BTreeMap::from([("genre".to_string(), "Travel".to_string())]);
        View::handle_get(&view, &query, &dir.context()).unwrap();
        assert_eq!(*view.0.lock().unwrap(), Some(0));
    }
}
