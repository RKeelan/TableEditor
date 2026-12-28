import { describe, expect, test } from "bun:test";
import type { AppPayload } from "../src/lib/api";
import type { Column, Row } from "../src/lib/schema";
import {
  type CardGroup,
  type Detail,
  type FormField,
  type ViewPayload,
  type ViewSection,
  actionArgs,
  announce,
  backLink,
  bodyOf,
  controlWidthOfColumn,
  correctedHref,
  formValues,
  frameHref,
  hrefFor,
  isEmptySection,
  sectionRows,
  isQuiet,
  linkHref,
  offered,
  isServed,
  parseTarget,
  resolveTarget,
  rowCardFor,
  isPageClick,
  dockColumns,
  isEstimate,
  noteOf,
  rowTarget,
  savedRowTarget,
  safeHref,
  switcherTables,
  switcherViews,
  tableHref,
  viewCellText,
  viewHref,
} from "../src/lib/view";

const title: Column = {
  field: "title",
  label: "Title",
  type: "string",
  href: "link",
  width_ch: 24,
};
const due: Column = { field: "due", label: "Due", type: "string" };
const days: Column = { field: "days", label: "Days", type: "number" };
const lent: Column = { field: "lent", label: "Lent", type: "boolean" };
const shelf: Column = {
  field: "shelf",
  label: "Shelf",
  type: "computed",
  from: "shelf",
};

describe("reading the address", () => {
  test("names a view and carries its parameters", () => {
    expect(parseTarget("?view=on-loan&branch=cen")).toEqual({
      kind: "view",
      name: "on-loan",
      args: { branch: "cen" },
    });
  });

  test("names a table, or nothing at all", () => {
    expect(parseTarget("?table=books")).toEqual({ kind: "table", name: "books", args: {} });
    expect(parseTarget("")).toEqual({ kind: "none" });
    expect(parseTarget("?")).toEqual({ kind: "none" });
    expect(parseTarget("?view=")).toEqual({ kind: "none" });
  });

  test("carries a table's parameters", () => {
    expect(parseTarget("?table=purchases&year=2025&branch=")).toEqual({
      kind: "table",
      name: "purchases",
      args: { year: "2025", branch: "" },
    });
  });

  test("reads back the address a table asked", () => {
    const args = { year: "2025", branch: "", who: "Ada Ferreira" };
    expect(parseTarget(tableHref("purchases", args))).toEqual({
      kind: "table",
      name: "purchases",
      args,
    });
  });

  test("prefers a view where an address somehow names both", () => {
    expect(parseTarget("?view=on-loan&table=books")).toEqual({
      kind: "view",
      name: "on-loan",
      args: { table: "books" },
    });
  });
});

describe("writing the address", () => {
  test("asks the same question the same way every time", () => {
    expect(viewHref("on-loan", { branch: "cen", sort: "due" })).toBe(
      "?branch=cen&sort=due&view=on-loan",
    );
    expect(viewHref("on-loan", { sort: "due", branch: "cen" })).toBe(
      "?branch=cen&sort=due&view=on-loan",
    );
  });

  test("keeps a parameter that was cleared on purpose", () => {
    // An empty answer is an answer. Dropping the key would read as a question
    // never asked, which is how the default gets back in.
    expect(viewHref("on-loan", { branch: "" })).toBe("?branch=&view=on-loan");
    expect(parseTarget(viewHref("on-loan", { branch: "" }))).toEqual({
      kind: "view",
      name: "on-loan",
      args: { branch: "" },
    });
  });

  test("names the view last, so no parameter can take its place", () => {
    expect(viewHref("on-loan", { view: "shelf" })).toBe("?view=on-loan");
    expect(parseTarget(viewHref("on-loan", { view: "shelf" })).kind).toBe("view");
  });

  test("encodes what it carries", () => {
    // A name holds letters, digits and `- _ . ~` and never needs escaping —
    // the server refuses to serve one that does. What a reader answers is
    // another matter, and is escaped.
    expect(viewHref("on-loan", { who: "Ada Ferreira" })).toBe(
      "?who=Ada+Ferreira&view=on-loan",
    );
    expect(tableHref("books")).toBe("?table=books");
  });

  test("writes a table's parameters after its name, in key order", () => {
    expect(tableHref("purchases", { year: "2025", branch: "cen" })).toBe(
      "?table=purchases&branch=cen&year=2025",
    );
    // A cleared parameter is an answer, and stays in the address.
    expect(tableHref("purchases", { year: "" })).toBe("?table=purchases&year=");
    // Neither word the address names a page by can be displaced.
    expect(tableHref("purchases", { table: "books", view: "on-loan" })).toBe(
      "?table=purchases",
    );
  });

  test("round-trips what a query string would otherwise read as syntax", () => {
    const args = {
      equals: "a=b",
      amp: "a&b",
      plus: "a+b",
      hash: "a#b",
      percent: "a%b",
      accent: "café",
    };
    expect(parseTarget(viewHref("on-loan", args))).toEqual({
      kind: "view",
      name: "on-loan",
      args,
    });
  });
});

