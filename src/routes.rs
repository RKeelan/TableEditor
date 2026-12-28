//! Turning one HTTP request into one response.
//!
//! The control endpoints come first, then the views, then the table API, then
//! the files of the app's icon, then the page. `GET /api/health` and `POST /api/shutdown` manage the
//! process, `GET /api/app` describes the shell, `/api/views/<view>` reaches a
//! view and `/api/views/<view>/actions/<name>` reaches what one of its buttons
//! writes, `/api/frames/<frame>` serves one of the app's own pages, and `/api/<table>` reaches a table's read, write, derive and
//! version endpoints.
//!
//! A request that names no endpoint this server has is answered before the
//! `Data/` directory is looked for, so a wrong method or a wrong path says so
//! plainly rather than reporting a missing data directory.
//!
//! Every endpoint that writes is held to two further rules; see
//! [`refuse_write`].
//!
//! `before_write` and `page_opened` are called here, around the requests they
//! belong to. `after_write` is called by a table's save and a view's action
//! once they have written, so that what the app says about the write is part
//! of their answer; what this module does is hand them a context carrying it.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, anyhow};
use serde::Serialize;
use tiny_http::{Header, Method, Request, Response};

use crate::context::Context;
use crate::error::ApiError;
use crate::head;
use crate::table::{App, Frame, Front, Lower, Placement, Table, listed_in_order};
use crate::view::ViewArgs;

const JSON: &str = "application/json";
const HTML: &str = "text/html; charset=utf-8";
const TEXT: &str = "text/plain; charset=utf-8";

/// An icon's files change only with the binary that serves them, so a browser
/// may keep them for a week rather than asking on every page load.
const ICON_CACHE: &str = "public, max-age=604800";

/// The path segments the editor takes for itself, which no table, view, frame
/// or link may use as a name. `app`, `health` and `shutdown` are the control
/// endpoints; `views` is the prefix a view is reached under, and `frames` a
/// frame; `derive` is the
/// name of one of a table's endpoints; `stop` is the subcommand clap reads
/// before the positional name; and the rest are the files of an app's icon,
/// served at the root.
pub(crate) const RESERVED_NAMES: [&str; 14] = [
    "android-chrome-192x192",
    "android-chrome-512x512",
    "app",
    "apple-touch-icon",
    "derive",
    "favicon-16x16",
    "favicon-32x32",
    "frames",
    "health",
    "icon",
    "manifest",
    "shutdown",
    "stop",
    "views",
];

/// Answer one request. An error here is a failure to send a response at all;
/// a failure to serve the request is reported to the client as a status.
///
/// `shared` is the app, held so that a request that writes can carry a hook
/// into it on its context; see [`writing`]. `named` is the directory the
/// server was told the tables are in, if it was told one; see [`context`].
pub(crate) fn handle(
    mut request: Request,
    shared: &Arc<dyn App>,
    index_html: &str,
    api_only: bool,
    named: Option<&Path>,
) -> Result<()> {
    let app: &dyn App = shared.as_ref();
    let method = request.method().clone();
    let path = request.url().split('?').next().unwrap_or("").to_string();

    match path.as_str() {
        "/api/health" => {
            if method != Method::Get {
                return respond_json(request, Err(wrong_method()));
            }
            return respond_json(request, health_payload(app));
        }
        "/api/shutdown" => {
            if method != Method::Post {
                return respond_json(request, Err(wrong_method()));
            }
            // Held to where it came from, as a write is, but not to the
            // content type, which the launcher's own probe does not send.
            if !is_from_our_page(&request) {
                return respond_json(
                    request,
                    Err(ApiError::new(
                        403,
                        "a shutdown has to come from a page this server served",
                    )),
                );
            }
            respond_json(request, Ok(r#"{"status":"stopping"}"#.to_string()))?;
            std::process::exit(0);
        }
        "/api/app" => {
            if method != Method::Get {
                return respond_json(request, Err(wrong_method()));
            }
            // The page asks this once as it loads, which is what makes it the
            // moment the page is opened. The shell is described whether or not
            // there are tables to be found, so the hook is skipped rather than
            // the answer failed where there are none.
            if let Ok(ctx) = context(named) {
                app.page_opened(&ctx);
            }
            return respond_json(request, app_payload(app));
        }
        _ => {}
    }
    if let Some((view, action)) = parse_action_route(app, &path) {
        if method != Method::Post {
            return respond_json(request, Err(wrong_method()));
        }
        let args = parse_query(request.url());
        let result = match refuse_write(&request) {
            Some(refusal) => Err(refusal),
            None => read_body(&mut request).and_then(|body| {
                let ctx = writing(context(named)?, shared);
                app.before_write(&ctx);
                view.handle_action(&action, &args, &body, &ctx)
            }),
        };
        return respond_json(request, result);
    }
    if let Some(view) = parse_view_route(app, &path) {
        if method != Method::Get {
            return respond_json(request, Err(wrong_method()));
        }
        let args = parse_query(request.url());
        let result = context(named).and_then(|ctx| view.handle_get(&args, &ctx));
        return respond_json(request, result);
    }
    if let Some(frame) = parse_frame_route(app, &path) {
        if method != Method::Get {
            return respond_json(request, Err(wrong_method()));
        }
        return respond_with(
            request,
            200,
            &[("Content-Type", HTML), ("Cache-Control", NO_STORE)],
            frame.html().as_bytes(),
        );
    }
    if let Some(route) = parse_api_route(app, &path) {
        let result = dispatch(&mut request, &method, &route, shared, named);
        return respond_json(request, result);
    }
    // The icon's files are answered in every mode, as the API is. A `HEAD` is
    // answered as a `GET` is, and tiny_http leaves the body out.
    if (method == Method::Get || method == Method::Head)
        && let Some((content_type, body)) = head::asset(app, &path)
    {
        return respond_with(
            request,
            200,
            &[
                ("Content-Type", content_type),
                ("Cache-Control", ICON_CACHE),
            ],
            &body,
        );
    }
    if method == Method::Get && (path == "/" || path == "/index.html") {
        if api_only {
            return respond(
                request,
                404,
                TEXT,
                b"UI is served by Bun's dev server in dev mode",
            );
        }
        return respond(request, 200, HTML, index_html.as_bytes());
    }
    // An address under /api is answered the way every other API failure is,
    // so a client reading `{"error": …}` reads this one too.
    if path.starts_with("/api/") || path == "/api" {
        return respond_json(
            request,
            Err(ApiError::new(404, format!("{path} is not an endpoint"))),
        );
    }
    respond(request, 404, TEXT, b"not found")
}

/// A request whose path is an endpoint and whose method it does not take.
fn wrong_method() -> ApiError {
    ApiError::new(405, "method not allowed for this endpoint")
}

/// Every answer under `/api/` is a live read of a file, and none of them is
/// worth keeping. A read of a table carries the version a later write is
/// checked against, so an answer served from a browser's cache would leave a
/// client holding a version the file does not have and every write it made
/// refused.
const NO_STORE: &str = "no-store";

fn respond_json(request: Request, result: Result<String, ApiError>) -> Result<()> {
    let (status, body) = match result {
        Ok(json) => (200, json),
        Err(err) => (err.status, error_json(&err.message)),
    };
    respond_with(
        request,
        status,
        &[("Content-Type", JSON), ("Cache-Control", NO_STORE)],
        body.as_bytes(),
    )
}

fn respond(request: Request, status: u16, content_type: &str, body: &[u8]) -> Result<()> {
    respond_with(request, status, &[("Content-Type", content_type)], body)
}

/// Send one response, carrying the headers given.
fn respond_with(
    request: Request,
    status: u16,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Result<()> {
    let mut response = Response::from_data(body.to_vec()).with_status_code(status);
    for (name, value) in headers {
        let header = Header::from_bytes(name.as_bytes(), value.as_bytes())
            .map_err(|_| anyhow!("invalid {name} header"))?;
        response = response.with_header(header);
    }
    request
        .respond(response)
        .map_err(|e| anyhow!("failed to send response: {e}"))?;
    Ok(())
}

/// Parse an `/api/views/<view>` path into the view it names. Returns `None`
/// for any other path, and for a view nobody serves, which is then a 404 like
/// any other unknown path.
fn parse_view_route<'a>(app: &'a dyn App, path: &str) -> Option<&'a dyn crate::view::View> {
    // The segment is decoded, so a name written out with an escape or two
    // reaches the view it names.
    app.view(&decode(path.strip_prefix("/api/views/")?))
}

/// Parse an `/api/frames/<frame>` path into the frame it names, on the same
/// terms.
fn parse_frame_route(app: &dyn App, path: &str) -> Option<Frame> {
    let name = decode(path.strip_prefix("/api/frames/")?);
    app.frames().into_iter().find(|frame| frame.name() == name)
}

/// Parse an `/api/views/<view>/actions/<name>` path into the view and the
/// action it names.
///
/// Both segments are decoded, so an action whose name holds a space or a slash
/// reaches the button that named it. The name is one segment: a path with
/// anything further on the end names no action.
///
/// Decoding is the one the query string uses, so a `+` in the path reads as a
/// space here as well. An action named with a plus in it is therefore reached
/// only by percent-encoding it, which is what the bundle writes; a hand-typed
/// address would have to do the same.
fn parse_action_route<'a>(
    app: &'a dyn App,
    path: &str,
) -> Option<(&'a dyn crate::view::View, String)> {
    let (view, action) = path
        .strip_prefix("/api/views/")?
        .split_once("/actions/")
        .filter(|(_, action)| !action.is_empty() && !action.contains('/'))?;
    Some((app.view(&decode(view))?, decode(action)))
}

