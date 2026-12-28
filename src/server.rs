//! The server a repository's binary builds and runs.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use clap::{Args, Subcommand};
use tiny_http::Server as HttpServer;

use crate::context::Context;
use crate::head;
use crate::launch::{self, Occupant};
use crate::routes;
use crate::table::{self, App, Front};
use crate::view::Param;

/// The bundle served when the repository does not supply its own.
///
/// The build script puts it here, from `assets/index.html` where that has been
/// built and from `assets/placeholder.html` where it has not, so that the crate
/// compiles in a checkout that has never run bun.
const DEFAULT_INDEX_HTML: &str = include_str!(concat!(env!("OUT_DIR"), "/index.html"));

/// Which of the two the build script found: `built` or `placeholder`. Only the
/// crate's own test reads it; what a consumer is served is the page itself, and
/// the placeholder says what it is.
#[cfg(test)]
const BUNDLE_KIND: &str = env!("TABLE_EDITOR_BUNDLE");

/// The marker set on the detached worker process so it serves rather than
/// re-spawning itself.
const DEFAULT_CHILD_ENV: &str = "TABLE_EDITOR_CHILD";

/// The subcommand that reaches [`Server::run`], used to re-invoke the binary as
/// a detached worker.
const DEFAULT_COMMAND: &str = "web";

/// The port bound when neither the repository nor the command line names one.
const DEFAULT_PORT: u16 = 8787;

/// The arguments the editor's subcommand takes. A repository whose subcommand
/// takes arguments of its own flattens this into its own `Args` struct.
#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct ServerArgs {
    /// Subcommand. Omit to launch (or reuse) the server, the default.
    #[command(subcommand)]
    pub command: Option<ServerCommand>,

    /// Table, view or frame to open by name. Defaults to the app's front page.
    pub table: Option<String>,

    /// Port to bind on 127.0.0.1. Defaults to the app's own port, so two
    /// editors on one machine do not collide.
    #[arg(long, global = true)]
    pub port: Option<u16>,

    /// Do not open a browser; just run the server.
    #[arg(long)]
    pub no_open: bool,

    /// Shut down this app's server on the port, or a table editor there that
    /// does not name its app, and start a fresh one
    /// (e.g. to pick up a newly built binary). Without this, an existing server
    /// for this app is reused.
    #[arg(long)]
    pub restart: bool,

    /// Serve only `/api` in the foreground, for development.
    #[arg(long)]
    pub api_only: bool,
}

impl ServerArgs {
    /// Put the consuming app's own defaults into the help for `table` and
    /// `--port`.
    ///
    /// The two arguments default to something only the [`Server`] knows: the
    /// app's front page and the port it was built with. Help, though, is
    /// rendered by clap before `run` is ever reached, so the text has to be
    /// rewritten on the way in. Build the command, hand it here, and parse
    /// from what comes back:
    ///
    /// ```no_run
    /// # use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
    /// # use table_editor::ServerArgs;
    /// # #[derive(Parser)]
    /// # struct Cli {
    /// #     #[command(subcommand)]
    /// #     command: Command,
    /// # }
    /// # #[derive(Subcommand)]
    /// # enum Command {
    /// #     Web(ServerArgs),
    /// # }
    /// let command = ServerArgs::augment_help(Cli::command(), "books", 8788);
    /// let cli = Cli::from_arg_matches(&command.get_matches())?;
    /// # Ok::<(), clap::Error>(())
    /// ```
    ///
    /// Where the arguments sit does not matter: the whole command tree is
    /// walked. A command is rewritten only where it holds both `table` and
    /// `port` and both still carry this crate's own help, which is what
    /// flattening [`ServerArgs`] leaves behind. A repository's own `--port`
    /// on some other subcommand keeps its own wording, and so does one whose
    /// help the repository has already rewritten. Nothing but the help
    /// changes.
    pub fn augment_help(
        command: clap::Command,
        default_page: &str,
        default_port: u16,
    ) -> clap::Command {
        let table = format!("Table, view or frame to open by name. Defaults to {default_page}.");
        let port = format!("Port to bind on 127.0.0.1. Defaults to {default_port}.");
        rewrite_help(command, &table, &port)
    }
}

/// The help clap derives for this crate's own `table` and `port`, which is how
/// an argument flattened from [`ServerArgs`] is told from a repository's own.
fn crate_help() -> (String, String) {
    let reference = ServerArgs::augment_args(clap::Command::new("table-editor"));
    let of = |id: &str| {
        reference
            .get_arguments()
            .find(|arg| arg.get_id() == id)
            .and_then(|arg| arg.get_help())
            .map(ToString::to_string)
            .unwrap_or_default()
    };
    (of("table"), of("port"))
}

/// Rewrite the help of `table` and `--port` on every command in the tree that
/// holds both of them with this crate's own wording.
fn rewrite_help(command: clap::Command, table: &str, port: &str) -> clap::Command {
    let (crate_table, crate_port) = crate_help();

    let subcommands: Vec<String> = command
        .get_subcommands()
        .map(|sub| sub.get_name().to_string())
        .collect();

    let help_of = |command: &clap::Command, id: &str| -> Option<String> {
        command
            .get_arguments()
            .find(|arg| arg.get_id() == id)
            .and_then(|arg| arg.get_help())
            .map(ToString::to_string)
    };

    let mut command = command;
    let ours = help_of(&command, "table").as_deref() == Some(crate_table.as_str())
        && help_of(&command, "port").as_deref() == Some(crate_port.as_str());
    if ours {
        let (table, port) = (table.to_string(), port.to_string());
        command = command
            .mut_arg("table", |arg| arg.help(table))
            .mut_arg("port", |arg| arg.help(port));
    }

    for name in subcommands {
        command = command.mut_subcommand(name, |sub| rewrite_help(sub, table, port));
    }
    command
}

/// The first character of `name` that may not appear in a path segment, or
/// nothing where every character may.
///
/// A name is compared against a segment of the address, so it has to survive
/// the journey there and back unchanged. The unreserved set from RFC 3986 is
/// what does: anything else either means something to a URL or arrives
/// escaped and no longer matches what the app called it.
fn reserved_url_character(name: &str) -> Option<char> {
    name.chars()
        .find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~')))
}

/// The parameter keys a view or a table may not use, because the address
/// already means something by them.
const RESERVED_PARAM_KEYS: [&str; 2] = ["view", "table"];

/// The schemes a link may not take, since following one runs something in the
/// page rather than leading away from it.
const REFUSED_SCHEMES: [&str; 3] = ["javascript", "data", "vbscript"];

/// The refused scheme an address has, read as a browser reads it: leading
/// spaces and control characters dropped, tabs and line breaks dropped
/// wherever they are, and case ignored.
fn refused_scheme(url: &str) -> Option<&'static str> {
    let read: String = url
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let (scheme, _) = read.split_once(':')?;
    REFUSED_SCHEMES
        .into_iter()
        .find(|refused| scheme.eq_ignore_ascii_case(refused))
}

/// Panic where a table, a view, a frame or a link, which is what `kind` says, takes a name
/// the editor reserves or one an address would escape.
fn check_name(kind: &str, name: &str) {
    assert!(
        !routes::RESERVED_NAMES.contains(&name),
        "{kind} \"{name}\" uses a reserved name; the editor reserves {}",
        routes::RESERVED_NAMES.join(", ")
    );
    if let Some(bad) = reserved_url_character(name) {
        panic!(
            "{kind} \"{name}\" has {bad:?} in its name; a name is part of an address, so it \
             takes letters, digits, and - _ . ~ only"
        );
    }
}