describe("links out of a view", () => {
  test("follows http and https and nothing else", () => {
    expect(safeHref("https://example.invalid/moss")).toBe(
      "https://example.invalid/moss",
    );
    expect(safeHref("http://example.invalid/")).toBe("http://example.invalid/");
    expect(safeHref("javascript:alert(1)")).toBeNull();
    expect(safeHref("data:text/html,<script>")).toBeNull();
    expect(safeHref("file:///etc/passwd")).toBeNull();
    expect(safeHref("vbscript:msgbox(1)")).toBeNull();
    expect(safeHref("blob:https://example.invalid/x")).toBeNull();
  });

  test("is not fooled by how the scheme is written", () => {
    // A browser reads the scheme without regard to case, and throws away the
    // whitespace and control characters in front of it, so the rule has to
    // read it the same way rather than matching the text as it arrives.
    expect(safeHref("JaVaScRiPt:alert(1)")).toBeNull();
    expect(safeHref("  javascript:alert(1)")).toBeNull();
    expect(safeHref("\n\tjavascript:alert(1)")).toBeNull();
    expect(safeHref("java\0script:alert(1)")).toBeNull();
    expect(safeHref("HTTPS://example.invalid/moss")).toBe(
      "https://example.invalid/moss",
    );
  });

  test("refuses a link that carries a credential", () => {
    expect(safeHref("https://user:secret@example.invalid/moss")).toBeNull();
    expect(safeHref("https://user@example.invalid/moss")).toBeNull();
    // The host is what a reader is least likely to read, so a link that looks
    // like one host and goes to another is refused with the rest.
    expect(safeHref("https://example.invalid@evil.invalid/")).toBeNull();
  });

  test("does not follow a link that leaves the scheme to the page", () => {
    expect(safeHref("//evil.invalid/x")).toBeNull();
  });

  test("is nothing at all when there is nothing to follow", () => {
    expect(safeHref("")).toBeNull();
    expect(safeHref(undefined)).toBeNull();
    expect(safeHref(42)).toBeNull();
    // A relative link is not followed: it would mean one thing at the root
    // and another behind a reverse proxy.
    expect(safeHref("not a url at all")).toBeNull();
    expect(safeHref("/books/moss")).toBeNull();
  });

  test("comes from the field the column names", () => {
    const row: Row = { title: "Moss", link: "https://example.invalid/moss" };
    expect(hrefFor(title, row)).toBe("https://example.invalid/moss");
    expect(hrefFor(due, row)).toBeNull();
    expect(hrefFor(title, { title: "Moss" })).toBeNull();
    expect(hrefFor(title, { title: "Moss", link: "javascript:alert(1)" })).toBeNull();
  });
});

describe("a view's cells", () => {
  test("read their own field, whatever the column type", () => {
    expect(viewCellText(due, { due: "2026-09-30" })).toBe("2026-09-30");
    expect(viewCellText(days, { days: 12 })).toBe("12");
    expect(viewCellText(lent, { lent: true })).toBe("Yes");
    expect(viewCellText(due, {})).toBe("");
  });

  test("let a computed column read the key it names out of the same row", () => {
    // A view has no separate derivation: the server put the value in the row.
    expect(viewCellText(shelf, { shelf: "QK 534 Ferreira" })).toBe(
      "QK 534 Ferreira",
    );
  });

  test("are as wide as the column asks, or as wide as they need", () => {
    // Text alone: a view's cell has no input around it to make room for.
    expect(controlWidthOfColumn(title)).toBe("24ch");
    expect(controlWidthOfColumn(due)).toBeUndefined();
    expect(
      controlWidthOfColumn({ ...due, type: "select", width_ch: 8 }),
    ).toBe("8ch");
  });

  test("read a number as its column's format says, a computed one included", () => {
    const counted: Column = { ...days, format: { decimals: 0, unit: "days" } };
    expect(viewCellText(counted, { days: 12 })).toBe("12 days");
    const share: Column = {
      field: "share",
      label: "Share",
      type: "computed",
      from: "share",
      format: { decimals: 1, percent: true },
    };
    expect(viewCellText(share, { share: 0.4521 })).toBe("45.2%");
  });

  test("make room for a unit beside the characters a column asks for", () => {
    const counted: Column = { ...days, width_ch: 4, format: { decimals: 0, unit: "days" } };
    expect(controlWidthOfColumn(counted)).toBe("9ch");
    expect(controlWidthOfColumn({ ...days, width_ch: 4 })).toBe("4ch");
  });
});