/// The parameters an address carries, decoded.
///
/// Values arrive form-encoded, so `+` is a space and `%` introduces a byte.
/// A pair with no `=` is a key with an empty value, and a `%` that is not two
/// hex digits is the character it is, since a reader typing one into the
/// address bar meant it.
pub(crate) fn parse_query(url: &str) -> BTreeMap<String, String> {
    let mut args = BTreeMap::new();
    let Some((_, query)) = url.split_once('?') else {
        return args;
    };
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode(key);
        if !key.is_empty() {
            args.insert(key, decode(value));
        }
    }
    args
}

fn decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                // Checked first, since from_str_radix also takes a leading `+`.
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                    .ok()
                    .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    None => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A parsed `/api/<table>` route: which table, and which of its endpoints.
struct ApiRoute<'a> {
    table: &'a dyn Table,
    endpoint: Endpoint,
}

/// The endpoints under one table's path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Endpoint {
    /// `/api/<table>`, read and written.
    Rows,
    /// `/api/<table>/derive`.
    Derive,
    /// `/api/<table>/version`.
    Version,
}

/// Parse an `/api/<table>`, `/api/<table>/derive` or `/api/<table>/version`
/// path into a route. Returns `None` for any other path, so the caller falls
/// through to static serving.
fn parse_api_route<'a>(app: &'a dyn App, path: &str) -> Option<ApiRoute<'a>> {
    let rest = path.strip_prefix("/api/")?;
    let (name, endpoint) = if let Some(n) = rest.strip_suffix("/derive") {
        (n, Endpoint::Derive)
    } else if let Some(n) = rest.strip_suffix("/version") {
        (n, Endpoint::Version)
    } else {
        (rest, Endpoint::Rows)
    };
    Some(ApiRoute {
        table: app.table(&decode(name))?,
        endpoint,
    })
}

/// What a method and a route ask a table to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Get,
    Put,
    Derive,
    Version,
}

/// The action a method reaches on a table route, or `None` when the endpoint
/// does not take that method.
fn action(method: &Method, endpoint: Endpoint) -> Option<Action> {
    match (method, endpoint) {
        (&Method::Get, Endpoint::Rows) => Some(Action::Get),
        (&Method::Put, Endpoint::Rows) => Some(Action::Put),
        (&Method::Post, Endpoint::Derive) => Some(Action::Derive),
        (&Method::Get, Endpoint::Version) => Some(Action::Version),
        _ => None,
    }
}

/// Route a table request to its read, write, derive or version handler, reading
/// the request body where one is expected. The method is checked before the
/// `Data/` directory is resolved, so a wrong method is a 405 whether or not
/// there is a data directory to serve from.
///
/// A write is the one of the four the app's hooks are called around.
fn dispatch(
    request: &mut Request,
    method: &Method,
    route: &ApiRoute,
    app: &Arc<dyn App>,
    named: Option<&Path>,
) -> Result<String, ApiError> {
    let Some(action) = action(method, route.endpoint) else {
        return Err(wrong_method());
    };

    let body = match action {
        Action::Get | Action::Version => String::new(),
        Action::Put | Action::Derive => {
            if let Some(refusal) = refuse_write(request) {
                return Err(refusal);
            }
            read_body(request)?
        }
    };
    // The query string is the arguments the table is asked with, which it
    // settles against its page's parameters and its own.
    let ctx = context(named)?.with_args(ViewArgs::from_query(&parse_query(request.url())));
    serve_table(action, route.table, app, ctx, &body)
}