/// Panic where a table or a view has a parameter keyed with a word the address
/// uses itself.
fn check_param_keys<'a>(kind: &str, name: &str, keys: impl IntoIterator<Item = &'a str>) {
    for key in keys {
        assert!(
            !RESERVED_PARAM_KEYS.contains(&key),
            "{kind} \"{name}\" has a parameter keyed \"{key}\"; the address uses that word to \
             say which page it is on"
        );
    }
}

/// Panic where the tables an app puts below others do not make pages: each
/// is a table the app serves, other than the one it is below, named once,
/// below one table only, and with no tables below it.
fn check_pages(app: &dyn App) {
    let mut placed: Vec<(String, &'static str)> = Vec::new();
    for table in app.tables() {
        let mut named: Vec<String> = Vec::new();
        for below in table.tables_below() {
            let name = below.name();
            let Some(lower) = app.table(name) else {
                panic!(
                    "table \"{}\" puts \"{name}\" below it, which is not a table this app serves",
                    table.route()
                );
            };
            assert!(
                name != table.route(),
                "table \"{name}\" puts itself below itself; a page draws each table once"
            );
            assert!(
                !named.iter().any(|n| n == name),
                "table \"{}\" puts \"{name}\" below it twice; a page draws each table once",
                table.route()
            );
            if let Some((_, upper)) = placed.iter().find(|(n, _)| n == name) {
                panic!(
                    "\"{name}\" is below both \"{upper}\" and \"{}\"; a table is below one table only",
                    table.route()
                );
            }
            assert!(
                lower.tables_below().is_empty(),
                "table \"{}\" puts \"{name}\" below it, and \"{name}\" has tables below it \
                 itself; a page is one table with the tables below it",
                table.route()
            );
            named.push(name.to_string());
            placed.push((name.to_string(), table.route()));
        }
    }
}

/// Whether a name is one file inside `Data/` rather than a path out of it.
fn is_bare_file_name(file: &str) -> bool {
    !file.is_empty()
        && file != "."
        && file != ".."
        && !file.contains(['/', '\\'])
        && !std::path::Path::new(file).is_absolute()
}

#[derive(Debug, Subcommand)]
pub enum ServerCommand {
    /// Stop a server left running on the port (e.g. a stale detached one).
    /// Idempotent: a no-op when nothing is listening.
    Stop,
}

/// The editor's HTTP server, configured for one repository.
pub struct Server {
    /// Shared, because a request that writes carries a hook into the app on
    /// its context.
    app: Arc<dyn App>,
    index_html: &'static str,
    child_env: &'static str,
    command: &'static str,
    default_port: u16,
    worker_args: Vec<String>,
    before_launch: Option<Box<dyn Fn() + Send>>,
    data_dir: Option<PathBuf>,
}

impl Server {
    /// Build a server for an app.
    ///
    /// Panics when a table takes one of the reserved names, because such a
    /// table is unreachable: the control endpoints and the `stop` subcommand
    /// are matched first. Panics, too, when a table's file is not a bare name,
    /// since every file is resolved against the one `Data/` directory. Panics
    /// when a table's rows link to a view the app does not serve, or with a
    /// parameter that view does not declare. Panics when [`App::switcher`]
    /// names a page the app does not serve, names one twice, names one its
    /// `in_switcher` keeps out, or leaves out one its `in_switcher` keeps in
    /// or one of [`App::frames`] or [`App::links`]. Panics when a frame or a
    /// link takes a reserved name, a name with a character an address would
    /// escape, or the name of a table, a view, or another frame or link, and
    /// when a link's address has the scheme `javascript:`, `data:` or
    /// `vbscript:`.
    /// Panics when a table names a table below it that the app does not serve,
    /// names itself or one table twice, names a table another table also
    /// names, or names a table that has tables below it itself.
    pub fn new(app: impl App) -> Self {
        let app: Arc<dyn App> = Arc::new(app);
        for table in app.tables() {
            check_name("table", table.route());
            assert!(
                is_bare_file_name(table.data_file()),
                "table \"{}\" names the file \"{}\"; a table's file is a bare name inside Data/",
                table.route(),
                table.data_file()
            );
        }

        // A table's parameters go into the address beside `table`, as a
        // view's go beside `view`, so the same two words are reserved.
        for table in app.tables() {
            let params = table.controls(&Context::new(".")).unwrap_or_default();
            check_param_keys("table", table.route(), params.iter().map(Param::key));
        }

        check_pages(app.as_ref());

        let tables: Vec<&'static str> = app.tables().iter().map(|t| t.route()).collect();
        let mut seen: Vec<&'static str> = Vec::new();
        for view in app.views() {
            let name = view.route();
            check_name("view", name);
            // A view and a table are told apart by the address that asks for
            // them, so two of one name would make `?view=` and `?table=` name
            // different things under one word.
            assert!(
                !tables.contains(&name),
                "view \"{name}\" has the same name as a table; each name belongs to one of them"
            );
            assert!(
                !seen.contains(&name),
                "two views are named \"{name}\"; each view takes a name of its own"
            );
            seen.push(name);

            // A parameter keyed `view` or `table` would be asking the address
            // a question it already answers. The keys a view declares do not
            // depend on the data behind them, so a context rooted anywhere
            // serves to ask what they are; a view that cannot answer without
            // its files goes unchecked rather than refusing to build.
            let ctx = Context::new(".");
            let keys = view.param_keys(&ctx).unwrap_or_default();
            check_param_keys("view", name, keys.iter().map(String::as_str));
        }

        // A row's link is an address into a view, built by the page from the
        // row. One naming a view this app does not serve, or a parameter that
        // view does not declare, would be a link on every row to a page that
        // does not answer it. The keys are asked for the way the check on
        // reserved keys asks, and a view that cannot say without its files
        // has its parameters left unchecked.
        for table in app.tables() {
            let Some(link) = table.row_link() else {
                continue;
            };
            let Some(view) = app.view(link.view()) else {
                panic!(
                    "table \"{}\" links its rows to the view \"{}\", which this app does not serve",
                    table.route(),
                    link.view()
                );
            };
            if let Ok(keys) = view.param_keys(&Context::new(".")) {
                for (param, _) in link.args() {
                    assert!(
                        keys.iter().any(|key| key == param),
                        "table \"{}\" links its rows to the view \"{}\" with the parameter \
                         \"{param}\", which that view does not declare",
                        table.route(),
                        link.view()
                    );
                }
            }
        }

        // A frame is a page, so its name may not be one that a table, a view
        // or another frame has.
        let frames = app.frames();
        let mut framed: Vec<&'static str> = Vec::new();
        for frame in &frames {
            let name = frame.name();
            check_name("frame", name);
            assert!(
                !tables.contains(&name) && !seen.contains(&name) && !framed.contains(&name),
                "frame \"{name}\" has the same name as another page; each name belongs to one page"
            );
            framed.push(name);
        }

        // A link's name is what the switcher places it by, so it is held to
        // a page's rules and may not be one a page or another link has.
        let links = app.links();
        let mut linked: Vec<&'static str> = Vec::new();
        for link in &links {
            let name = link.name();
            check_name("link", name);
            assert!(
                !tables.contains(&name) && !seen.contains(&name) && !framed.contains(&name),
                "link \"{name}\" has the same name as a page; each name belongs to one thing"
            );
            assert!(
                !linked.contains(&name),
                "two links are named \"{name}\"; each link takes a name of its own"
            );
            if let Some(scheme) = refused_scheme(link.url()) {
                panic!(
                    "link \"{name}\" leads to a {scheme}: address, which would run in the page; \
                     a link may take any other scheme"
                );
            }
            linked.push(name);
        }

        match app.front() {
            Front::FirstTable => {}
            Front::Table(name) => assert!(
                tables.contains(&name),
                "the front page names the table \"{name}\", which this app does not serve"
            ),
            Front::View(name) => assert!(
                seen.contains(&name),
                "the front page names the view \"{name}\", which this app does not serve"
            ),
        }

        // The switcher says where each page `in_switcher` leaves in is
        // offered, and nothing about which those are. A page it left out
        // would otherwise be put somewhere nobody chose, or hidden by a
        // second way of saying what `in_switcher` already says.
        let listed = table::listed_in_order(&app.views(), &app.tables(), &frames, &links);
        let mut placed: Vec<&'static str> = Vec::new();
        for name in app.switcher() {
            assert!(
                tables.contains(&name)
                    || seen.contains(&name)
                    || framed.contains(&name)
                    || linked.contains(&name),
                "the switcher names \"{name}\", which this app does not serve"
            );
            assert!(
                !placed.contains(&name),
                "the switcher names \"{name}\" twice; each page has one place in it"
            );
            assert!(
                listed.contains(&name),
                "the switcher names \"{name}\", whose in_switcher keeps it out of the switcher"
            );
            placed.push(name);
        }
        for name in listed {
            if placed.contains(&name) {
                continue;
            }
            assert!(
                !linked.contains(&name),
                "the switcher leaves out the link \"{name}\"; every link has a place in it"
            );
            assert!(
                !framed.contains(&name),
                "the switcher leaves out the frame \"{name}\"; every frame has a place in it"
            );
            panic!(
                "the switcher leaves out \"{name}\", which in_switcher keeps in it; give it a \
                 place, or have its in_switcher say no"
            );
        }

        Self {
            app,
            index_html: DEFAULT_INDEX_HTML,
            child_env: DEFAULT_CHILD_ENV,
            command: DEFAULT_COMMAND,
            default_port: DEFAULT_PORT,
            worker_args: Vec::new(),
            before_launch: None,
            data_dir: None,
        }
    }

    /// Serve a bundle of the repository's own in place of the embedded one.
    ///
    /// It is titled and given the icon's links as the embedded one is: a
    /// title starting `Table Editor` has that replaced with the app's name,
    /// and the links go where the page carries `<!-- table-editor:head -->`.
    pub fn index_html(mut self, html: &'static str) -> Self {
        self.index_html = html;
        self
    }

    /// The environment variable marking the detached worker process. A
    /// repository whose server is registered as a system service keeps its own
    /// name here, so the service entry does not have to change.
    pub fn child_env(mut self, var: &'static str) -> Self {
        self.child_env = var;
        self
    }

    /// The subcommand that reaches [`Server::run`], used when re-invoking the
    /// binary as a detached worker.
    pub fn command(mut self, command: &'static str) -> Self {
        self.command = command;
        self
    }

    /// The port to bind when the command line names none. Each app on a
    /// machine takes its own, so one editor never lands on another's port.
    pub fn default_port(mut self, port: u16) -> Self {
        self.default_port = port;
        self
    }

    /// Arguments to pass on to the detached worker, after the table and the
    /// port.
    ///
    /// The worker is a fresh invocation of this binary, and it is given only
    /// the table and the port, so a flag the user passed the parent does not
    /// reach it. A repository whose subcommand takes a flag the serving
    /// process needs—one naming a companion service, say—forwards it here.
    /// The worker inherits the environment either way, so a setting that
    /// already lives in a variable needs no forwarding.
    ///
    /// What is forwarded lands on the worker's command line, so each argument
    /// has to be one the editor's subcommand declares. It must be a flag and
    /// not a positional, because the table is the only positional that command
    /// line has—a forwarded positional is refused outright—and it must not
    /// repeat `--port` or the table, which are passed already. An argument
    /// that breaks these rules leaves the worker unable to parse its own
    /// command line, and the launch then fails with what the worker said.
    pub fn worker_args(mut self, args: impl IntoIterator<Item = String>) -> Self {
        self.worker_args = args.into_iter().collect();
        self
    }

    /// Work to do once, in the process the user invoked, before a server is
    /// started or reused: bringing up a companion service, say. It does not run
    /// in the detached worker.
    pub fn before_launch(mut self, f: impl Fn() + Send + 'static) -> Self {
        self.before_launch = Some(Box::new(f));
        self
    }

    /// The directory the tables are in, in place of the first `Data/` found
    /// walking up from the working directory. A relative path is taken
    /// against the working directory when the server is built.
    ///
    /// The detached worker builds its server from the same `main`, so it is
    /// given the same directory without its being forwarded.
    pub fn data_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        self.data_dir = Some(std::path::absolute(&dir).unwrap_or(dir));
        self
    }

    pub fn run(self, args: ServerArgs) -> Result<()> {
        let port = self.port(&args);
        let app = self.app.name();

        if let Some(ServerCommand::Stop) = args.command {
            return launch::stop(port, app);
        }

        // A directory named for the tables is looked at before a server is
        // started or reused, so a mistake is reported by the command the
        // reader ran rather than in a worker's log. Stopping a server needs no
        // tables, so `stop` does not look.
        if let Some(dir) = &self.data_dir
            && !dir.is_dir()
        {
            bail!("the data directory {} is not a directory", dir.display());
        }

        // The detached worker carries the marker; it binds and serves. Handle
        // it before `before_launch` so only the user-invoked parent runs that.
        if std::env::var_os(self.child_env).is_some() {
            return self.serve(port, args.api_only);
        }

        if let Some(f) = &self.before_launch {
            f();
        }

        // Dev mode serves the API in the foreground so logs and Ctrl-C work;
        // Bun's dev server owns the UI and proxies `/api` here.
        if args.api_only {
            return self.serve(port, args.api_only);
        }

        // What a repository forwards to the worker is settled here, before a
        // single packet goes anywhere: an argument that could never work is
        // that, whatever else happens to be on the port.
        launch::check_worker_args(&self.worker_args)?;

        let url = self.url(&args, port);
        let occupant = launch::occupant(port);

        if args.restart && launch::replaceable(&occupant, app) {
            // A server that names no app is replaced but never adopted, so an
            // upgrade can take its port back.
            if occupant == Occupant::Unnamed {
                println!("{app}: replacing a server on port {port} that does not name its app");
            }
            launch::request_shutdown(port);
            launch::wait_until_down(port)?;
        } else if launch::serves(&occupant, app) {
            self.open_if_wanted(&args, &url);
            println!("{app}: re-using server at {url}");
            return Ok(());
        } else if occupant != Occupant::Vacant {
            let doing = if args.restart {
                "not replacing it"
            } else {
                "not starting a second one"
            };
            return Err(launch::occupied(port, &occupant, app, doing));
        }

        // Launch a detached copy of ourselves and wait until it is serving, so
        // the parent can return (this supports binding the command to a
        // double-click shortcut) and the browser never races an unbound port.
        let mut worker = launch::spawn_detached(
            self.command,
            self.child_env,
            args.table.as_deref(),
            port,
            &self.worker_args,
        )?;
        launch::wait_until_up(port, app, &mut worker)?;
        self.open_if_wanted(&args, &url);
        println!("{app}: serving at {url}");
        Ok(())
    }

    /// The port to use: the one named on the command line, or the app's own.
    fn port(&self, args: &ServerArgs) -> u16 {
        args.port.unwrap_or(self.default_port)
    }

    /// Bind the port and serve until the process is shut down (by a signal or
    /// by `POST /api/shutdown`).
    fn serve(&self, port: u16, api_only: bool) -> Result<()> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let server = bind_with_retry(addr)?;

        // Titled and given the icon's links once, rather than per request.
        let page = head::rewrite(self.index_html, self.app.as_ref());
        for request in server.incoming_requests() {
            if let Err(e) = routes::handle(
                request,
                &self.app,
                &page,
                api_only,
                self.data_dir.as_deref(),
            ) {
                eprintln!("request error: {e}");
            }
        }
        Ok(())
    }

    /// Where to point the browser.
    ///
    /// A name on the command line opens that page, whether the app serves it
    /// as a table or as a view. With no name, an app that declares a front
    /// page is opened bare, so that page decides; an app that declares none is
    /// opened on its first table by name, because a repository serving a
    /// bundle of its own may read `?table=` and know nothing of front pages.
    fn url(&self, args: &ServerArgs, port: u16) -> String {
        let base = format!("http://127.0.0.1:{port}/");
        match args.table.as_deref() {
            Some(name) if self.app.view(name).is_some() => format!("{base}?view={name}"),
            Some(name) if self.app.frames().iter().any(|f| f.name() == name) => {
                format!("{base}?frame={name}")
            }
            Some(name) => format!("{base}?table={name}"),
            None => match self.app.front() {
                Front::FirstTable => match self.app.tables().first() {
                    Some(table) => format!("{base}?table={}", table.route()),
                    None => base,
                },
                _ => base,
            },
        }
    }

    fn open_if_wanted(&self, args: &ServerArgs, url: &str) {
        if args.no_open {
            return;
        }
        if let Err(e) = launch::open_browser(url) {
            eprintln!("could not open browser: {e}");
        }
    }
}