describe("a row as a card at a narrow width", () => {
  test("is a title from the first column and a line for each of the rest", () => {
    const row: Row = {
      title: "A Field Guide to Moss",
      link: "https://example.invalid/moss",
      due: "2026-09-30",
      days: 12,
    };
    expect(rowCardFor([title, due, days], row)).toEqual({
      title: "A Field Guide to Moss",
      href: "https://example.invalid/moss",
      lines: [
        { field: "due", label: "Due", text: "2026-09-30" },
        { field: "days", label: "Days", text: "12" },
      ],
    });
  });

  test("leaves out a line with nothing in it", () => {
    const card = rowCardFor([title, due, days], { title: "Moss", days: 3 });
    expect(card.lines).toEqual([{ field: "days", label: "Days", text: "3" }]);
    expect(card.href).toBeNull();
  });

  test("carries the tone of a figure below zero where its format names one", () => {
    const balance: Column = {
      field: "balance",
      label: "Balance",
      type: "number",
      format: { decimals: 2, negative: "bad" },
    };
    const card = rowCardFor([title, balance], { title: "Moss", balance: -3 });
    expect(card.lines).toEqual([{ field: "balance", label: "Balance", text: "−3.00", tone: "bad" }]);
    const owed = rowCardFor([title, balance], { title: "Moss", balance: 3 });
    expect(owed.lines).toEqual([{ field: "balance", label: "Balance", text: "3.00" }]);
  });

  test("copes with a section that names no columns", () => {
    expect(rowCardFor([], { title: "Moss" })).toEqual({
      title: "",
      href: null,
      lines: [],
    });
  });
});

describe("an empty section", () => {
  test("is recognised, so the page can say so rather than show nothing", () => {
    const empty: ViewSection = { heading: "Out", columns: [title], rows: [] };
    expect(isEmptySection(empty)).toBe(true);
    expect(isEmptySection({ ...empty, rows: [{ title: "Moss" }] })).toBe(false);
  });
});

describe("a summary's rows of sections", () => {
  test("are one row where none begins another", () => {
    expect(sectionRows(["a", "b"])).toEqual([["a", "b"]]);
    expect(sectionRows([])).toEqual([]);
  });

  test("begin at each section named", () => {
    expect(sectionRows(["a", "b", "c", "d"], [2, 3])).toEqual([["a", "b"], ["c"], ["d"]]);
  });

  test("ignore a start that would leave a row empty", () => {
    expect(sectionRows(["a", "b", "c"], [0, 2, 2, 1, 3])).toEqual([["a", "b"], ["c"]]);
  });
});

describe("correcting the address", () => {
  const page = (args: Record<string, string>): ViewPayload => ({
    view: "on-loan",
    title: "On loan",
    params: [
      { key: "genre", label: "Genre", type: "select" },
      { key: "subgenre", label: "Subgenre", type: "select" },
    ],
    args,
    sections: [],
  });

  test("writes in what the view settled on, keeping the order", () => {
    expect(
      correctedHref("?genre=Reference&subgenre=Anthologies&view=on-loan", {
        ...page({ genre: "Reference", subgenre: "" }),
      }),
    ).toBe("?genre=Reference&subgenre=&view=on-loan");
  });

  test("says nothing where the address and the page agree", () => {
    expect(
      correctedHref(
        "?genre=Reference&view=on-loan",
        page({ genre: "Reference", subgenre: "" }),
      ),
    ).toBeNull();
  });

  test("corrects a table's address by the same rule", () => {
    const table = {
      params: [{ key: "year", label: "Year", type: "select" as const }],
      args: { year: "2026" },
    };
    expect(correctedHref("?table=purchases&year=1999", table)).toBe(
      "?table=purchases&year=2026",
    );
    expect(correctedHref("?table=purchases", table)).toBeNull();
    // A table with no parameters answers with none, and corrects nothing.
    expect(correctedHref("?table=books&year=1999", {})).toBeNull();
  });

  test("leaves a question the address never asked to the view", () => {
    // A bare address is answered entirely by defaults, and filling it in
    // would write out every question the page can ask.
    expect(correctedHref("", page({ genre: "Fiction", subgenre: "" }))).toBeNull();
  });
});

