import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { type AppPayload, getApp } from "./lib/api";
import { describeError } from "./lib/errors";
import { holdsTable, pendingActions } from "./lib/pending";
import { type PendingSave, leave } from "./lib/save";
import {
  type Target,
  isPageClick,
  offered,
  parseTarget,
  tableHref,
  viewHref,
} from "./lib/view";
import { NoteLayer } from "./components/NotePopover";
import { TableEditor } from "./components/TableEditor";
import { UndoToasts } from "./components/UndoToasts";
import { ThemeMenu } from "./components/ThemeMenu";
import { ViewPage } from "./components/ViewPage";

/** What to open: what the address asks for, or, where it asks for nothing,
 *  whatever the app puts on its front page — falling back to the first table,
 *  which is what an app that names no front page opens. */
export function resolveTarget(app: AppPayload, asked: Target): Target {
  if (asked.kind !== "none") return asked;
  const front = app.front;
  if (front && "view" in front) {
    return { kind: "view", name: front.view, args: {} };
  }
  if (front && "table" in front) {
    return { kind: "table", name: front.table, args: {} };
  }
  const first = app.tables[0];
  return first
    ? { kind: "table", name: first.table, args: {} }
    : { kind: "none" };
}

/** Whether the app serves what the address asked for. */
export function isServed(app: AppPayload, target: Target): boolean {
  if (target.kind === "view") {
    return (app.views ?? []).some((v) => v.view === target.name);
  }
  if (target.kind === "table") {
    return app.tables.some((t) => t.table === target.name);
  }
  return false;
}