/// Answer one table's read, write, derive or version through `ctx`, which carries the
/// arguments the request was asked with. The table is placed on its page, and
/// a write or a derive first has the context see the rows the body carries
/// alongside for the other tables there.
fn serve_table(
    action: Action,
    table: &dyn Table,
    app: &Arc<dyn App>,
    ctx: Context,
    body: &str,
) -> Result<String, ApiError> {
    let page = Page::of(app.as_ref(), table);
    match action {
        // The version is of the whole file, whatever the page is asked, so it
        // needs neither the page nor the table's hooks: it is what a page
        // holding the table polls to learn whether the file has changed.
        Action::Version => to_json(&VersionPayload {
            version: ctx.version(table.data_file())?,
        }),
        Action::Get => table.handle_get(&ctx.placed(page.placement(table, &ctx)?)),
        Action::Put => {
            let ctx = writing(ctx, app);
            app.before_write(&ctx);
            page.overlay_alongside(table, &ctx, body)?;
            table.handle_put(&ctx.placed(page.placement(table, &ctx)?), body)
        }
        Action::Derive => {
            page.overlay_alongside(table, &ctx, body)?;
            table.handle_derive(&ctx.placed(page.placement(table, &ctx)?), body)
        }
    }
}

/// The tables drawn on one page: the table at its top, and the tables below
/// it. A table nothing is below, and that is below nothing, is a page alone.
struct Page<'a> {
    first: &'a dyn Table,
    lower: Vec<&'a dyn Table>,
}

impl<'a> Page<'a> {
    /// The page `table` is drawn on.
    fn of(app: &'a dyn App, table: &'a dyn Table) -> Self {
        let first = app
            .tables()
            .into_iter()
            .find(|t| t.tables_below().iter().any(|b| b.name() == table.route()))
            .unwrap_or(table);
        let lower = first
            .tables_below()
            .iter()
            .filter_map(|b| app.table(b.name()))
            .collect();
        Self { first, lower }
    }

    /// Where `table` sits on this page. A table below another is asked the
    /// page's parameters, which are the first table's, built from what the
    /// address asked as that table's own would be.
    fn placement(&self, table: &dyn Table, ctx: &Context) -> Result<Placement, ApiError> {
        if table.route() == self.first.route() {
            let below = self
                .first
                .tables_below()
                .iter()
                .filter_map(|b| {
                    let lower = self.lower.iter().find(|t| t.route() == b.name())?;
                    Some(Lower {
                        table: lower.route(),
                        title: b.is_titled().then(|| lower.heading()),
                    })
                })
                .collect();
            return Ok(Placement { above: None, below });
        }
        Ok(Placement {
            above: Some(self.first.controls(ctx)?),
            below: Vec::new(),
        })
    }

    /// Have the context answer reads of each table a body carries rows
    /// `alongside` for with those rows in its file. A table that is not on
    /// this page, or is the table the request is about, is a 400.
    fn overlay_alongside(
        &self,
        table: &dyn Table,
        ctx: &Context,
        body: &str,
    ) -> Result<(), ApiError> {
        // A body that is not JSON at all is the table's own handler's to
        // refuse, with the message it gives every such body.
        let Ok(serde_json::Value::Object(mut fields)) = serde_json::from_str(body) else {
            return Ok(());
        };
        let alongside = match fields.remove("alongside") {
            None => return Ok(()),
            Some(serde_json::Value::Object(alongside)) => alongside,
            Some(_) => {
                return Err(ApiError::bad_request(
                    "alongside has to be an object of rows by table",
                ));
            }
        };
        for (name, rows) in alongside {
            let other = std::iter::once(self.first)
                .chain(self.lower.iter().copied())
                .find(|t| t.route() == name && t.route() != table.route())
                .ok_or_else(|| {
                    ApiError::bad_request(format!(
                        "alongside names \"{name}\", which is not another table on the page of \"{}\"",
                        table.route()
                    ))
                })?;
            other.overlay(&ctx.placed(self.placement(other, ctx)?), rows)?;
        }
        Ok(())
    }
}

/// The context a request reads and writes through: rooted at the directory
/// the server was told the tables are in, or, where it was told none, at the
/// first `Data/` found walking up from the working directory.
fn context(named: Option<&Path>) -> Result<Context, ApiError> {
    match named {
        Some(dir) => Ok(Context::new(dir)),
        None => Context::find().map_err(|e| ApiError::server(e.to_string())),
    }
}

/// The context of a request that writes, which tells the app's `after_write`
/// what was written when the table's save or the view's action asks it to.
fn writing(ctx: Context, app: &Arc<dyn App>) -> Context {
    let app = Arc::clone(app);
    ctx.telling(move |ctx, written| app.after_write(ctx, written))
}

/// The most a request body may be: generous for a table of rows, and far short
/// of what it would take to exhaust a machine.
const BODY_LIMIT: usize = 16 * 1024 * 1024;

/// Read the request body, up to [`BODY_LIMIT`].
///
/// The reader is capped rather than trusted, because a body is read into
/// memory whole and `Content-Length` is the client's claim about it: an
/// unbounded read hands a stray or hostile request the process's memory. One
/// byte past the limit is read so that a body exactly at it is not mistaken
/// for one over.
fn read_body(request: &mut Request) -> Result<String, ApiError> {
    let mut body = String::new();
    let read = request
        .as_reader()
        .take(BODY_LIMIT as u64 + 1)
        .read_to_string(&mut body)
        .map_err(|e| ApiError::bad_request(format!("could not read request body: {e}")))?;
    if read > BODY_LIMIT {
        return Err(ApiError::new(
            413,
            format!("the request body is larger than {} MiB", BODY_LIMIT >> 20),
        ));
    }
    Ok(body)
}

/// Why this request may not write, or nothing where it may.
///
/// A write is only ever made by this server's own page, and two things tell
/// that page's requests from another site's. The first is the content type: a
/// cross-origin `fetch` carrying `application/json` is preflighted and never
/// arrives, and the shapes that are not preflighted—a form post—cannot claim
/// that type. The second is where the request says it came from; see
/// [`from_our_page`].
///
/// Neither is asked of a read. The editor serves a repository's private tables
/// over loopback, and what is being kept out is a page the reader happens to
/// have open elsewhere driving a write into those tables; it cannot read the
/// answer to one, and it does not need to.
fn refuse_write(request: &Request) -> Option<ApiError> {
    if !is_from_our_page(request) {
        return Some(ApiError::new(
            403,
            "a write has to come from a page this server served",
        ));
    }
    match header(request, "Content-Type") {
        Some(value) if is_json(value) => None,
        _ => Some(ApiError::new(
            415,
            format!("a write has to be sent as {JSON}"),
        )),
    }
}

/// Whether a request's headers say it may have come from a page this server
/// served; see [`from_our_page`].
fn is_from_our_page(request: &Request) -> bool {
    from_our_page(
        header(request, "Sec-Fetch-Site"),
        header(request, "Origin"),
        header(request, "Host"),
    )
}

/// The value of one header, or nothing where the request carried none. The
/// name is matched without regard to case, as a header field is, and is one of
/// this module's own literals.
fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|header| header.field.equiv(name))
        .map(|header| header.value.as_str())
}