const bare: ViewPayload = {
  view: "on-loan",
  title: "On loan",
  params: [],
  args: {},
  sections: [],
};

const group = (heading: string, n: number): CardGroup => ({
  heading,
  cards: Array.from({ length: n }, (_, i) => ({ title: `Book ${i}` })),
});

describe("which body a page arrived with", () => {
  test("is the detail, the cards, or the rows, in that order", () => {
    const detail: Detail = { title: "Central", sections: [] };
    expect(bodyOf(bare)).toBe("rows");
    expect(bodyOf({ ...bare, groups: [group("Open", 2)] })).toBe("cards");
    expect(bodyOf({ ...bare, detail })).toBe("detail");
    // The server refuses a page that is two, so the order only decides what a
    // page built by something else would show.
    expect(bodyOf({ ...bare, detail, groups: [group("Open", 2)] })).toBe(
      "detail",
    );
  });
});

describe("a link to another view", () => {
  test("is that view's address, asked the question it carries", () => {
    expect(linkHref({ view: "branch", args: { branch: "cen" } })).toBe(
      "?branch=cen&view=branch",
    );
    expect(linkHref({ view: "branches" })).toBe("?view=branches");
  });
});

describe("a row's link into a view", () => {
  const story = { view: "story", args: { codename: "codename" } };
  const href = (row: Row) => rowTarget(story, "stories", row)?.href ?? null;

  test("asks the view about the row, and names the table it came from", () => {
    expect(rowTarget(story, "stories", { codename: "Moss" })).toEqual({
      href: "?codename=Moss&table=stories&view=story",
      name: "Moss",
    });
  });

  test("is named by the values it carries", () => {
    const loan = { view: "loan", args: { branch: "branch", title: "title" } };
    expect(
      rowTarget(loan, "books", { branch: "cen", title: "Nine Doors" })?.name,
    ).toBe("cen, Nine Doors");
  });

  test("survives the journey into the address and back", () => {
    for (const codename of [
      "A & B",
      "C++",
      "#1",
      "MG 0.1",
      "Café à la mode",
      "?view=other&table=x",
      "  padded  ",
    ]) {
      expect(parseTarget(href({ codename })!)).toEqual({
        kind: "view",
        name: "story",
        args: { codename, table: "stories" },
      });
    }
  });

  test("escapes what an address would otherwise read as its own", () => {
    expect(href({ codename: "A & B" })).toBe(
      "?codename=A+%26+B&table=stories&view=story",
    );
    expect(href({ codename: "C++" })).toBe(
      "?codename=C%2B%2B&table=stories&view=story",
    );
    expect(href({ codename: "#1" })).toBe(
      "?codename=%231&table=stories&view=story",
    );
    expect(href({ codename: "MG 0.1" })).toBe(
      "?codename=MG+0.1&table=stories&view=story",
    );
    expect(href({ codename: "é" })).toBe(
      "?codename=%C3%A9&table=stories&view=story",
    );
  });

  test("takes numbers and booleans as they print", () => {
    const link = { view: "loan", args: { year: "year", lent: "lent" } };
    expect(rowTarget(link, "books", { year: 1994, lent: false })?.href).toBe(
      "?lent=false&table=books&year=1994&view=loan",
    );
  });

  test("is not there for a row nobody has named yet", () => {
    expect(href({})).toBeNull();
    expect(href({ codename: "" })).toBeNull();
    expect(href({ codename: "   " })).toBeNull();
    expect(href({ codename: null })).toBeNull();
  });

  test("is not there where any one of its fields is empty", () => {
    const link = { view: "loan", args: { branch: "branch", title: "title" } };
    expect(rowTarget(link, "books", { branch: "cen", title: "" })).toBeNull();
  });

  test("is not there for a value with no one way to be written", () => {
    expect(href({ codename: { a: 1 } })).toBeNull();
    expect(href({ codename: ["Moss"] })).toBeNull();
  });
});

