# TableEditor

[![CI](https://github.com/RKeelan/TableEditor/actions/workflows/ci.yml/badge.svg)](https://github.com/RKeelan/TableEditor/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/RKeelan/TableEditor/blob/main/LICENSE)

`table-editor` is a loopback HTTP server and an embedded browser bundle for editing a repository's `Data/*.jsonl` tables. A repository describes its own tables in Rust—one `TableLogic` implementation per table and one `App` implementation for the collection—and gets the server, the routes, the file I/O, and the UI from the crate.

The browser holds no per-repository knowledge. Every table sends a column schema with its rows, and the editor renders whatever that schema describes, so a new table needs Rust and no JavaScript. The built page ships inside the published crate.

## Depending on the crate

```toml
table-editor = "=0.10.0"
```

The default `server` feature is the editor: the HTTP server, the launcher, the column schema, the loopback probes, and the embedded bundle. A crate that only reads and writes the table files turns it off:

```toml
table-editor = { version = "=0.10.0", default-features = false }
```

That leaves the `jsonl` codec, the `amount` module and the error types, which depend only on `serde` and `serde_json`.

The minimum supported Rust version is 1.88.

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

`parse` and `serialize` default to plain JSONL, and `derive`, `stamp`, `overview` and `siblings` to nothing, so a table implements only what it needs.

## Documentation

* [Files and the API](https://github.com/RKeelan/TableEditor/blob/main/docs/api.md): the table files, the endpoints, and the JSON they answer with.
* [Tables](https://github.com/RKeelan/TableEditor/blob/main/docs/tables.md): the column schema, what a write sends, stamps, overviews, parameters, and several tables on one page.
* [The editor page](https://github.com/RKeelan/TableEditor/blob/main/docs/editor.md): how editing, saving, notes and the keyboard behave.
* [Views](https://github.com/RKeelan/TableEditor/blob/main/docs/views.md): read-only pages of rows, cards or detail, and the actions on them.
* [The app and the server](https://github.com/RKeelan/TableEditor/blob/main/docs/app.md): the theme, the title and icon, reserved names, launching, hooks, and probing.
* [Developing](https://github.com/RKeelan/TableEditor/blob/main/docs/developing.md): the browser bundle, the example, releasing, and the commands.
* [Changelog](https://github.com/RKeelan/TableEditor/blob/main/CHANGELOG.md): what each version changed, and what a version bump means.

## Licence

MIT. See [LICENSE](https://github.com/RKeelan/TableEditor/blob/main/LICENSE).