/// Whether a media type is JSON. The parameters after it—a charset, say—are
/// not part of what is being asked.
fn is_json(content_type: &str) -> bool {
    content_type
        .split(';')
        .next()
        .is_some_and(|media| media.trim().eq_ignore_ascii_case(JSON))
}

/// Whether the page that made this request is one this server served.
///
/// `Sec-Fetch-Site` is the browser's own answer, and the one to prefer. The
/// browser works it out from the address the page was loaded at against the
/// address it is asking, before anything in between sees the request, so it
/// survives a proxy: Bun's dev server (`Web/scripts/dev.ts`) serves the bundle
/// at one address and forwards `/api` here, and a request the page makes to
/// itself is still `same-origin`. `same-site` is not enough—that is another
/// host under one registrable domain—and `cross-site` and `none` are not this
/// page at all.
///
/// `Origin` is the older answer, for a browser that sends no `Sec-Fetch-Site`,
/// and is compared against the host the request was addressed to. It is
/// consulted only when the newer header is absent, because a proxy rewrites
/// one of the two and the comparison then fails on a request that was fine.
/// The scheme is not part of it: a repository serving the editor behind a
/// reverse proxy is reached over https while the server itself speaks http.
/// An `Origin` of `null`—a sandboxed frame, a `data:` URL—matches no host and
/// is refused.
///
/// A request with neither header is no browser's: `curl`, the launcher's own
/// probes, a repository's scripts, the crate's tests. The content type is what
/// such a request is held to.
fn from_our_page(fetch_site: Option<&str>, origin: Option<&str>, host: Option<&str>) -> bool {
    if let Some(site) = fetch_site {
        return site.trim().eq_ignore_ascii_case("same-origin");
    }
    let Some(origin) = origin else {
        return true;
    };
    match (origin.split_once("://"), host) {
        (Some((_, claimed)), Some(host)) => claimed.eq_ignore_ascii_case(host),
        _ => false,
    }
}

/// `GET /api/<table>/version`: the version of the table's file as it is now,
/// in the form a read carries it.
#[derive(Serialize)]
struct VersionPayload {
    version: String,
}

/// `GET /api/health`: that the server is up, and which app it serves, so a
/// second app does not adopt a port another one already holds.
#[derive(Serialize)]
struct HealthPayload<'a> {
    status: &'static str,
    app: &'a str,
}

fn health_payload(app: &dyn App) -> Result<String, ApiError> {
    to_json(&HealthPayload {
        status: "ok",
        app: app.name(),
    })
}

/// `GET /api/app`: what the shell needs to draw its header, its switcher, and
/// whatever a bare address opens. An app with no views, frames or links, no order of
/// its own for the switcher, and no declared front page sends none of those
/// keys, so its payload is `name`, `subtitle` and `tables` alone.
#[derive(Serialize)]
struct AppPayload<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle: Option<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    views: Vec<ViewEntry<'a>>,
    tables: Vec<TableEntry<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    frames: Vec<FrameEntry<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    links: Vec<LinkEntry<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    switcher: Option<Vec<&'static str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    front: Option<FrontEntry<'a>>,
}

#[derive(Serialize)]
struct TableEntry<'a> {
    table: &'a str,
    title: &'a str,
    /// Written only for a table the switcher does not list, as for a view.
    #[serde(skip_serializing_if = "is_true")]
    in_switcher: bool,
}

#[derive(Serialize)]
struct ViewEntry<'a> {
    view: &'a str,
    title: &'a str,
    /// Written only for a view the switcher does not list, since listing one
    /// is what a view that says nothing gets.
    #[serde(skip_serializing_if = "is_true")]
    in_switcher: bool,
}

#[derive(Serialize)]
struct FrameEntry<'a> {
    frame: &'a str,
    title: &'a str,
}

#[derive(Serialize)]
struct LinkEntry<'a> {
    link: &'a str,
    title: &'a str,
    url: &'a str,
}

fn is_true(value: &bool) -> bool {
    *value
}