describe("a row's link before its edits are written", () => {
  const story = { view: "story", args: { codename: "codename" } };

  test("is there where the file holds what it asks for", () => {
    expect(
      savedRowTarget(
        story,
        "stories",
        { codename: "Moss", genre: "SF" },
        { codename: "Moss", genre: "Fantasy" },
      )?.href,
    ).toBe("?codename=Moss&table=stories&view=story");
  });

  test("is not there while the field it reads is unwritten", () => {
    expect(
      savedRowTarget(story, "stories", { codename: "Lichen" }, { codename: "Moss" }),
    ).toBeNull();
  });

  test("is not there for a row never written", () => {
    expect(
      savedRowTarget(story, "stories", { codename: "Moss" }, undefined),
    ).toBeNull();
  });

  test("is not there where the file holds a row nobody had named", () => {
    expect(
      savedRowTarget(story, "stories", { codename: "Moss" }, { codename: "" }),
    ).toBeNull();
  });
});

describe("which clicks the page answers", () => {
  const plain = {
    button: 0,
    metaKey: false,
    ctrlKey: false,
    shiftKey: false,
    altKey: false,
  };

  test("a plain click with the main button", () => {
    expect(isPageClick(plain)).toBe(true);
  });

  test("none with a modifier held, or with another button", () => {
    expect(isPageClick({ ...plain, metaKey: true })).toBe(false);
    expect(isPageClick({ ...plain, ctrlKey: true })).toBe(false);
    expect(isPageClick({ ...plain, shiftKey: true })).toBe(false);
    expect(isPageClick({ ...plain, altKey: true })).toBe(false);
    expect(isPageClick({ ...plain, button: 1 })).toBe(false);
    expect(isPageClick({ ...plain, button: 2 })).toBe(false);
  });
});

describe("the way back from a detail page", () => {
  const tables = [{ table: "stories", title: "Stories" }];
  const views = [{ view: "dashboard", title: "Dashboard" }];

  test("goes to the table the page was reached from", () => {
    expect(
      backLink({ view: "dashboard" }, { codename: "Moss", table: "stories" }, tables, views),
    ).toEqual({ href: "?table=stories", title: "Stories" });
  });

  test("goes to the table even where the page names no way back", () => {
    expect(backLink(undefined, { table: "stories" }, tables, views)).toEqual({
      href: "?table=stories",
      title: "Stories",
    });
  });

  test("goes to the view the page names where no table is named", () => {
    expect(backLink({ view: "dashboard" }, { codename: "Moss" }, tables, views)).toEqual({
      href: "?view=dashboard",
      title: "Dashboard",
    });
  });

  test("ignores a table the app does not serve", () => {
    expect(
      backLink({ view: "dashboard" }, { table: "gone" }, tables, views),
    ).toEqual({ href: "?view=dashboard", title: "Dashboard" });
    expect(backLink(undefined, { table: "gone" }, tables, views)).toBeNull();
  });

  test("is called Back where the app does not name the view", () => {
    expect(backLink({ view: "elsewhere" }, {}, tables, views)?.title).toBe("Back");
  });
});

describe("a card that reads quieter", () => {
  test("is one whose every status is neutral", () => {
    expect(isQuiet([{ word: "Shut", tone: "neutral" }])).toBe(true);
    expect(
      isQuiet([
        { word: "Shut", tone: "neutral" },
        { word: "Open", tone: "good" },
      ]),
    ).toBe(false);
    // Saying nothing about how a thing stands is not saying it stands quietly.
    expect(isQuiet([])).toBe(false);
    expect(isQuiet(undefined)).toBe(false);
  });
});

describe("a form before anything is typed", () => {
  const fields: FormField[] = [
    { key: "borrower", label: "Borrower", type: "text" },
    { key: "days", label: "Days", type: "number", default: "21" },
    { key: "from", label: "From", type: "date" },
    {
      key: "condition",
      label: "Condition",
      type: "one-of",
      options: [{ value: "As new" }, { value: "Worn" }],
    },
  ];

  test("carries every field, with its default or an empty answer", () => {
    // A one-of with no default starts on its first option: a segmented control
    // has no way to show none chosen.
    expect(formValues(fields)).toEqual({
      borrower: "",
      days: "21",
      from: "",
      condition: "As new",
    });
    expect(formValues([])).toEqual({});
  });

  test("is asked with the page's question and the row's own answer", () => {
    expect(actionArgs({ branch: "cen" }, { title: "Moss" })).toEqual({
      branch: "cen",
      title: "Moss",
    });
    expect(actionArgs({ branch: "cen" }, undefined)).toEqual({ branch: "cen" });
    // The form was built for one row, so where both name a key it is the more
    // particular answer.
    expect(actionArgs({ title: "Nine Doors" }, { title: "Moss" })).toEqual({
      title: "Moss",
    });
  });
});