export function App() {
  const [app, setApp] = useState<AppPayload | null>(null);
  const [error, setError] = useState<string | null>(null);
  // How the switcher reaches the editor's pending write before leaving it.
  const pending = useRef<PendingSave>({
    flush: async () => {},
    waiting: () => false,
    failing: () => false,
  });

  useEffect(() => {
    let live = true;
    getApp()
      .then((payload) => {
        if (live) setApp(payload);
      })
      .catch((e) => {
        if (live) setError(describeError(e));
      });
    return () => {
      live = false;
    };
  }, []);

  // The address, held here rather than read at each render, so that asking a
  // view a new question can rewrite it and answer in place: a full navigation
  // would tear the page down and take the focus with it. Back and Forward
  // arrive as `popstate` and are read the same way.
  const [search, setSearch] = useState(window.location.search);
  useEffect(() => {
    const reread = () => setSearch(window.location.search);
    window.addEventListener("popstate", reread);
    return () => window.removeEventListener("popstate", reread);
  }, []);

  /** Ask something else of the page already open. One question is one entry in
   *  the history, and asking the same one again is no entry at all. */
  const ask = (href: string) => {
    if (href === window.location.search) return;
    window.history.pushState(null, "", href);
    setSearch(href);
  };

  /** Put the address back to the question the page still answers, in place of
   *  the one Back or Forward asked. */
  const restore = useCallback((href: string) => {
    window.history.replaceState(null, "", href);
    setSearch(href);
  }, []);

  const asked = parseTarget(search);
  const target = app ? resolveTarget(app, asked) : null;

  // A table reached in place from a detail page waits for what was pressed
  // there: read before the post lands, it would hold rows older than the file,
  // and its next save would be refused. Once it has read, that read is the page
  // an action with no answer was waiting to have checked.
  const actions = useSyncExternalStore(
    pendingActions.subscribe,
    pendingActions.actions,
  );
  const tableWaits = target?.kind === "table" && holdsTable(actions);
  const tableReads = target?.kind === "table" && !tableWaits;
  useEffect(() => {
    if (tableReads) pendingActions.fetched(pendingActions.ticket());
  }, [tableReads]);
  // What the switcher offers, which is not everything the app serves: a page
  // about one thing is reached from the card that says which one, and a
  // lookup table by its address.
  const offer = offered(app ?? { tables: [] });
  // Something nobody serves is said so, rather than quietly showing something
  // else: a bookmark that has gone stale should say it has.
  const missing = app !== null && target !== null && !isServed(app, target);

  const heading =
    app && target && target.kind === "view"
      ? (app.views ?? []).find((v) => v.view === target.name)?.title
      : app && target && target.kind === "table"
        ? app.tables.find((t) => t.table === target.name)?.title
        : undefined;
  // A table the top bar does not offer is headed with its title, since with
  // nothing lit in the top bar nothing else says which page this is. A view
  // heads its own page either way.
  const unlisted =
    target?.kind === "table" &&
    !offer.some((o) => o.kind === "table" && o.name === target.name);

  useEffect(() => {
    if (!app) return;
    document.title = heading ? `${app.name} · ${heading}` : app.name;
  }, [app, heading]);

  /** Leave a table only once what was typed in it is written, whether through
   *  the switcher or a row's link. See `leave` for what is waited for and what
   *  is not. An undoable action held back is sent and waited for the same way,
   *  since this page is what can show a refusal of it. A link to another
   *  program, such as a workbook's, goes the same way though the page stays,
   *  so the program opens the files as written. */
  const go = async (event: React.MouseEvent<HTMLAnchorElement>, href: string) => {
    if (!isPageClick(event)) return;
    event.preventDefault();
    if (!(await pendingActions.flush())) return;
    if (await leave(pending.current)) window.location.assign(href);
  };

  return (
    <div className="flex h-[100dvh] flex-col overflow-hidden">
      <header className="flex-none border-b border-border bg-page">
        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-2 px-3 py-2 sm:px-5">
          <h1 className="font-mono text-lg tracking-tight sm:text-xl">
            {app?.name ?? "Table Editor"}
          </h1>
          {app?.subtitle && (
            <span className="text-sm text-muted">{app.subtitle}</span>
          )}
          <div className="ml-auto flex min-w-0 max-w-full flex-wrap items-center justify-end gap-x-3 gap-y-2">
            {offer.length > 0 && (
              <nav
                aria-label="Views and tables"
                className="-mx-1 flex max-w-full items-center gap-1 overflow-x-auto px-1"
              >
                {offer.map((o) => (
                  <Switch
                    key={`${o.kind}-${o.name}`}
                    href={
                      o.kind === "link"
                        ? o.url
                        : o.kind === "view"
                          ? viewHref(o.name, {})
                          : tableHref(o.name)
                    }
                    title={o.title}
                    active={target?.kind === o.kind && target.name === o.name}
                    go={go}
                  />
                ))}
              </nav>
            )}
            <ThemeMenu />
          </div>
        </div>
      </header>

      <main className="flex min-h-0 flex-1 flex-col px-3 py-3 sm:px-5 sm:py-4">
        {error !== null ? (
          <Banner message={error} />
        ) : !app ? (
          <p className="text-sm text-muted">Loading…</p>
        ) : missing && target && target.kind !== "none" ? (
          <Banner
            message={`${app.name} serves no ${target.kind} called “${target.name}”. It serves ${[
              ...(app.views ?? []).map((v) => `${v.view} (view)`),
              ...app.tables.map((t) => t.table),
            ].join(", ")}.`}
          />
        ) : target?.kind === "view" ? (
          <ViewPage
            key={target.name}
            view={target.name}
            args={target.args}
            views={app.views ?? []}
            tables={app.tables}
            onAsk={ask}
          />
        ) : tableWaits ? (
          <p className="text-sm text-muted">Saving…</p>
        ) : target?.kind === "table" ? (
          <>
            {unlisted && heading && (
              <h2 className="mb-3 flex-none break-words text-xl">{heading}</h2>
            )}
            <TableEditor
              key={target.name}
              table={target.name}
              args={target.args}
              onAsk={ask}
              onRestore={restore}
              views={app.views ?? []}
              pending={pending}
              go={go}
            />
          </>
        ) : (
          <Banner message={`${app.name} serves nothing.`} />
        )}
      </main>

      <UndoToasts />
      <NoteLayer />
    </div>
  );
}

function Switch({
  href,
  title,
  active,
  go,
}: {
  href: string;
  title: string;
  active: boolean;
  go: (event: React.MouseEvent<HTMLAnchorElement>, href: string) => void;
}) {
  return (
    <a
      href={href}
      onClick={(e) => void go(e, href)}
      aria-current={active ? "page" : undefined}
      className={
        "flex h-8 items-center whitespace-nowrap rounded px-2 text-sm no-underline transition " +
        (active
          ? "bg-accent/10 font-medium text-accent"
          : "text-muted hover:bg-raised hover:text-ink")
      }
    >
      {title}
    </a>
  );
}

function Banner({ message }: { message: string }) {
  return (
    <div className="flex-none rounded-lg border border-bad/40 bg-bad/10 p-4 sm:p-6">
      <p className="text-sm text-bad">{message}</p>
    </div>
  );
}
