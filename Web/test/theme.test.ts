import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
  THEME_CHOICES,
  THEME_KEY,
  applyTheme,
  storedTheme,
  themeLabel,
} from "../src/lib/theme";

describe("the theme menu", () => {
  test("offers the system's choice, light and dark, each titled and saying what pressing it does", () => {
    expect(THEME_CHOICES).toEqual([
      { value: "system", title: "System", label: "Use the system theme" },
      { value: "light", title: "Light", label: "Use the light theme" },
      { value: "dark", title: "Dark", label: "Use the dark theme" },
    ]);
  });

  test("names its button by the choice in force", () => {
    expect(themeLabel("system")).toBe("Theme: system");
    expect(themeLabel("light")).toBe("Theme: light");
    expect(themeLabel("dark")).toBe("Theme: dark");
  });
});

describe("the stored theme", () => {
  const globals = globalThis as { window?: unknown; document?: unknown };
  const real = { window: globals.window, document: globals.document };
  let stored: Map<string, string>;
  let attributes: Map<string, string>;

  beforeEach(() => {
    stored = new Map();
    attributes = new Map();
    globals.window = {
      localStorage: {
        getItem: (key: string) => stored.get(key) ?? null,
        setItem: (key: string, value: string) => stored.set(key, value),
        removeItem: (key: string) => stored.delete(key),
      },
    };
    globals.document = {
      documentElement: {
        setAttribute: (name: string, value: string) => attributes.set(name, value),
        removeAttribute: (name: string) => attributes.delete(name),
      },
    };
  });

  afterEach(() => {
    globals.window = real.window;
    globals.document = real.document;
  });

  test("is read by the page before the first paint under the same key", async () => {
    const page = await Bun.file(new URL("../index.html", import.meta.url)).text();
    expect(page).toContain(`localStorage.getItem("${THEME_KEY}")`);
  });

  test("is the system's where nothing, or nothing the page offers, is stored", () => {
    expect(storedTheme()).toBe("system");
    stored.set(THEME_KEY, "sepia");
    expect(storedTheme()).toBe("system");
  });

  test("is drawn and remembered once applied, and forgotten for the system's", () => {
    applyTheme("dark");
    expect(attributes.get("data-theme")).toBe("dark");
    expect(storedTheme()).toBe("dark");
    applyTheme("system");
    expect(attributes.has("data-theme")).toBe(false);
    expect(stored.has(THEME_KEY)).toBe(false);
  });

  test("is drawn all the same where storage throws", () => {
    globals.window = {
      get localStorage() {
        throw new Error("storage is unavailable");
      },
    };
    expect(storedTheme()).toBe("system");
    applyTheme("light");
    expect(attributes.get("data-theme")).toBe("light");
  });
});