describe("what the page says when it cannot be seen", () => {
  const page = (sections: ViewSection[]): ViewPayload => ({
    ...bare,
    sections,
  });
  const section = (heading: string, n: number): ViewSection => ({
    heading,
    columns: [title],
    rows: Array.from({ length: n }, (_, i) => ({ title: `Book ${i}` })),
  });

  test("counts the rows of each section by name", () => {
    expect(announce(page([section("Out", 3), section("Overdue", 1)]))).toBe(
      "On loan: Out, 3 rows; Overdue, 1 row.",
    );
  });

  test("counts a section that has no name, and says when there is nothing", () => {
    expect(announce(page([{ columns: [title], rows: [] }]))).toBe(
      "On loan: 0 rows.",
    );
    expect(announce(page([]))).toBe("On loan: nothing to show.");
  });

  test("counts the cards of a page that has nothing else", () => {
    expect(announce({ ...bare, cards: [{ title: "Spent" }] })).toBe(
      "On loan: 1 card.",
    );
    // Beside sections the cards sum them up, and the rows are the answer.
    expect(
      announce({ ...page([section("Out", 2)]), cards: [{ title: "Spent" }] }),
    ).toBe("On loan: Out, 2 rows.");
  });

  test("counts the cards of each group by name", () => {
    expect(
      announce({ ...bare, groups: [group("Open", 2), group("Shut", 1)] }),
    ).toBe("On loan: Open, 2 cards; Shut, 1 card.");
  });

  test("names the thing a page about one thing is about", () => {
    expect(
      announce({ ...bare, detail: { title: "Central", sections: [] } }),
    ).toBe("On loan: Central.");
  });
});

describe("what a bare address opens", () => {
  const withFront = (front?: AppPayload["front"]): AppPayload => ({
    name: "Library",
    views: [{ view: "on-loan", title: "On loan" }],
    tables: [
      { table: "books", title: "Books" },
      { table: "genres", title: "Genres" },
    ],
    front,
  });

  test("is the view the app puts in front", () => {
    expect(resolveTarget(withFront({ view: "on-loan" }), { kind: "none" })).toEqual({
      kind: "view",
      name: "on-loan",
      args: {},
    });
  });

  test("is the table the app puts in front", () => {
    expect(resolveTarget(withFront({ table: "genres" }), { kind: "none" })).toEqual({
      kind: "table",
      name: "genres",
      args: {},
    });
  });

  test("is the first table when the app says nothing", () => {
    expect(resolveTarget(withFront(), { kind: "none" })).toEqual({
      kind: "table",
      name: "books",
      args: {},
    });
  });

  test("is whatever the address asked for, when it asked", () => {
    const asked = { kind: "table", name: "genres", args: {} } as const;
    expect(resolveTarget(withFront({ view: "on-loan" }), asked)).toEqual(asked);
  });

  test("is nothing at all for an app that serves nothing", () => {
    const bare: AppPayload = { name: "Bare", tables: [] };
    expect(resolveTarget(bare, { kind: "none" })).toEqual({ kind: "none" });
  });
});