/// Bind, retrying briefly: after a `--restart` the previous server's socket can
/// linger for a moment before the OS frees the port.
fn bind_with_retry(addr: SocketAddr) -> Result<HttpServer> {
    let mut last_err = None;
    for _ in 0..20 {
        match HttpServer::http(addr) {
            Ok(server) => return Ok(server),
            Err(e) => {
                last_err = Some(e.to_string());
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
    Err(anyhow!(
        "could not bind {}: {}",
        addr,
        last_err.unwrap_or_else(|| "unknown error".to_string())
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use clap::{CommandFactory, Parser};

    use super::*;
    use crate::context::Context;
    use crate::error::ApiError;
    use crate::error::ValidationError;
    use crate::fixture::{Clashing, Library, Straying};
    use crate::schema::{Column, RowLink, Schema};
    use crate::table::TableLogic;
    use crate::table::{App, Frame, Link, Table};
    use crate::view::{Param, View, ViewArgs, ViewData, ViewLogic};

    /// A binary that takes the editor's arguments unchanged.
    #[derive(Parser)]
    #[command(name = "library")]
    struct Cli {
        #[command(subcommand)]
        command: Command,
    }

    #[derive(Subcommand)]
    enum Command {
        Web(ServerArgs),
    }

    /// A binary that adds arguments of its own, the way a repository with a
    /// companion service does.
    #[derive(Parser)]
    #[command(name = "archive")]
    struct HostCli {
        #[command(subcommand)]
        command: HostCommand,
    }

    #[derive(Subcommand)]
    enum HostCommand {
        Web(WebArgs),
        /// A companion service of the repository's own, with a port of its own.
        ServeSpeech(SpeechArgs),
    }

    #[derive(Args)]
    struct WebArgs {
        #[command(flatten)]
        server: ServerArgs,

        #[arg(long)]
        no_service: bool,
    }

    #[derive(Args)]
    struct SpeechArgs {
        /// Port the speech service listens on. Defaults to 8765.
        #[arg(long)]
        port: Option<u16>,
    }

    fn parse(argv: &[&str]) -> ServerArgs {
        match Cli::parse_from(argv).command {
            Command::Web(args) => args,
        }
    }

    /// An app of one table and whatever views a test hands it.
    struct WithViews(Vec<&'static dyn View>);

    impl App for WithViews {
        fn name(&self) -> &str {
            "WithViews"
        }
        fn tables(&self) -> Vec<&dyn Table> {
            vec![&crate::fixture::Books]
        }
        fn views(&self) -> Vec<&dyn View> {
            self.0.clone()
        }
    }

    fn host_web(argv: &[&str]) -> WebArgs {
        match HostCli::parse_from(argv).command {
            HostCommand::Web(args) => args,
            HostCommand::ServeSpeech(_) => panic!("the web subcommand"),
        }
    }

    fn help_of(command: &mut clap::Command, subcommand: &str) -> String {
        command
            .find_subcommand_mut(subcommand)
            .unwrap_or_else(|| panic!("the {subcommand} subcommand"))
            .render_help()
            .to_string()
    }

    #[test]
    fn table_and_port_are_unset_when_unstated() {
        let args = parse(&["library", "web"]);
        assert!(args.table.is_none());
        assert!(args.port.is_none());
        assert!(!args.no_open);
    }

    #[test]
    fn a_named_table_and_flags_parse() {
        let args = parse(&["library", "web", "books", "--no-open", "--port", "9000"]);
        assert_eq!(args.table.as_deref(), Some("books"));
        assert_eq!(args.port, Some(9000));
        assert!(args.no_open);
    }

    #[test]
    fn stop_takes_the_port_as_a_global() {
        let args = parse(&["library", "web", "stop", "--port", "9000"]);
        assert!(matches!(args.command, Some(ServerCommand::Stop)));
        assert_eq!(args.port, Some(9000));
    }

    #[test]
    fn flattening_keeps_both_halves_of_the_arguments() {
        let args = host_web(&["archive", "web", "books", "--no-service", "--port", "9000"]);
        assert!(args.no_service);
        assert_eq!(args.server.table.as_deref(), Some("books"));
        assert_eq!(args.server.port, Some(9000));
    }

    #[test]
    fn flattening_keeps_the_stop_subcommand() {
        let args = host_web(&["archive", "web", "stop", "--port", "9000"]);
        assert!(matches!(args.server.command, Some(ServerCommand::Stop)));
        assert_eq!(args.server.port, Some(9000));
    }

    #[test]
    fn an_unstated_port_falls_back_to_the_apps_own() {
        let server = Server::new(Library::new()).default_port(8788);
        assert_eq!(server.port(&parse(&["library", "web"])), 8788);
        assert_eq!(
            server.port(&parse(&["library", "web", "--port", "9000"])),
            9000
        );
    }

    #[test]
    fn the_default_port_is_8787_until_an_app_names_its_own() {
        let server = Server::new(Library::new());
        assert_eq!(server.port(&parse(&["library", "web"])), 8787);
    }

    #[test]
    fn url_opens_the_first_table_when_the_app_declares_no_front_page() {
        // Named rather than left bare, because a repository serving a bundle
        // of its own may read `?table=` and know nothing of front pages.
        let server = Server::new(crate::fixture::Plain::new());
        let args = parse(&["library", "web"]);
        assert_eq!(
            server.url(&args, server.port(&args)),
            "http://127.0.0.1:8787/?table=books"
        );
    }

    #[test]
    fn url_names_the_table_and_port() {
        let server = Server::new(Library::new());
        let args = parse(&["library", "web", "genres", "--port", "8788"]);
        assert_eq!(
            server.url(&args, server.port(&args)),
            "http://127.0.0.1:8788/?table=genres"
        );
    }

    #[test]
    fn url_names_nothing_when_nothing_was_named() {
        // The app's front page decides what a bare address opens, and the
        // browser resolves it, so the launcher does not have to know.
        let server = Server::new(Library::new());
        let args = parse(&["library", "web"]);
        assert_eq!(
            server.url(&args, server.port(&args)),
            "http://127.0.0.1:8787/"
        );
    }

    #[test]
    fn url_names_a_view_the_app_serves_as_a_view() {
        let server = Server::new(Library::new());
        let args = parse(&["library", "web", "on-loan"]);
        assert_eq!(
            server.url(&args, server.port(&args)),
            "http://127.0.0.1:8787/?view=on-loan"
        );
    }

    #[test]
    fn builders_override_the_defaults() {
        let server = Server::new(Library::new())
            .index_html("<!doctype html><title>Library</title>")
            .child_env("LIBRARY_WEB_CHILD")
            .command("edit")
            .default_port(8790)
            .worker_args(["--no-service".to_string()]);
        assert_eq!(server.index_html, "<!doctype html><title>Library</title>");
        assert_eq!(server.child_env, "LIBRARY_WEB_CHILD");
        assert_eq!(server.command, "edit");
        assert_eq!(server.default_port, 8790);
        assert_eq!(server.worker_args, ["--no-service"]);
    }

    #[test]
    fn a_relative_data_directory_is_taken_against_the_working_directory() {
        let server = Server::new(Library::new()).data_dir("Tables");
        assert_eq!(
            server.data_dir,
            Some(std::env::current_dir().unwrap().join("Tables"))
        );

        let absolute = std::env::temp_dir().join("Tables");
        let server = Server::new(Library::new()).data_dir(absolute.clone());
        assert_eq!(server.data_dir, Some(absolute));
    }

    #[test]
    fn a_data_directory_that_is_not_there_is_refused_before_anything_is_started() {
        // Something else is listening, so a launch that probed the port first
        // would complain about the port. The directory is the complaint,
        // because it is settled before anything is asked of the network, and
        // before anything the app launches alongside the server.
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port().to_string();
        let missing = std::env::temp_dir().join("table-editor-no-such-directory");
        let launched = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&launched);

        let failure = Server::new(Library::new())
            .data_dir(missing.clone())
            .before_launch(move || {
                counter.fetch_add(1, Ordering::Relaxed);
            })
            .run(parse(&["library", "web", "--no-open", "--port", &port]))
            .expect_err("a data directory that is not there");

        assert_eq!(
            failure.to_string(),
            format!(
                "the data directory {} is not a directory",
                missing.display()
            )
        );
        assert_eq!(launched.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn stop_does_not_look_for_the_data_directory() {
        let missing = std::env::temp_dir().join("table-editor-no-such-directory");
        // Port 1 is privileged and never has our server, so the stop is a no-op.
        Server::new(Library::new())
            .data_dir(missing)
            .run(parse(&["library", "web", "stop", "--port", "1"]))
            .unwrap();
    }

    #[test]
    fn help_states_the_apps_own_defaults() {
        let mut command = ServerArgs::augment_help(Cli::command(), "books", 8788);
        let help = help_of(&mut command, "web");

        assert!(help.contains("Defaults to books."), "{help}");
        assert!(help.contains("Defaults to 8788."), "{help}");
    }

    #[test]
    fn help_reaches_arguments_a_repository_has_flattened_into_its_own() {
        let mut command = ServerArgs::augment_help(HostCli::command(), "books", 8788);
        let help = help_of(&mut command, "web");

        assert!(help.contains("Defaults to books."), "{help}");
        assert!(help.contains("Defaults to 8788."), "{help}");
        // The repository's own arguments are left as they were.
        assert!(help.contains("--no-service"), "{help}");
    }

    #[test]
    fn a_repositorys_own_port_keeps_its_own_help() {
        let mut command = ServerArgs::augment_help(HostCli::command(), "books", 8788);
        let help = help_of(&mut command, "serve-speech");

        // Clap drops the full stop a doc comment ends in; the point is that
        // this is still the repository's own sentence.
        assert!(
            help.contains("Port the speech service listens on"),
            "{help}"
        );
        assert!(help.contains("Defaults to 8765"), "{help}");
        assert!(!help.contains("Defaults to 8788"), "{help}");
        assert!(!help.contains("127.0.0.1"), "{help}");
    }

    #[test]
    fn help_a_repository_has_already_written_is_left_alone() {
        let command = Cli::command().mut_subcommand("web", |web| {
            web.mut_arg("port", |arg| arg.help("Port for the editor. Ask Ada."))
        });
        let mut command = ServerArgs::augment_help(command, "books", 8788);
        let help = help_of(&mut command, "web");

        assert!(help.contains("Ask Ada."), "{help}");
        assert!(!help.contains("Defaults to 8788."), "{help}");
        // Both arguments are judged together, so the table is left as it was.
        assert!(!help.contains("Defaults to books."), "{help}");
    }

    #[test]
    fn a_command_without_the_editors_arguments_is_left_alone() {
        let command = ServerArgs::augment_help(clap::Command::new("bare"), "books", 8788);
        assert_eq!(command.get_name(), "bare");
        assert_eq!(command.get_arguments().count(), 0);
    }

    #[test]
    fn a_worker_argument_that_cannot_work_is_refused_whatever_is_on_the_port() {
        // Something else is listening, so a launch that probed the port first
        // would complain about the port. The argument is the complaint,
        // because it is settled before anything is asked of the network.
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port().to_string();

        let failure = Server::new(Library::new())
            .worker_args(["books".to_string()])
            .run(parse(&["library", "web", "--no-open", "--port", &port]))
            .expect_err("a positional cannot be forwarded to the worker");

        assert!(failure.to_string().contains("not a flag"), "{failure}");
    }

    #[test]
    #[should_panic(expected = "reserved name")]
    fn a_table_may_not_take_a_reserved_name() {
        let _ = Server::new(Clashing::new());
    }

    #[test]
    #[should_panic(expected = "reserved name")]
    fn a_view_may_not_take_a_reserved_name() {
        struct Reserved;
        impl ViewLogic for Reserved {
            fn name(&self) -> &'static str {
                "health"
            }
            fn title(&self) -> &'static str {
                "Health"
            }
            fn render(&self, _args: &ViewArgs, _ctx: &Context) -> Result<ViewData, ApiError> {
                Ok(ViewData::new())
            }
        }
        let _ = Server::new(WithViews(vec![&Reserved]));
    }

    #[test]
    #[should_panic(expected = "same name as a table")]
    fn a_view_may_not_take_a_tables_name() {
        struct Books;
        impl ViewLogic for Books {
            fn name(&self) -> &'static str {
                "books"
            }
            fn title(&self) -> &'static str {
                "Books"
            }
            fn render(&self, _args: &ViewArgs, _ctx: &Context) -> Result<ViewData, ApiError> {
                Ok(ViewData::new())
            }
        }
        let _ = Server::new(WithViews(vec![&Books]));
    }

    #[test]
    #[should_panic(expected = "two views are named")]
    fn two_views_may_not_share_a_name() {
        let _ = Server::new(WithViews(vec![
            &crate::fixture::Shelf,
            &crate::fixture::Shelf,
        ]));
    }

    #[test]
    #[should_panic(expected = "front page names the view")]
    fn the_front_page_may_not_name_a_view_the_app_does_not_serve() {
        struct Missing;
        impl App for Missing {
            fn name(&self) -> &str {
                "Missing"
            }
            fn tables(&self) -> Vec<&dyn Table> {
                vec![&crate::fixture::Books]
            }
            fn front(&self) -> Front {
                Front::View("nowhere")
            }
        }
        let _ = Server::new(Missing);
    }

    #[test]
    #[should_panic(expected = "front page names the table")]
    fn the_front_page_may_not_name_a_table_the_app_does_not_serve() {
        struct Missing;
        impl App for Missing {
            fn name(&self) -> &str {
                "Missing"
            }
            fn tables(&self) -> Vec<&dyn Table> {
                vec![&crate::fixture::Books]
            }
            fn front(&self) -> Front {
                Front::Table("nowhere")
            }
        }
        let _ = Server::new(Missing);
    }

    /// A view the switcher leaves out, as a page about one thing is.
    struct Unlisted;

    impl ViewLogic for Unlisted {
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

    /// The fixture's two views and two tables, and one view left out of the
    /// switcher, offered in whatever order a test names.
    struct Ordered(Vec<&'static str>);

    impl App for Ordered {
        fn name(&self) -> &str {
            "Ordered"
        }
        fn tables(&self) -> Vec<&dyn Table> {
            vec![&crate::fixture::Books, &crate::fixture::Genres]
        }
        fn views(&self) -> Vec<&dyn View> {
            vec![&crate::fixture::OnLoan, &Unlisted, &crate::fixture::Shelf]
        }
        fn switcher(&self) -> Vec<&'static str> {
            self.0.clone()
        }
    }

    #[test]
    fn the_switcher_may_put_a_table_before_a_view() {
        let order = vec!["books", "on-loan", "genres", "shelf"];
        let server = Server::new(Ordered(order.clone()));
        assert_eq!(server.app.switcher(), order);
    }

    #[test]
    #[should_panic(expected = "the switcher names \"nowhere\", which this app does not serve")]
    fn the_switcher_may_not_name_a_page_the_app_does_not_serve() {
        let _ = Server::new(Ordered(vec![
            "books", "on-loan", "nowhere", "genres", "shelf",
        ]));
    }

    #[test]
    #[should_panic(expected = "the switcher names \"books\" twice")]
    fn the_switcher_may_not_name_a_page_twice() {
        let _ = Server::new(Ordered(vec![
            "books", "on-loan", "books", "genres", "shelf",
        ]));
    }

    #[test]
    #[should_panic(expected = "the switcher names \"story\", whose in_switcher keeps it out")]
    fn the_switcher_may_not_name_a_page_its_in_switcher_keeps_out() {
        let _ = Server::new(Ordered(vec![
            "books", "on-loan", "story", "genres", "shelf",
        ]));
    }

    #[test]
    #[should_panic(expected = "the switcher leaves out \"genres\", which in_switcher keeps in it")]
    fn the_switcher_may_not_leave_out_a_page_its_in_switcher_keeps_in() {
        let _ = Server::new(Ordered(vec!["books", "on-loan", "shelf"]));
    }

    /// The fixture's two views and two tables with whatever links a test
    /// names, offered in the order it names, or in the default order where it
    /// names none.
    struct WithLinks {
        links: Vec<Link>,
        order: Option<Vec<&'static str>>,
    }

    impl WithLinks {
        fn new(links: Vec<Link>) -> Self {
            Self { links, order: None }
        }

        fn ordered(links: Vec<Link>, order: Vec<&'static str>) -> Self {
            Self {
                links,
                order: Some(order),
            }
        }
    }

    impl App for WithLinks {
        fn name(&self) -> &str {
            "With links"
        }
        fn tables(&self) -> Vec<&dyn Table> {
            vec![&crate::fixture::Books, &crate::fixture::Genres]
        }
        fn views(&self) -> Vec<&dyn View> {
            vec![&crate::fixture::OnLoan, &crate::fixture::Shelf]
        }
        fn links(&self) -> Vec<Link> {
            self.links.clone()
        }
        fn switcher(&self) -> Vec<&'static str> {
            match &self.order {
                Some(order) => order.clone(),
                None => table::listed_in_order(&self.views(), &self.tables(), &[], &self.links),
            }
        }
    }

    fn catalogue() -> Link {
        Link::new("catalogue", "Catalogue", "https://example.com/")
    }

    fn ledger() -> Link {
        Link::new(
            "ledger",
            "Ledger",
            "ms-excel:ofe|u|https://example.com/Ledger.xlsx",
        )
    }

    #[test]
    fn the_switcher_may_put_a_link_among_the_pages() {
        let order = vec!["on-loan", "ledger", "books", "shelf", "genres", "catalogue"];
        let server = Server::new(WithLinks::ordered(
            vec![catalogue(), ledger()],
            order.clone(),
        ));
        assert_eq!(server.app.switcher(), order);
    }

    #[test]
    #[should_panic(expected = "the switcher leaves out the link \"ledger\"")]
    fn the_switcher_may_not_leave_out_a_link() {
        let _ = Server::new(WithLinks::ordered(
            vec![catalogue(), ledger()],
            vec!["on-loan", "shelf", "books", "genres", "catalogue"],
        ));
    }

    #[test]
    #[should_panic(expected = "the switcher names \"ledger\" twice")]
    fn the_switcher_may_not_name_a_link_twice() {
        let _ = Server::new(WithLinks::ordered(
            vec![catalogue(), ledger()],
            vec![
                "ledger",
                "on-loan",
                "shelf",
                "books",
                "genres",
                "catalogue",
                "ledger",
            ],
        ));
    }

    #[test]
    #[should_panic(expected = "link \"books\" has the same name as a page")]
    fn a_link_may_not_share_a_tables_name() {
        let _ = Server::new(WithLinks::new(vec![Link::new(
            "books",
            "Books",
            "https://example.com/",
        )]));
    }

    #[test]
    #[should_panic(expected = "link \"shelf\" has the same name as a page")]
    fn a_link_may_not_share_a_views_name() {
        let _ = Server::new(WithLinks::new(vec![Link::new(
            "shelf",
            "Shelf",
            "https://example.com/",
        )]));
    }

    #[test]
    #[should_panic(expected = "two links are named \"catalogue\"")]
    fn a_link_may_not_share_another_links_name() {
        let _ = Server::new(WithLinks::new(vec![catalogue(), catalogue()]));
    }

    #[test]
    #[should_panic(expected = "link \"health\" uses a reserved name")]
    fn a_link_may_not_take_a_reserved_name() {
        let _ = Server::new(WithLinks::new(vec![Link::new(
            "health",
            "Health",
            "https://example.com/",
        )]));
    }

    #[test]
    #[should_panic(expected = "link \"two words\" has ' ' in its name")]
    fn a_link_may_not_take_a_name_an_address_would_escape() {
        let _ = Server::new(WithLinks::new(vec![Link::new(
            "two words",
            "Two words",
            "https://example.com/",
        )]));
    }

    #[test]
    #[should_panic(expected = "link \"catalogue\" leads to a javascript: address")]
    fn a_link_may_not_run_script() {
        let _ = Server::new(WithLinks::new(vec![Link::new(
            "catalogue",
            "Catalogue",
            " \u{1}JavaScript:alert(1)",
        )]));
    }

    /// The fixture's books with the frames a test names, and an order where it
    /// gives one.
    struct WithFrames(Vec<&'static str>, Option<Vec<&'static str>>);

    impl App for WithFrames {
        fn name(&self) -> &str {
            "With frames"
        }
        fn tables(&self) -> Vec<&dyn Table> {
            vec![&crate::fixture::Books]
        }
        fn frames(&self) -> Vec<Frame> {
            let frame = |name: &&'static str| Frame::new(name, "Frame", "<p>");
            self.0.iter().map(frame).collect()
        }
        fn switcher(&self) -> Vec<&'static str> {
            self.1.clone().unwrap_or_else(|| {
                table::listed_in_order(&self.views(), &self.tables(), &self.frames(), &[])
            })
        }
    }

    #[test]
    fn a_frame_is_offered_after_the_tables_and_opened_by_name() {
        let server = Server::new(WithFrames(vec!["map"], None));
        assert_eq!(server.app.switcher(), ["books", "map"]);
        let args = parse(&["library", "web", "map"]);
        assert_eq!(server.url(&args, 8787), "http://127.0.0.1:8787/?frame=map");
    }

    #[test]
    #[should_panic(expected = "the switcher leaves out the frame \"map\"")]
    fn the_switcher_may_not_leave_out_a_frame() {
        let _ = Server::new(WithFrames(vec!["map"], Some(vec!["books"])));
    }

    #[test]
    #[should_panic(expected = "frame \"books\" has the same name as another page")]
    fn a_frame_may_not_share_a_tables_name() {
        let _ = Server::new(WithFrames(vec!["books"], None));
    }

    #[test]
    #[should_panic(expected = "frame \"map\" has the same name as another page")]
    fn a_frame_may_not_share_another_frames_name() {
        let _ = Server::new(WithFrames(vec!["map", "map"], None));
    }

    #[test]
    #[should_panic(expected = "frame \"frames\" uses a reserved name")]
    fn a_frame_may_not_take_a_reserved_name() {
        let _ = Server::new(WithFrames(vec!["frames"], None));
    }

    #[test]
    fn a_refused_scheme_is_read_as_a_browser_reads_it() {
        assert_eq!(refused_scheme("javascript:alert(1)"), Some("javascript"));
        assert_eq!(refused_scheme("  JAVASCRIPT:alert(1)"), Some("javascript"));
        assert_eq!(
            refused_scheme("java\tscr\nipt:alert(1)"),
            Some("javascript")
        );
        assert_eq!(refused_scheme("Data:text/html,hi"), Some("data"));
        assert_eq!(refused_scheme("vbscript:msgbox(1)"), Some("vbscript"));
        assert_eq!(refused_scheme("https://example.com/"), None);
        assert_eq!(
            refused_scheme("ms-excel:ofe|u|https://example.com/L.xlsx"),
            None
        );
        assert_eq!(refused_scheme("mailto:someone@example.com"), None);
        assert_eq!(refused_scheme("relative/javascript:path"), None);
        assert_eq!(refused_scheme("no scheme at all"), None);
    }

    #[test]
    #[should_panic(expected = "the address uses that word to say which page it is on")]
    fn a_parameter_may_not_be_keyed_for_the_address_itself() {
        struct Hijack;
        impl ViewLogic for Hijack {
            fn name(&self) -> &'static str {
                "hijack"
            }
            fn title(&self) -> &'static str {
                "Hijack"
            }
            fn params(&self, _ctx: &Context, _asked: &ViewArgs) -> Result<Vec<Param>, ApiError> {
                Ok(vec![Param::string("view", "View")])
            }
            fn render(&self, _args: &ViewArgs, _ctx: &Context) -> Result<ViewData, ApiError> {
                Ok(ViewData::new())
            }
        }
        let _ = Server::new(WithViews(vec![&Hijack]));
    }

    #[test]
    #[should_panic(expected = "the address uses that word to say which page it is on")]
    fn a_parameter_may_not_be_keyed_for_a_table_either() {
        struct Hijack;
        impl ViewLogic for Hijack {
            fn name(&self) -> &'static str {
                "hijack"
            }
            fn title(&self) -> &'static str {
                "Hijack"
            }
            fn params(&self, _ctx: &Context, _asked: &ViewArgs) -> Result<Vec<Param>, ApiError> {
                Ok(vec![Param::select("table", "Table", ["books"])])
            }
            fn render(&self, _args: &ViewArgs, _ctx: &Context) -> Result<ViewData, ApiError> {
                Ok(ViewData::new())
            }
        }
        let _ = Server::new(WithViews(vec![&Hijack]));
    }

    /// A table whose rows link into the fixture's `on-loan` view, or into
    /// whatever view and parameter a test names instead.
    struct Linked {
        view: &'static str,
        param: &'static str,
    }

    impl TableLogic for Linked {
        type Row = crate::fixture::Genre;

        fn name(&self) -> &'static str {
            "linked"
        }
        fn file(&self) -> &'static str {
            "Linked.jsonl"
        }
        fn title(&self) -> &'static str {
            "Linked"
        }
        fn schema(&self, _ctx: &Context) -> Result<Schema, ApiError> {
            Ok(Schema::new([Column::string("genre", "Genre")]))
        }
        fn validate(
            &self,
            _rows: &[crate::fixture::Genre],
            _ctx: &Context,
        ) -> Result<Vec<ValidationError>, ApiError> {
            Ok(Vec::new())
        }
        fn link(&self) -> Option<RowLink> {
            Some(RowLink::new(self.view).arg(self.param, "genre"))
        }
    }

    /// A view that cannot say what its parameters are without its files.
    struct Unreadable;

    impl ViewLogic for Unreadable {
        fn name(&self) -> &'static str {
            "unreadable"
        }
        fn title(&self) -> &'static str {
            "Unreadable"
        }
        fn params(&self, ctx: &Context, _asked: &ViewArgs) -> Result<Vec<Param>, ApiError> {
            let _: Vec<crate::fixture::Genre> = ctx.rows("Nowhere.jsonl")?;
            Ok(Vec::new())
        }
        fn render(&self, _args: &ViewArgs, _ctx: &Context) -> Result<ViewData, ApiError> {
            Ok(ViewData::new())
        }
    }

    struct WithLink(Linked);

    impl App for WithLink {
        fn name(&self) -> &str {
            "WithLink"
        }
        fn tables(&self) -> Vec<&dyn Table> {
            vec![&self.0]
        }
        fn views(&self) -> Vec<&dyn View> {
            vec![&crate::fixture::OnLoan, &Unreadable]
        }
    }

    #[test]
    fn a_row_may_link_to_a_view_by_a_parameter_it_declares() {
        let _ = Server::new(WithLink(Linked {
            view: "on-loan",
            param: "genre",
        }));
    }

    #[test]
    fn a_view_that_cannot_list_its_parameters_leaves_them_unchecked() {
        let _ = Server::new(WithLink(Linked {
            view: "unreadable",
            param: "codename",
        }));
    }

    #[test]
    #[should_panic(expected = "which this app does not serve")]
    fn a_row_may_not_link_to_a_view_the_app_does_not_serve() {
        let _ = Server::new(WithLink(Linked {
            view: "story",
            param: "genre",
        }));
    }

    #[test]
    #[should_panic(expected = "which that view does not declare")]
    fn a_row_may_not_link_by_a_parameter_the_view_does_not_declare() {
        let _ = Server::new(WithLink(Linked {
            view: "on-loan",
            param: "codename",
        }));
    }

    #[test]
    #[should_panic(expected = "takes letters, digits")]
    fn a_view_name_may_not_carry_a_character_an_address_reserves() {
        struct Spaced;
        impl ViewLogic for Spaced {
            fn name(&self) -> &'static str {
                "on loan"
            }
            fn title(&self) -> &'static str {
                "On loan"
            }
            fn render(&self, _args: &ViewArgs, _ctx: &Context) -> Result<ViewData, ApiError> {
                Ok(ViewData::new())
            }
        }
        let _ = Server::new(WithViews(vec![&Spaced]));
    }

    #[test]
    fn a_name_is_made_of_what_an_address_carries_unchanged() {
        assert_eq!(reserved_url_character("on-loan"), None);
        assert_eq!(reserved_url_character("books_2.0~a"), None);
        assert_eq!(reserved_url_character("on loan"), Some(' '));
        assert_eq!(reserved_url_character("on/loan"), Some('/'));
        assert_eq!(reserved_url_character("what?"), Some('?'));
        assert_eq!(reserved_url_character("a&b"), Some('&'));
        assert_eq!(reserved_url_character("café"), Some('é'));
    }

    #[test]
    #[should_panic(expected = "bare name inside Data/")]
    fn a_tables_file_may_not_be_a_path() {
        let _ = Server::new(Straying::new());
    }

    #[test]
    fn a_bare_file_name_is_one_file_in_the_data_directory() {
        assert!(is_bare_file_name("Books.jsonl"));
        assert!(is_bare_file_name("books.with.dots.jsonl"));

        for stray in [
            "",
            ".",
            "..",
            "../Books.jsonl",
            "sub/Books.jsonl",
            r"sub\Books.jsonl",
            "/etc/passwd",
        ] {
            assert!(!is_bare_file_name(stray), "{stray}");
        }
    }

    #[test]
    fn the_server_can_be_moved_to_another_thread() {
        fn assert_send<T: Send>(_: &T) {}
        let server = Server::new(Library::new()).before_launch(|| {});
        assert_send(&server);
    }

    /// Whatever the build script found, the page is held to the standard for
    /// what it claims to be: a checkout that has never run bun is a legitimate
    /// state and passes here, and a checkout that has built the bundle is held
    /// to everything a released page must be.
    #[test]
    fn the_embedded_page_is_what_it_says_it_is() {
        assert!(DEFAULT_INDEX_HTML.starts_with("<!doctype html>"));
        // Both carry the title the app's name replaces and the place the
        // icon's links go.
        assert!(DEFAULT_INDEX_HTML.contains("<title>Table Editor"));
        assert!(DEFAULT_INDEX_HTML.contains(head::MARKER));
        match BUNDLE_KIND {
            "built" => {
                // One self-contained page: the element the editor mounts on,
                // and its script inlined rather than fetched.
                assert!(DEFAULT_INDEX_HTML.contains(r#"<div id="root">"#));
                assert!(!DEFAULT_INDEX_HTML.contains(r#"src="/src/main.tsx""#));
                assert!(
                    DEFAULT_INDEX_HTML.len() > 50_000,
                    "the bundle is {} bytes, which is too small to be the built editor",
                    DEFAULT_INDEX_HTML.len()
                );
            }
            "placeholder" => {
                // It says which file is missing, since that is the whole of
                // what it is for.
                assert!(DEFAULT_INDEX_HTML.contains("assets/index.html"));
                assert!(!DEFAULT_INDEX_HTML.contains(r#"<div id="root">"#));
            }
            other => panic!("the build script embedded a page of unknown kind {other:?}"),
        }
    }

    #[test]
    fn stop_does_not_run_before_launch() {
        let ran = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&ran);
        let server = Server::new(Library::new()).before_launch(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        });

        // Port 1 is privileged and never has our server, so the stop is a no-op.
        server
            .run(parse(&["library", "web", "stop", "--port", "1"]))
            .unwrap();
        assert_eq!(ran.load(Ordering::Relaxed), 0);
    }

    /// A table of books that puts the tables named in `below` below it.
    struct Above {
        name: &'static str,
        below: Vec<&'static str>,
    }

    impl TableLogic for Above {
        type Row = crate::fixture::Book;
        fn name(&self) -> &'static str {
            self.name
        }
        fn file(&self) -> &'static str {
            crate::fixture::BOOKS_FILE
        }
        fn title(&self) -> &'static str {
            "Above"
        }
        fn schema(&self, _ctx: &Context) -> Result<crate::Schema, ApiError> {
            Ok(crate::Schema::new([crate::Column::string(
                "title", "Title",
            )]))
        }
        fn validate(
            &self,
            _rows: &[crate::fixture::Book],
            _ctx: &Context,
        ) -> Result<Vec<crate::ValidationError>, ApiError> {
            Ok(Vec::new())
        }
        fn below(&self) -> Vec<crate::Below> {
            self.below
                .iter()
                .map(|name| crate::Below::table(*name))
                .collect()
        }
    }

    struct Stacked(Vec<Above>);

    impl App for Stacked {
        fn name(&self) -> &str {
            "Stacked"
        }
        fn tables(&self) -> Vec<&dyn Table> {
            self.0.iter().map(|t| t as &dyn Table).collect()
        }
    }

    fn above(name: &'static str, below: &[&'static str]) -> Above {
        Above {
            name,
            below: below.to_vec(),
        }
    }

    #[test]
    fn tables_below_one_another_make_a_page() {
        let _ = Server::new(Stacked(vec![
            above("plan", &["extras", "caps"]),
            above("extras", &[]),
            above("caps", &[]),
        ]));
    }

    #[test]
    #[should_panic(expected = "which is not a table this app serves")]
    fn a_table_below_must_be_served() {
        let _ = Server::new(Stacked(vec![above("plan", &["nowhere"])]));
    }

    #[test]
    #[should_panic(expected = "puts itself below itself")]
    fn a_table_may_not_be_below_itself() {
        let _ = Server::new(Stacked(vec![above("plan", &["plan"])]));
    }

    #[test]
    #[should_panic(expected = "below it twice")]
    fn a_table_may_not_be_below_another_twice() {
        let _ = Server::new(Stacked(vec![
            above("plan", &["extras", "extras"]),
            above("extras", &[]),
        ]));
    }

    #[test]
    #[should_panic(expected = "is below both")]
    fn a_table_may_not_be_below_two_tables() {
        let _ = Server::new(Stacked(vec![
            above("plan", &["extras"]),
            above("budget", &["extras"]),
            above("extras", &[]),
        ]));
    }

    #[test]
    #[should_panic(expected = "has tables below it itself")]
    fn a_table_below_another_may_not_have_tables_below_it() {
        let _ = Server::new(Stacked(vec![
            above("plan", &["extras"]),
            above("extras", &["caps"]),
            above("caps", &[]),
        ]));
    }
}