/// What a bare address opens, as one key naming one thing.
#[derive(Serialize)]
#[serde(untagged)]
enum FrontEntry<'a> {
    View { view: &'a str },
    Table { table: &'a str },
}

fn app_payload(app: &dyn App) -> Result<String, ApiError> {
    let views = app.views();
    let tables = app.tables();
    let frames = app.frames();
    let links = app.links();
    // Views, tables, frames and links, the first two as `in_switcher` lists
    // them, is an order a page works out from the four lists, so the switcher is sent
    // only where the app orders it otherwise.
    let switcher = app.switcher();
    let switcher =
        (switcher != listed_in_order(&views, &tables, &frames, &links)).then_some(switcher);
    to_json(&AppPayload {
        name: app.name(),
        subtitle: app.subtitle(),
        views: views
            .iter()
            .map(|v| ViewEntry {
                view: v.route(),
                title: v.heading(),
                in_switcher: v.listed(),
            })
            .collect(),
        tables: tables
            .iter()
            .map(|t| TableEntry {
                table: t.route(),
                title: t.heading(),
                in_switcher: t.listed(),
            })
            .collect(),
        frames: frames
            .iter()
            .map(|f| FrameEntry {
                frame: f.name(),
                title: f.title(),
            })
            .collect(),
        links: links
            .iter()
            .map(|l| LinkEntry {
                link: l.name(),
                title: l.title(),
                url: l.url(),
            })
            .collect(),
        switcher,
        front: match app.front() {
            // The first table is what an app that says nothing gets, and
            // saying so would only repeat what the list already shows.
            Front::FirstTable => None,
            Front::Table(table) => Some(FrontEntry::Table { table }),
            Front::View(view) => Some(FrontEntry::View { view }),
        },
    })
}

fn to_json<T: Serialize>(value: &T) -> Result<String, ApiError> {
    serde_json::to_string(value).map_err(|e| ApiError::server(e.to_string()))
}

fn error_json(message: &str) -> String {
    serde_json::json!({ "error": message }).to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::error::ValidationError;
    use crate::fixture::{Books, GENRES_FILE, Genre, Library, Plain};
    use crate::schema::{Column, Schema};
    use crate::table::{Front, Link, TableLogic};
    use crate::view::{Param, View, ViewArgs, ViewData, ViewLogic};

    #[test]
    fn route_maps_every_table() {
        let app = Library::new();
        for name in ["books", "genres"] {
            let route = parse_api_route(&app, &format!("/api/{name}")).expect("known table route");
            assert_eq!(route.table.route(), name);
            assert_eq!(route.endpoint, Endpoint::Rows);
        }
    }

    #[test]
    fn route_recognizes_derive_suffix() {
        let app = Library::new();
        let route = parse_api_route(&app, "/api/books/derive").expect("derive route");
        assert_eq!(route.table.route(), "books");
        assert_eq!(route.endpoint, Endpoint::Derive);
    }

    #[test]
    fn route_recognizes_version_suffix() {
        let app = Library::new();
        let route = parse_api_route(&app, "/api/books/version").expect("version route");
        assert_eq!(route.table.route(), "books");
        assert_eq!(route.endpoint, Endpoint::Version);
    }

    #[test]
    fn route_rejects_unknown_paths() {
        let app = Library::new();
        assert!(parse_api_route(&app, "/api/unknown").is_none());
        assert!(parse_api_route(&app, "/index.html").is_none());
        assert!(parse_api_route(&app, "/api/books/extra").is_none());
    }

    #[test]
    fn methods_map_to_the_endpoint_they_reach() {
        assert_eq!(action(&Method::Get, Endpoint::Rows), Some(Action::Get));
        assert_eq!(action(&Method::Put, Endpoint::Rows), Some(Action::Put));
        assert_eq!(
            action(&Method::Post, Endpoint::Derive),
            Some(Action::Derive)
        );
        assert_eq!(
            action(&Method::Get, Endpoint::Version),
            Some(Action::Version)
        );
    }

    #[test]
    fn a_method_the_endpoint_does_not_take_has_no_action() {
        // The 405 these produce is settled without resolving `Data/`.
        assert_eq!(action(&Method::Post, Endpoint::Rows), None);
        assert_eq!(action(&Method::Get, Endpoint::Derive), None);
        assert_eq!(action(&Method::Put, Endpoint::Derive), None);
        assert_eq!(action(&Method::Delete, Endpoint::Rows), None);
        assert_eq!(action(&Method::Put, Endpoint::Version), None);
        assert_eq!(action(&Method::Post, Endpoint::Version), None);
    }

    #[test]
    fn a_view_route_names_the_view_it_reaches() {
        let app = Library::new();
        assert_eq!(
            parse_view_route(&app, "/api/views/on-loan").map(|v| v.route()),
            Some("on-loan")
        );
        assert!(parse_view_route(&app, "/api/views/nothing").is_none());
        assert!(parse_view_route(&app, "/api/views/").is_none());
        // A view is reached under /api/views/, so a table of the same path
        // shape is not mistaken for one.
        assert!(parse_view_route(&app, "/api/books").is_none());
    }

    #[test]
    fn an_action_route_names_the_view_and_the_action_it_reaches() {
        let app = Library::new();
        let route = |path| parse_action_route(&app, path).map(|(v, a)| (v.route(), a));

        assert_eq!(
            route("/api/views/shelf/actions/lend"),
            Some(("shelf", "lend".to_string()))
        );
        // An escaped name reaches the button that named it.
        assert_eq!(
            route("/api/views/shelf/actions/lend%20it%20out"),
            Some(("shelf", "lend it out".to_string()))
        );
        assert_eq!(route("/api/views/nothing/actions/lend"), None);
        assert_eq!(route("/api/views/shelf/actions/"), None);
        assert_eq!(route("/api/views/shelf/actions/lend/again"), None);
        // A view is reached by the path without the suffix, so neither path is
        // mistaken for the other.
        assert_eq!(route("/api/views/shelf"), None);
        assert!(parse_view_route(&app, "/api/views/shelf/actions/lend").is_none());
    }

    #[test]
    fn a_write_has_to_be_sent_as_json() {
        assert!(is_json("application/json"));
        assert!(is_json("application/json; charset=utf-8"));
        assert!(is_json("Application/JSON"));
        // The shapes a cross-origin form post can take, none of which a
        // browser lets a page claim to be JSON.
        assert!(!is_json("text/plain"));
        assert!(!is_json("text/plain;charset=UTF-8"));
        assert!(!is_json("multipart/form-data; boundary=x"));
        assert!(!is_json("application/x-www-form-urlencoded"));
        assert!(!is_json(""));
    }

    #[test]
    fn a_write_has_to_come_from_a_page_this_server_served() {
        let host = Some("127.0.0.1:8788");

        // What a browser says of the editor's own page asking its own server.
        assert!(from_our_page(Some("same-origin"), None, host));
        // And of the bundle asking through Bun's dev server, where the address
        // the browser was given and the address this server answers at are not
        // the same: the browser settles it before the proxy rewrites anything.
        assert!(from_our_page(
            Some("same-origin"),
            Some("http://localhost:5173"),
            host
        ));

        assert!(!from_our_page(Some("cross-site"), None, host));
        assert!(!from_our_page(Some("same-site"), None, host));
        // A navigation the reader typed is not a page asking for a write.
        assert!(!from_our_page(Some("none"), None, host));

        // A browser that sends no Sec-Fetch-Site falls back to the origin,
        // which is compared with the address the request was addressed to.
        assert!(from_our_page(None, Some("http://127.0.0.1:8788"), host));
        assert!(!from_our_page(None, Some("https://evil.invalid"), host));
        // The port is part of it, so another server on this machine is not
        // this one.
        assert!(!from_our_page(None, Some("http://127.0.0.1:9999"), host));
        // A sandboxed frame or a data: URL claims no host at all.
        assert!(!from_our_page(None, Some("null"), host));
        assert!(!from_our_page(None, Some("http://127.0.0.1:8788"), None));

        // A request that claims neither is not a browser write: the launcher's
        // own probes, curl, the crate's own tests.
        assert!(from_our_page(None, None, host));
    }

    #[test]
    fn a_query_string_reads_as_the_parameters_it_carries() {
        assert_eq!(parse_query("/api/views/on-loan"), BTreeMap::new());
        assert_eq!(parse_query("/api/views/on-loan?"), BTreeMap::new());
        assert_eq!(
            parse_query("/api/views/on-loan?genre=Travel"),
            BTreeMap::from([("genre".to_string(), "Travel".to_string())])
        );
        assert_eq!(
            parse_query("/?a=1&b=2"),
            BTreeMap::from([
                ("a".to_string(), "1".to_string()),
                ("b".to_string(), "2".to_string())
            ])
        );
    }

    #[test]
    fn a_parameter_value_arrives_as_it_was_typed() {
        // Form encoding: a plus is a space, a percent introduces a byte, and
        // several bytes make one character.
        let args = parse_query("/v?who=Ada+Ferreira&title=A%20Field%20Guide&sign=%E2%9D%A7");
        assert_eq!(args.get("who").unwrap(), "Ada Ferreira");
        assert_eq!(args.get("title").unwrap(), "A Field Guide");
        assert_eq!(args.get("sign").unwrap(), "❧");
    }

    #[test]
    fn an_odd_query_string_is_read_rather_than_refused() {
        let args = parse_query("/v?flag&empty=&half=%zz&signed=100%+1&trailing=%2");
        assert_eq!(args.get("flag").unwrap(), "");
        assert_eq!(args.get("empty").unwrap(), "");
        // A percent that is not two hex digits is the character it is.
        assert_eq!(args.get("half").unwrap(), "%zz");
        assert_eq!(args.get("signed").unwrap(), "100% 1");
        assert_eq!(args.get("trailing").unwrap(), "%2");
    }

    #[test]
    fn health_names_the_app_it_serves() {
        let v: Value = serde_json::from_str(&health_payload(&Library::new()).unwrap()).unwrap();
        assert_eq!(v, json!({ "status": "ok", "app": "Library" }));
    }

    #[test]
    fn app_payload_names_the_views_before_the_tables_and_the_front_page() {
        let v: Value = serde_json::from_str(&app_payload(&Library::new()).unwrap()).unwrap();
        assert_eq!(
            v,
            json!({
                "name": "Library",
                "subtitle": "Fixture",
                "views": [
                    { "view": "on-loan", "title": "On loan" },
                    { "view": "shelf", "title": "Shelf" }
                ],
                "tables": [
                    { "table": "books", "title": "Books" },
                    { "table": "genres", "title": "Genres" }
                ],
                "front": { "view": "on-loan" }
            })
        );
    }

    #[test]
    fn a_view_the_switcher_does_not_list_says_so() {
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

        struct Shelved(Story, Books);
        impl App for Shelved {
            fn name(&self) -> &str {
                "Shelved"
            }
            fn tables(&self) -> Vec<&dyn Table> {
                vec![&self.1]
            }
            fn views(&self) -> Vec<&dyn View> {
                vec![&self.0]
            }
        }

        let v: Value = serde_json::from_str(&app_payload(&Shelved(Story, Books)).unwrap()).unwrap();
        assert_eq!(
            v["views"],
            json!([{ "view": "story", "title": "Story", "in_switcher": false }])
        );
        // A view that says nothing is listed, and says nothing about it.
        let library: Value = serde_json::from_str(&app_payload(&Library::new()).unwrap()).unwrap();
        assert_eq!(
            library["views"][0],
            json!({ "view": "on-loan", "title": "On loan" })
        );
    }

    #[test]
    fn a_table_the_switcher_does_not_list_says_so() {
        struct Lookup;
        impl TableLogic for Lookup {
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

        struct Looked(Books, Lookup);
        impl App for Looked {
            fn name(&self) -> &str {
                "Looked"
            }
            fn tables(&self) -> Vec<&dyn Table> {
                vec![&self.0, &self.1]
            }
        }

        // A table that says nothing is listed, and says nothing about it.
        let v: Value = serde_json::from_str(&app_payload(&Looked(Books, Lookup)).unwrap()).unwrap();
        assert_eq!(
            v["tables"],
            json!([
                { "table": "books", "title": "Books" },
                { "table": "genres", "title": "Genres", "in_switcher": false }
            ])
        );
    }

    #[test]
    fn an_app_of_tables_alone_sends_neither_views_nor_a_front_page() {
        // Asserted as text rather than as a value, because the order of the
        // keys is part of what a consumer reads and a value comparison would
        // not notice it changing.
        assert_eq!(
            app_payload(&Plain::new()).unwrap(),
            r#"{"name":"Plain","tables":[{"table":"books","title":"Books"}]}"#
        );
    }

    #[test]
    fn a_front_page_that_names_a_table_says_so() {
        struct Fronted(Books);
        impl App for Fronted {
            fn name(&self) -> &str {
                "Fronted"
            }
            fn tables(&self) -> Vec<&dyn Table> {
                vec![&self.0]
            }
            fn front(&self) -> Front {
                Front::Table("books")
            }
        }

        let v: Value = serde_json::from_str(&app_payload(&Fronted(Books)).unwrap()).unwrap();
        assert_eq!(v["front"], json!({ "table": "books" }));
    }

    /// The fixture's two views and two tables, offered in whatever order a
    /// test names.
    struct Reordered(Vec<&'static str>);

    impl App for Reordered {
        fn name(&self) -> &str {
            "Reordered"
        }
        fn tables(&self) -> Vec<&dyn Table> {
            vec![&Books, &crate::fixture::Genres]
        }
        fn views(&self) -> Vec<&dyn View> {
            vec![&crate::fixture::OnLoan, &crate::fixture::Shelf]
        }
        fn switcher(&self) -> Vec<&'static str> {
            self.0.clone()
        }
    }

    #[test]
    fn an_app_that_orders_its_switcher_sends_the_order() {
        // Asserted as text, since the order of the keys is part of what a
        // consumer reads.
        assert_eq!(
            app_payload(&Reordered(vec!["books", "on-loan", "genres", "shelf"])).unwrap(),
            concat!(
                r#"{"name":"Reordered","#,
                r#""views":[{"view":"on-loan","title":"On loan"},{"view":"shelf","title":"Shelf"}],"#,
                r#""tables":[{"table":"books","title":"Books"},{"table":"genres","title":"Genres"}],"#,
                r#""switcher":["books","on-loan","genres","shelf"]}"#
            )
        );
    }

    #[test]
    fn an_app_whose_switcher_is_in_the_default_order_sends_none() {
        let v: Value = serde_json::from_str(
            &app_payload(&Reordered(vec!["on-loan", "shelf", "books", "genres"])).unwrap(),
        )
        .unwrap();
        assert!(v.get("switcher").is_none(), "{v}");

        // Nor does one that says nothing, asserted as text so that no key is
        // added to its payload unnoticed.
        assert_eq!(
            app_payload(&Library::new()).unwrap(),
            concat!(
                r#"{"name":"Library","subtitle":"Fixture","#,
                r#""views":[{"view":"on-loan","title":"On loan"},{"view":"shelf","title":"Shelf"}],"#,
                r#""tables":[{"table":"books","title":"Books"},{"table":"genres","title":"Genres"}],"#,
                r#""front":{"view":"on-loan"}}"#
            )
        );
    }

    /// The fixture's two views and two tables with two links, offered in
    /// whatever order a test names.
    struct Linked(Vec<&'static str>);

    impl App for Linked {
        fn name(&self) -> &str {
            "Linked"
        }
        fn tables(&self) -> Vec<&dyn Table> {
            vec![&Books, &crate::fixture::Genres]
        }
        fn views(&self) -> Vec<&dyn View> {
            vec![&crate::fixture::OnLoan, &crate::fixture::Shelf]
        }
        fn links(&self) -> Vec<Link> {
            vec![
                Link::new(
                    "ledger",
                    "Ledger",
                    "ms-excel:ofe|u|https://example.com/Ledger.xlsx",
                ),
                Link::new("catalogue", "Catalogue", "https://example.com/"),
            ]
        }
        fn switcher(&self) -> Vec<&'static str> {
            self.0.clone()
        }
    }

    #[test]
    fn an_app_with_links_sends_them_after_the_tables() {
        // Asserted as text, since the order of the keys is part of what a
        // consumer reads.
        assert_eq!(
            app_payload(&Linked(vec![
                "on-loan",
                "shelf",
                "books",
                "genres",
                "ledger",
                "catalogue"
            ]))
            .unwrap(),
            concat!(
                r#"{"name":"Linked","#,
                r#""views":[{"view":"on-loan","title":"On loan"},{"view":"shelf","title":"Shelf"}],"#,
                r#""tables":[{"table":"books","title":"Books"},{"table":"genres","title":"Genres"}],"#,
                r#""links":[{"link":"ledger","title":"Ledger","url":"ms-excel:ofe|u|https://example.com/Ledger.xlsx"},"#,
                r#"{"link":"catalogue","title":"Catalogue","url":"https://example.com/"}]}"#
            )
        );
    }

    /// The fixture's books with a frame and a link.
    struct Framed;

    impl App for Framed {
        fn name(&self) -> &str {
            "Framed"
        }
        fn tables(&self) -> Vec<&dyn Table> {
            vec![&Books]
        }
        fn frames(&self) -> Vec<Frame> {
            vec![Frame::new("map", "Map", "<!DOCTYPE html><p>Here</p>")]
        }
        fn links(&self) -> Vec<Link> {
            vec![Link::new("catalogue", "Catalogue", "https://example.com/")]
        }
    }

    #[test]
    fn an_app_with_frames_sends_them_between_the_tables_and_the_links() {
        assert_eq!(
            app_payload(&Framed).unwrap(),
            concat!(
                r#"{"name":"Framed","tables":[{"table":"books","title":"Books"}],"#,
                r#""frames":[{"frame":"map","title":"Map"}],"#,
                r#""links":[{"link":"catalogue","title":"Catalogue","url":"https://example.com/"}]}"#
            )
        );
    }

    #[test]
    fn a_frame_is_reached_by_its_name() {
        let html = |path| parse_frame_route(&Framed, path).map(|frame| frame.html());
        assert_eq!(html("/api/frames/map"), Some("<!DOCTYPE html><p>Here</p>"));
        assert_eq!(html("/api/frames/books"), None);
        assert_eq!(html("/api/frames/map/more"), None);
        assert_eq!(html("/api/frames"), None);
    }

    #[test]
    fn an_app_that_puts_a_link_among_its_pages_sends_the_order() {
        let order = vec!["on-loan", "ledger", "books", "catalogue", "shelf", "genres"];
        let v: Value = serde_json::from_str(&app_payload(&Linked(order.clone())).unwrap()).unwrap();
        assert_eq!(v["switcher"], json!(order));
    }

    #[test]
    fn app_payload_omits_an_absent_subtitle() {
        struct Bare;
        impl App for Bare {
            fn name(&self) -> &str {
                "Bare"
            }
            fn tables(&self) -> Vec<&dyn Table> {
                Vec::new()
            }
        }

        let v: Value = serde_json::from_str(&app_payload(&Bare).unwrap()).unwrap();
        assert_eq!(v, json!({ "name": "Bare", "tables": [] }));
    }

    #[test]
    fn a_named_directory_is_what_a_request_reads_and_writes_through() {
        let named = Path::new("/nowhere/Tables");
        assert_eq!(context(Some(named)).unwrap().data_dir(), named);
    }

    #[test]
    fn error_json_carries_the_message() {
        assert_eq!(error_json("no Data/"), r#"{"error":"no Data/"}"#);
    }

    // ── A page of several tables ────────────────────────────────────────────
    // A plan of lines by year, with extra payments below it, titled, and caps
    // below that, untitled. The plan's footer counts what the extras on its
    // page add up to, read through the context, so it follows what is typed
    // into the extras as an overlay would make it.

    const LINES: &str = "Lines.jsonl";
    const EXTRAS: &str = "Extras.jsonl";
    const CAPS: &str = "Caps.jsonl";

    fn year_of(row: &Value) -> String {
        row["year"].to_string()
    }

    struct Lines;
    impl TableLogic for Lines {
        type Row = Value;
        fn name(&self) -> &'static str {
            "lines"
        }
        fn file(&self) -> &'static str {
            LINES
        }
        fn title(&self) -> &'static str {
            "Lines"
        }
        fn params(&self, _ctx: &Context) -> Result<Vec<Param>, ApiError> {
            Ok(vec![
                Param::select("year", "Year", ["2026", "2025"]).default("2026"),
            ])
        }
        fn shows(&self, row: &Value, ctx: &Context) -> bool {
            Some(year_of(row).as_str()) == ctx.args().get("year")
        }
        fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
            Ok(Schema::new([Column::string("name", "Name")]))
        }
        fn validate(
            &self,
            _rows: &[Value],
            _ctx: &Context,
        ) -> Result<Vec<ValidationError>, ApiError> {
            Ok(Vec::new())
        }
        fn overview(&self, _rows: &[Value], ctx: &Context) -> Result<crate::Overview, ApiError> {
            let year = ctx.args().get("year").unwrap_or("").to_string();
            let extras: Vec<Value> = ctx.optional_rows(EXTRAS)?;
            let total: f64 = extras
                .iter()
                .filter(|row| year_of(row) == year)
                .filter_map(|row| row["amount"].as_f64())
                .sum();
            Ok(crate::Overview::new().footer(crate::Footer::new(format!("extras {total}"))))
        }
        fn below(&self) -> Vec<crate::Below> {
            vec![
                crate::Below::table("extras").titled(),
                crate::Below::table("caps"),
            ]
        }
    }

    /// Shows the year its page is asked about, with no parameters of its own.
    struct Extras;
    impl TableLogic for Extras {
        type Row = Value;
        fn name(&self) -> &'static str {
            "extras"
        }
        fn file(&self) -> &'static str {
            EXTRAS
        }
        fn title(&self) -> &'static str {
            "Extra payments"
        }
        fn shows(&self, row: &Value, ctx: &Context) -> bool {
            Some(year_of(row).as_str()) == ctx.args().get("year")
        }
        fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
            Ok(Schema::new([Column::number("amount", "Amount")]))
        }
        fn validate(
            &self,
            _rows: &[Value],
            _ctx: &Context,
        ) -> Result<Vec<ValidationError>, ApiError> {
            Ok(Vec::new())
        }
        fn overview(&self, _rows: &[Value], ctx: &Context) -> Result<crate::Overview, ApiError> {
            let lines: Vec<Value> = ctx.optional_rows(LINES)?;
            Ok(crate::Overview::new().footer(crate::Footer::new(format!("{} lines", lines.len()))))
        }
    }

    struct Caps;
    impl TableLogic for Caps {
        type Row = Value;
        fn name(&self) -> &'static str {
            "caps"
        }
        fn file(&self) -> &'static str {
            CAPS
        }
        fn title(&self) -> &'static str {
            "Caps"
        }
        fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
            Ok(Schema::new([Column::number("cap", "Cap")]))
        }
        fn validate(
            &self,
            _rows: &[Value],
            _ctx: &Context,
        ) -> Result<Vec<ValidationError>, ApiError> {
            Ok(Vec::new())
        }
    }

    struct Plan;
    impl App for Plan {
        fn name(&self) -> &str {
            "Plan"
        }
        fn tables(&self) -> Vec<&dyn Table> {
            vec![&Lines, &Extras, &Caps, &Books]
        }
    }

    const LINES_TEXT: &str = concat!(
        r#"{"year":2025,"name":"Rent"}"#,
        "\n",
        r#"{"year":2026,"name":"Rent"}"#,
        "\n",
    );
    const EXTRAS_TEXT: &str = concat!(
        r#"{"year":2025,"amount":10.0}"#,
        "\n",
        r#"{"year":2026,"amount":20.0}"#,
        "\n",
        r#"{"year":2025,"amount":30.0}"#,
        "\n",
    );

    fn plan_dir() -> crate::fixture::TempDir {
        let dir = crate::fixture::temp_dir();
        dir.write(LINES, LINES_TEXT);
        dir.write(EXTRAS, EXTRAS_TEXT);
        dir.write(CAPS, "{\"cap\":100}\n");
        dir.write("Books.jsonl", crate::fixture::MOSS);
        dir
    }

    fn plan() -> Arc<dyn App> {
        Arc::new(Plan)
    }

    /// Ask `table` of the Plan what `action` asks, with `query` as its address
    /// would carry it.
    fn ask(
        dir: &crate::fixture::TempDir,
        action: Action,
        table: &str,
        query: &[(&str, &str)],
        body: &str,
    ) -> Result<Value, ApiError> {
        let app = plan();
        let args = query.iter().fold(ViewArgs::new(), |args, (key, value)| {
            args.with(*key, *value)
        });
        let table = app.table(table).unwrap();
        let answer = serve_table(action, table, &app, dir.context().with_args(args), body)?;
        Ok(serde_json::from_str(&answer).unwrap())
    }

    #[test]
    fn the_first_table_names_the_tables_below_it() {
        let dir = plan_dir();
        let v = ask(&dir, Action::Get, "lines", &[], "").unwrap();
        assert_eq!(
            v["below"],
            json!([{ "table": "extras", "title": "Extra payments" }, { "table": "caps" }])
        );
        let extras = ask(&dir, Action::Get, "extras", &[], "").unwrap();
        assert!(extras.get("below").is_none());
        let books = ask(&dir, Action::Get, "books", &[], "").unwrap();
        assert!(books.get("below").is_none());
    }

    #[test]
    fn a_table_below_another_is_asked_what_its_page_is_asked() {
        let dir = plan_dir();
        // Opened on its own, with nothing in the address, it takes the page's
        // default, and offers the page's control.
        let alone = ask(&dir, Action::Get, "extras", &[], "").unwrap();
        assert_eq!(alone["args"], json!({ "year": "2026" }));
        assert_eq!(alone["params"][0]["key"], "year");
        assert_eq!(alone["rows"], json!([{ "year": 2026, "amount": 20.0 }]));

        let earlier = ask(&dir, Action::Get, "extras", &[("year", "2025")], "").unwrap();
        assert_eq!(earlier["rows"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_derive_sees_the_rows_alongside_it() {
        let dir = plan_dir();
        let body = r#"{"rows":[{"year":2025,"name":"Rent"}],
                       "alongside":{"extras":[{"year":2025,"amount":5.5}]}}"#;
        let v = ask(&dir, Action::Derive, "lines", &[("year", "2025")], body).unwrap();
        // The 2025 extras are what was typed; 2026's are as the file has them.
        assert_eq!(v["overview"]["footer"]["title"], "extras 5.5");
        assert_eq!(dir.read(EXTRAS), EXTRAS_TEXT);
    }

    #[test]
    fn a_lower_table_sees_the_first_tables_rows_merged_into_its_file() {
        let dir = plan_dir();
        let body = r#"{"rows":[],
                       "alongside":{"lines":[{"year":2025,"name":"Rent"},{"year":2025,"name":"Food"}]}}"#;
        let v = ask(&dir, Action::Derive, "extras", &[("year", "2025")], body).unwrap();
        // Two 2025 lines typed, and the one 2026 line the file has.
        assert_eq!(v["overview"]["footer"]["title"], "3 lines");
    }

    #[test]
    fn a_write_sees_the_rows_alongside_it_and_writes_only_its_own() {
        let dir = plan_dir();
        let body = r#"{"rows":[{"year":2026,"name":"Rent"}],
                       "alongside":{"extras":[{"year":2026,"amount":7.0}]}}"#;
        let v = ask(&dir, Action::Put, "lines", &[("year", "2026")], body).unwrap();
        assert_eq!(v["overview"]["footer"]["title"], "extras 7");
        assert_eq!(dir.read(EXTRAS), EXTRAS_TEXT);
    }

    #[test]
    fn rows_alongside_for_a_table_not_on_the_page_are_refused() {
        let dir = plan_dir();
        for (table, name) in [("lines", "books"), ("lines", "lines"), ("extras", "nobody")] {
            let body = format!(r#"{{"rows":[],"alongside":{{"{name}":[]}}}}"#);
            let refused = ask(&dir, Action::Derive, table, &[], &body).unwrap_err();
            assert_eq!(refused.status, 400, "{table} with {name}");
        }
        let body = r#"{"rows":[],"alongside":[]}"#;
        assert_eq!(
            ask(&dir, Action::Derive, "lines", &[], body)
                .unwrap_err()
                .status,
            400
        );
    }

    #[test]
    fn rows_alongside_that_are_not_the_tables_rows_are_refused() {
        let dir = plan_dir();
        let body = r#"{"rows":[],"alongside":{"extras":"not rows"}}"#;
        assert_eq!(
            ask(&dir, Action::Derive, "lines", &[], body)
                .unwrap_err()
                .status,
            400
        );
    }

    #[test]
    fn a_write_from_a_lower_table_keeps_the_other_years() {
        let dir = plan_dir();
        let body = r#"{"rows":[{"year":2025,"amount":99.0}]}"#;
        ask(&dir, Action::Put, "extras", &[("year", "2025")], body).unwrap();
        assert_eq!(
            dir.read(EXTRAS),
            concat!(
                r#"{"amount":99.0,"year":2025}"#,
                "\n",
                r#"{"amount":20.0,"year":2026}"#,
                "\n",
            )
        );
    }

    #[test]
    fn a_write_from_an_unscoped_table_on_a_page_is_whole() {
        let dir = plan_dir();
        // Caps is below Lines, so it merges; with no `shows` it keeps nothing
        // of what the file held, which is the whole file replaced.
        ask(&dir, Action::Put, "caps", &[], r#"{"rows":[{"cap":5}]}"#).unwrap();
        assert_eq!(dir.read(CAPS), "{\"cap\":5}\n");
    }
}