describe("what the top bar offers", () => {
  test("is every view but those that asked to be left out", () => {
    const views = [
      { view: "all-branches", title: "All branches" },
      { view: "branch", title: "Branch", in_switcher: false },
      { view: "on-loan", title: "On loan", in_switcher: true },
    ];
    expect(switcherViews(views).map((v) => v.view)).toEqual([
      "all-branches",
      "on-loan",
    ]);
    expect(switcherViews([])).toEqual([]);
  });

  test("leaves a view that is not offered served all the same", () => {
    // The app payload still names it, so the address reaches it, the shell
    // titles it, and a breadcrumb back to it reads as its heading.
    const app: AppPayload = {
      name: "Library",
      views: [{ view: "branch", title: "Branch", in_switcher: false }],
      tables: [],
    };
    expect(isServed(app, { kind: "view", name: "branch", args: {} })).toBe(true);
    expect(switcherViews(app.views ?? [])).toEqual([]);
  });

  test("is every table but those that asked to be left out", () => {
    const tables = [
      { table: "books", title: "Books" },
      { table: "genres", title: "Genres", in_switcher: false },
      { table: "branches", title: "Branches", in_switcher: true },
    ];
    expect(switcherTables(tables).map((t) => t.table)).toEqual([
      "books",
      "branches",
    ]);
    expect(switcherTables([])).toEqual([]);
  });

  test("leaves a table that is not offered served all the same", () => {
    const app: AppPayload = {
      name: "Library",
      tables: [{ table: "genres", title: "Genres", in_switcher: false }],
    };
    expect(isServed(app, { kind: "table", name: "genres", args: {} })).toBe(true);
    expect(switcherTables(app.tables)).toEqual([]);
  });

  test("is the views and then the tables, each as the switcher lists them", () => {
    const app: AppPayload = {
      name: "Library",
      views: [
        { view: "all-branches", title: "All branches" },
        { view: "branch", title: "Branch", in_switcher: false },
      ],
      tables: [
        { table: "books", title: "Books" },
        { table: "genres", title: "Genres", in_switcher: false },
      ],
    };
    expect(offered(app)).toEqual([
      { kind: "view", name: "all-branches", title: "All branches" },
      { kind: "table", name: "books", title: "Books" },
    ]);
  });

  test("is the app's own order where it names one", () => {
    const app: AppPayload = {
      name: "Library",
      views: [{ view: "retirement", title: "Retirement" }],
      tables: [
        { table: "assets", title: "Assets" },
        { table: "accounts", title: "Accounts", in_switcher: false },
      ],
      switcher: ["assets", "retirement"],
      front: { table: "assets" },
    };
    expect(offered(app)).toEqual([
      { kind: "table", name: "assets", title: "Assets" },
      { kind: "view", name: "retirement", title: "Retirement" },
    ]);
  });

  test("puts tables and views wherever the app's order puts them", () => {
    const app: AppPayload = {
      name: "Library",
      views: [
        { view: "all-branches", title: "All branches" },
        { view: "on-loan", title: "On loan" },
      ],
      tables: [
        { table: "books", title: "Books" },
        { table: "branches", title: "Branches" },
      ],
      switcher: ["all-branches", "branches", "on-loan", "books"],
    };
    expect(offered(app).map((o) => `${o.kind}:${o.name}`)).toEqual([
      "view:all-branches",
      "table:branches",
      "view:on-loan",
      "table:books",
    ]);
  });

  test("puts the links after the tables", () => {
    const app: AppPayload = {
      name: "Library",
      views: [{ view: "on-loan", title: "On loan" }],
      tables: [{ table: "books", title: "Books" }],
      links: [
        { link: "catalogue", title: "Catalogue", url: "https://example.com/" },
      ],
    };
    expect(offered(app)).toEqual([
      { kind: "view", name: "on-loan", title: "On loan" },
      { kind: "table", name: "books", title: "Books" },
      {
        kind: "link",
        name: "catalogue",
        title: "Catalogue",
        url: "https://example.com/",
      },
    ]);
  });

  test("puts the frames between the tables and the links", () => {
    const app: AppPayload = {
      name: "Library",
      tables: [{ table: "books", title: "Books" }],
      frames: [{ frame: "map", title: "Map" }],
      links: [
        { link: "catalogue", title: "Catalogue", url: "https://example.com/" },
      ],
    };
    const names = (from: AppPayload) =>
      offered(from).map((o) => `${o.kind}:${o.name}`);
    expect(names(app)).toEqual(["table:books", "frame:map", "link:catalogue"]);
    expect(names({ ...app, switcher: ["map", "catalogue", "books"] })).toEqual([
      "frame:map",
      "link:catalogue",
      "table:books",
    ]);
  });

  test("puts links wherever the app's order puts them", () => {
    const app: AppPayload = {
      name: "Library",
      views: [{ view: "retirement", title: "Retirement" }],
      tables: [
        { table: "budget", title: "Budget" },
        { table: "assets", title: "Assets" },
      ],
      links: [
        {
          link: "accounts",
          title: "Accounts",
          url: "ms-excel:ofe|u|https://example.com/Accounts.xlsx",
        },
        {
          link: "ledgers",
          title: "Ledgers",
          url: "ms-excel:ofe|u|https://example.com/Ledgers.xlsx",
        },
      ],
      switcher: ["budget", "accounts", "ledgers", "assets", "retirement"],
    };
    expect(offered(app).map((o) => `${o.kind}:${o.name}`)).toEqual([
      "table:budget",
      "link:accounts",
      "link:ledgers",
      "table:assets",
      "view:retirement",
    ]);
    expect(offered(app)[1]).toEqual({
      kind: "link",
      name: "accounts",
      title: "Accounts",
      url: "ms-excel:ofe|u|https://example.com/Accounts.xlsx",
    });
  });

  test("skips a name in the app's order that it serves nothing under", () => {
    const app: AppPayload = {
      name: "Library",
      views: [{ view: "on-loan", title: "On loan" }],
      tables: [{ table: "books", title: "Books" }],
      switcher: ["books", "nowhere", "on-loan"],
    };
    expect(offered(app).map((o) => o.name)).toEqual(["books", "on-loan"]);
  });

  test("is nothing for an app that lists nothing", () => {
    const hidden: AppPayload = {
      name: "Library",
      tables: [
        { table: "assets", title: "Assets", in_switcher: false },
        { table: "accounts", title: "Accounts", in_switcher: false },
      ],
      front: { table: "assets" },
    };
    expect(offered(hidden)).toEqual([]);
    expect(offered({ tables: [] })).toEqual([]);
    expect(offered({ tables: [], switcher: [] })).toEqual([]);
    // The front page is served though nothing offers it.
    expect(resolveTarget(hidden, { kind: "none" })).toEqual({
      kind: "table",
      name: "assets",
      args: {},
    });
  });
});

