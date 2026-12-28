/**
 * Times how long the built page takes to draw a large table and to answer what
 * is done in it, in headless Chrome, and fails where a time is over its limit.
 * docs/developing.md gives the limits and says what each time covers.
 *
 *   bun run build && bun run measure                  every table with limits
 *   bun run measure flat-50000                        any other table, with none
 *   bun run measure --page <file>                     another build of the page
 *   bun run measure --serve [--port <port>] [table…]  serve the tables, and wait
 *
 * It drives Chrome over the DevTools protocol, with a profile of its own that
 * is deleted at the end. CHROME_PATH overrides where it looks for Chrome.
 */

import { existsSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { type Chrome, type Tab, startChrome } from "./chrome";
import { serveTables } from "./measureData";

/** What is timed. */
const TIMED = {
  draw: "first draw",
  key: "keystroke",
  sortedKey: "keystroke, sorted",
  pause: "after a pause",
  scroll: "scroll step",
  jump: "scroll to the end",
  sort: "sort",
  filter: "filter",
} as const;
type Timed = keyof typeof TIMED;
/** Every time taken of each, in milliseconds. The one held to its limit is the
 *  middle one, since any one can be held up by something else on the machine. */
type Times = Record<Timed, number[]>;

/** The longest each may take, in milliseconds. */
const LIMIT: Record<Timed, number> = {
  draw: 1000,
  key: 50,
  sortedKey: 50,
  pause: 200,
  scroll: 100,
  jump: 150,
  sort: 200,
  filter: 200,
};

/** The tables held to those limits, with any limit of a table's own. */
const LIMITS: Record<string, Partial<typeof LIMIT>> = {
  // The longest table that is drawn whole, where a sort moves every row.
  "flat-200": { sort: 400 },
  "flat-1000": {},
  "flat-10000": {},
  "grouped-10000": {},
};

const { values: options, positionals } = parseArgs({
  args: Bun.argv.slice(2),
  options: {
    page: { type: "string", default: join(import.meta.dir, "../../assets/index.html") },
    serve: { type: "boolean", default: false },
    port: { type: "string", default: "0" },
  },
  allowPositionals: true,
});

const tables = positionals.length > 0 ? positionals : Object.keys(LIMITS);
if (!existsSync(options.page)) {
  throw new Error(`${options.page} is missing. Run \`bun run build\` first.`);
}
const server = serveTables(options.page, tables, Number(options.port));

async function measureAll(): Promise<boolean> {
  const chrome = await startChrome();
  let over = false;
  try {
    for (const table of tables) {
      const times = await measure(chrome, table);
      console.log(table);
      for (const key of Object.keys(TIMED) as Timed[]) {
        const taken = [...times[key]].sort((a, b) => a - b);
        const middle = taken[Math.floor((taken.length - 1) / 2)];
        const limit = table in LIMITS ? { ...LIMIT, ...LIMITS[table] }[key] : undefined;
        const slow = limit !== undefined && middle > limit;
        over ||= slow;
        console.log(
          `  ${TIMED[key].padEnd(18)}${(middle === 0 ? "<50" : middle.toFixed(0)).padStart(6)} ms` +
            (limit === undefined ? "" : `, limit ${limit}`) +
            (taken.length > 1 ? `, slowest of ${taken.length} ${taken.at(-1)?.toFixed(0)}` : "") +
            (slow ? "  OVER THE LIMIT" : ""),
        );
      }
    }
  } finally {
    await chrome.close();
  }
  return over;
}

// ── In the page ─────────────────────────────────────────────────────────────

/** Runs before the page's own script: `measure.painted()` settles once the
 *  next frame has been drawn, and `measure.drawn` with when the first rows had
 *  been. `measure.listen()` has `measure.pressed` settle with how long from the
 *  next key pressed until the frame after it has been drawn. */
const HELPERS = `
  window.measure = (() => {
    const painted = () => new Promise((done) => requestAnimationFrame(() => {
      setTimeout(() => done(performance.now()));
    }));
    const listen = () => {
      window.measure.pressed = new Promise((done) => addEventListener("keydown", (event) => {
        void painted().then((at) => done(at - event.timeStamp));
      }, { capture: true, once: true }));
    };
    const drawn = new Promise((done) => {
      new MutationObserver((_, observer) => {
        if (!document.querySelector("tr[data-row]")) return;
        observer.disconnect();
        done(painted());
      }).observe(document, { childList: true, subtree: true });
    });
    const tasks = [];
    new PerformanceObserver((list) => tasks.push(...list.getEntries()))
      .observe({ type: "longtask" });
    return { painted, listen, drawn, tasks };
  })();
`;

/** Time every one of `TIMED` in a table opened in a tab of its own. */
async function measure(chrome: Chrome, table: string): Promise<Times> {
  const tab = await chrome.open(HELPERS);
  await tab.send("Page.navigate", { url: `${server.url}?table=${table}` });
  await tab.until("window.measure && document.readyState === 'complete'");

  const draw = await tab.run<number>(`measure.drawn.then((at) => at - performance
    .getEntriesByType("resource")
    .find((entry) => new URL(entry.name).pathname === "/api/${table}").responseEnd)`);
  // Let what follows the first draw settle.
  await Bun.sleep(1000);

  // Typing at about ten keys a second, which is too fast for a derive to be
  // asked for in between.
  const type = async (letters: string) => {
    await tab.run(`document.querySelector("tr[data-row='3'] input").focus()`);
    const took: number[] = [];
    for (const letter of letters) {
      took.push(await press(tab, letter));
      await Bun.sleep(80);
    }
    return took;
  };
  const key = await type("abcdefghijkl");

  // Then the derive and the save that follow, whose answers hold up the next
  // keystroke for as long as the longest task that takes one in. Chrome reports
  // no task under 50 ms, which counts as none.
  const pause = await tab.run<number>(`(async () => {
    const from = performance.now();
    await new Promise((done) => setTimeout(done, 3000));
    return Math.max(0, ...measure.tasks
      .filter((task) => task.startTime >= from)
      .map((task) => task.duration));
  })()`);

  const scroll: number[] = [];
  for (let step = 0; step < 15; step++) scroll.push(await scrollTo(tab, "pane.scrollTop + 500"));
  const jump = await scrollTo(tab, "pane.scrollHeight");
  await scrollTo(tab, "0");

  const sort: number[] = [];
  for (const heading of ["Name", "Cost", "Kind"]) {
    sort.push(
      await tab.run<number>(`(async () => {
        const from = performance.now();
        document.querySelector("thead button[title='Sort by ${heading}']").click();
        return (await measure.painted()) - from;
      })()`),
    );
  }

  // By kind, which typing a name does not move the row under.
  const sortedKey = await type("mnopqr");

  // The first letter, which reads the text of every cell.
  await tab.run(`document.querySelector("input[type=search]").focus()`);
  const filter = await press(tab, "m");
  await tab.close();

  return { draw: [draw], key, sortedKey, pause: [pause], scroll, jump: [jump], sort, filter: [filter] };
}

/** Press a key and time it from the press until the next frame is drawn. */
async function press(tab: Tab, letter: string): Promise<number> {
  // On its own, and waited for, since a key can overtake what is evaluated.
  await tab.run("measure.listen()");
  await tab.key(letter);
  return tab.run<number>("measure.pressed");
}

/** Scroll the table's pane to where `to` says and time it until the rows
 *  there have been drawn, which they have to be in the next frame. */
async function scrollTo(tab: Tab, to: string): Promise<number> {
  const { took, blank } = await tab.run<{ took: number; blank: boolean }>(`(async () => {
    const pane = document.querySelector(".table-box");
    const from = performance.now();
    pane.scrollTop = ${to};
    const took = (await measure.painted()) - from;
    const box = pane.getBoundingClientRect();
    const blank = [0.25, 0.5, 0.75].some((down) => {
      const at = document.elementFromPoint(box.left + 60, box.top + box.height * down);
      return !at?.closest("tr:not([aria-hidden])");
    });
    return { took, blank };
  })()`);
  if (blank) throw new Error(`no rows were drawn after scrolling to ${to}`);
  return took;
}

if (options.serve) {
  console.log(`Serving ${tables.join(", ")} at ${server.url}`);
} else {
  const over = await measureAll();
  await server.stop(true);
  process.exit(over ? 1 : 0);
}
