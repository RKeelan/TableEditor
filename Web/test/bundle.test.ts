import { describe, expect, test } from "bun:test";

// The page is served over loopback to a repository's private tables. It must
// therefore ask nothing of the network: no fonts, no analytics, no CDN, and
// nothing that would tell a third party a table was opened. This reads what
// `bun run build` wrote, so a bundle built with such a reference in it fails
// here rather than in someone's browser.
//
// The page is not in the repository. It is a build artefact: the crate embeds
// whatever is there, a release publishes it inside the crate, and a checkout
// that has never run the build has no page at all. So the build runs first,
// and a missing page is one clear failure rather than a file that will not
// load.
const file = Bun.file(new URL("../../assets/index.html", import.meta.url));
const built = await file.exists();
const bundle = built ? await file.text() : "";

/** URLs a self-contained page may name, none of which it fetches: XML
 *  namespaces, which are identifiers; the address React prints in a crash; and
 *  the licence banner a dependency asks to be kept, which sits in a comment. */
const ALLOWED = [
  "http://www.w3.org/2000/svg",
  "http://www.w3.org/1999/xhtml",
  "http://www.w3.org/1998/Math/MathML",
  "http://www.w3.org/XML/1998/namespace",
  "http://www.w3.org/1999/xlink",
  "https://react.dev/errors/",
  "https://tailwindcss.com",
];

describe("the built bundle", () => {
  test("has been built", () => {
    if (!built) {
      throw new Error(
        "assets/index.html is missing. Run `bun run build` in Web/, or ./Deploy.ps1 from the repository root, and try again.",
      );
    }
  });
});

describe.skipIf(!built)("the built bundle", () => {
  test("is the built editor and not the page the dev server serves", () => {
    expect(bundle.startsWith("<!doctype html>")).toBe(true);
    expect(bundle).toContain('<div id="root">');
    expect(bundle).not.toContain('src="/src/main.tsx"');
    expect(bundle.length).toBeGreaterThan(50_000);
  });

  test("carries the title and the place the server writes the app into", () => {
    // The server replaces the title with the app's name, and the marker with
    // the links to the app's icon, when it starts.
    expect(bundle).toContain("<title>Table Editor</title>");
    expect(bundle).toContain("<!-- table-editor:head -->");
  });

  test("keeps the colours of a cell's resting well", () => {
    // The build lowers each color-mix into a fallback and an @supports block,
    // and has kept only the first of two in one rule, leaving the border at
    // its fallback of solid ink.
    expect(bundle).toContain("background:color-mix(in srgb,var(--ink)7%,transparent)");
    expect(bundle).toContain("border-color:color-mix(in srgb,var(--ink)9%,transparent)");
  });

  test("carries no carriage return, so every platform builds the same page", () => {
    // Bun copies the markup of index.html through as it finds it, so a source
    // checked out with CRLF puts a carriage return in the page, and the page a
    // release publishes then depends on whose machine built it. The sources
    // are pinned to LF in .gitattributes; this is what notices when they are
    // not.
    expect(bundle.includes("\r")).toBe(false);
  });

  test("asks nothing of the network", () => {
    const urls = bundle.match(/https?:\/\/[^"'`\s)\\*]+/g) ?? [];
    const outside = urls.filter(
      (url) => !ALLOWED.some((allowed) => url.startsWith(allowed)),
    );
    expect(outside).toEqual([]);
  });

  test("loads no font, style, or script from anywhere else", () => {
    expect(bundle).not.toContain("fonts.googleapis.com");
    expect(bundle).not.toContain("fonts.gstatic.com");
    expect(/<link[^>]+href="https?:/i.test(bundle)).toBe(false);
    expect(/<script[^>]+src="https?:/i.test(bundle)).toBe(false);
  });

  test("names no scheme-relative address", () => {
    expect(bundle).not.toMatch(/(?:href|src)=["']\/\//i);
    expect(bundle).not.toMatch(/url\(\s*["']?\/\//i);
  });
});