describe("whether the app serves what was asked for", () => {
  const app: AppPayload = {
    name: "Library",
    views: [{ view: "on-loan", title: "On loan" }],
    tables: [{ table: "books", title: "Books" }],
    frames: [{ frame: "map", title: "Map" }],
  };

  test("says so for a frame it has, and not for one it has not", () => {
    expect(isServed(app, parseTarget(frameHref("map")))).toBe(true);
    expect(isServed(app, { kind: "frame", name: "books" })).toBe(false);
    expect(isServed({ name: "Bare", tables: [] }, { kind: "frame", name: "map" })).toBe(false);
  });

  test("says so for a view and a table it has", () => {
    expect(isServed(app, { kind: "view", name: "on-loan", args: {} })).toBe(true);
    expect(isServed(app, { kind: "table", name: "books", args: {} })).toBe(true);
  });

  test("says so for one it has not, whichever kind was asked for", () => {
    expect(isServed(app, { kind: "view", name: "books", args: {} })).toBe(false);
    expect(isServed(app, { kind: "table", name: "on-loan", args: {} })).toBe(false);
    expect(isServed({ name: "Bare", tables: [] }, { kind: "view", name: "x", args: {} })).toBe(
      false,
    );
  });
});

describe("a note on a section's cell", () => {
  const noted: ViewSection = { notes_in: "notes", columns: [title], rows: [] };

  test("is the text the row's notes hold under the column's field", () => {
    const row: Row = { title: "Moss", notes: { title: "Two copies.\nOne torn." } };
    expect(noteOf(noted, row, "title")).toBe("Two copies.\nOne torn.");
    expect(noteOf(noted, row, "due")).toBeNull();
  });

  test("is nothing where the section keeps no notes", () => {
    const row: Row = { title: "Moss", notes: { title: "Two copies." } };
    expect(noteOf({ columns: [title], rows: [] }, row, "title")).toBeNull();
  });

  test("is nothing where the notes are not an object of text", () => {
    for (const notes of [null, "Two copies.", ["Two copies."], 3]) {
      expect(noteOf(noted, { notes }, "title")).toBeNull();
    }
    for (const text of [3, true, null, "", "  "]) {
      expect(noteOf(noted, { notes: { title: text } }, "title")).toBeNull();
    }
  });
});

describe("an estimate row", () => {
  const forecast: ViewSection = { estimate_by: "forecast", columns: [title], rows: [] };

  test("is one holding true in the section's estimate_by field", () => {
    expect(isEstimate(forecast, { forecast: true })).toBe(true);
    for (const value of [false, "true", 1, null, undefined]) {
      expect(isEstimate(forecast, { forecast: value })).toBe(false);
    }
  });

  test("is never one in a section that names no field", () => {
    expect(isEstimate({ columns: [title], rows: [] }, { forecast: true })).toBe(false);
  });
});

describe("docked cards on a narrow screen", () => {
  test("sit as many to a row as fit, up to four", () => {
    // Four cards of 80 with gaps of 6 need 338.
    expect(dockColumns(4, 338, 80, 6)).toBe(4);
    expect(dockColumns(4, 337, 80, 6)).toBe(3);
    expect(dockColumns(4, 200, 80, 6)).toBe(2);
    expect(dockColumns(7, 2000, 80, 6)).toBe(4);
  });

  test("sit no more to a row than there are, and never fewer than one", () => {
    expect(dockColumns(2, 2000, 80, 6)).toBe(2);
    expect(dockColumns(1, 2000, 80, 6)).toBe(1);
    expect(dockColumns(0, 2000, 80, 6)).toBe(1);
    expect(dockColumns(4, 50, 80, 6)).toBe(1);
  });
});
