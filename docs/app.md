# The app and the server

## Writing a consumer

`Cli::parse()` works as well; it just leaves the two arguments describing the crate's defaults rather than this app's.

`augment_help` walks the whole command tree, so it does not matter where `ServerArgs` was flattened. It rewrites a command only where that command holds both `table` and `port` and both still carry this crate's own help, which is exactly what flattening `ServerArgs` leaves behind. A repository's own `--port` on some other subcommand is left as it was, and so is one whose help the repository has already rewritten. Nothing but the help text changes.

The consumer brings its own `anyhow`, `clap`, `serde`, and `serde_json`; the crate re-exports none of them.

`parse` and `serialize` default to plain JSONL, so a table whose row type serializes the way it is stored implements neither. `derive`, `stamp`, `overview` and `siblings` default to nothing.

`Table` is the object-safe façade the router dispatches through. A type implementing `TableLogic` gets it from the blanket implementation, as one implementing `ViewLogic` gets `View`. A wrapper that implements neither may implement `Table` or `View` itself and pass each request to the one inside; a type implementing both `TableLogic` and `Table` would collide with the blanket implementation.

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

A table, a view, a frame or a link may not be named `app`, `derive`, `frames`, `health`, `shutdown`, `stop`, or `views`, nor after any of the icon's files without its extension: `icon`, `favicon-16x16`, `favicon-32x32`, `apple-touch-icon`, `android-chrome-192x192`, `android-chrome-512x512`, or `manifest`. `app`, `frames`, `health`, `shutdown` and `views` are matched before the table routes, `frames` and `views` because `/api/frames/<frame>` and `/api/views/<view>` are among them; `derive` is reserved because it is the name of a table's endpoint, `/api/<table>/derive`; and `stop` is the `stop` subcommand, which clap reads before the positional name, so such a table would be unreachable. The icon's names are reserved so that no table or view shares a name with a file the editor serves. Building a `Server` over any of them panics rather than serving it.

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

`after_write` may return a sentence for the reader: that the push failed, say, which would otherwise be in a log nobody is reading. A save's answer carries it as `notice`, after the stamp's sentence where there is one (see [Stamps](tables.md#stamps)), and the page shows it beside the time of the save; an action's carries it after the action's own sentence, or after what went wrong where the action wrote and then failed.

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
