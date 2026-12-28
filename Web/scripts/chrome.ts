/**
 * Headless Chrome, driven over the DevTools protocol, for scripts/measure.ts.
 */

import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export interface Tab {
  send: (method: string, params?: object) => Promise<Record<string, unknown>>;
  /** Evaluate an expression in the page, and wait for it where it is a
   *  promise. */
  run: <T>(expression: string) => Promise<T>;
  until: (expression: string) => Promise<void>;
  /** Press and release a letter's key. */
  key: (letter: string) => Promise<void>;
  close: () => Promise<void>;
}

export interface Chrome {
  /** Open a tab that runs `script` before each page's own. */
  open: (script: string) => Promise<Tab>;
  close: () => Promise<void>;
}

function chromePath(): string {
  const places = [
    process.env.CHROME_PATH,
    `${process.env.PROGRAMFILES}\\Google\\Chrome\\Application\\chrome.exe`,
    `${process.env["PROGRAMFILES(X86)"]}\\Google\\Chrome\\Application\\chrome.exe`,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
  ];
  const found = places.find((place) => place && existsSync(place));
  if (!found) throw new Error("Chrome was not found. Set CHROME_PATH to where it is.");
  return found;
}

export async function startChrome(): Promise<Chrome> {
  const profile = mkdtempSync(join(tmpdir(), "table-editor-measure-"));
  const running = Bun.spawn(
    [
      chromePath(),
      "--headless=new",
      "--remote-debugging-port=0",
      `--user-data-dir=${profile}`,
      "--window-size=1600,1000",
      "--no-first-run",
      "--no-default-browser-check",
      "about:blank",
    ],
    { stdout: "ignore", stderr: "ignore" },
  );

  // Chrome writes the port it chose, and the path to connect to, in its
  // profile.
  const portFile = Bun.file(join(profile, "DevToolsActivePort"));
  const deadline = Date.now() + 30_000;
  let address: string[] = [];
  while (address.length < 2) {
    if (Date.now() > deadline || running.exitCode !== null) {
      throw new Error("Chrome did not start");
    }
    await Bun.sleep(50);
    if (await portFile.exists()) address = (await portFile.text()).trim().split("\n");
  }
  const socket = new WebSocket(`ws://127.0.0.1:${address[0]}${address[1]}`);
  await new Promise((done, failed) => {
    socket.onopen = done;
    socket.onerror = failed;
  });

  type Answer = Record<string, unknown>;
  const waiting = new Map<
    number,
    { resolve: (answer: Answer) => void; reject: (error: Error) => void }
  >();
  let last = 0;
  socket.onmessage = ({ data }) => {
    const { id, result, error } = JSON.parse(String(data));
    const asked = waiting.get(id);
    if (!asked) return;
    waiting.delete(id);
    if (error) asked.reject(new Error(error.message));
    else asked.resolve(result);
  };
  const send = (method: string, params: object = {}, sessionId?: string) =>
    new Promise<Answer>((resolve, reject) => {
      const id = ++last;
      waiting.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params, sessionId }));
    });

  const open = async (script: string): Promise<Tab> => {
    const { targetId } = await send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
    const ask: Tab["send"] = (method, params) => send(method, params, String(sessionId));
    await ask("Page.enable");
    // Without these a tab opened over another takes no keys.
    await ask("Page.bringToFront");
    await ask("Emulation.setFocusEmulationEnabled", { enabled: true });
    await ask("Page.addScriptToEvaluateOnNewDocument", { source: script });
    const run = async <T>(expression: string): Promise<T> => {
      const { result, exceptionDetails } = (await ask("Runtime.evaluate", {
        expression,
        awaitPromise: true,
        returnByValue: true,
      })) as {
        result: { value: T };
        exceptionDetails?: { text: string; exception?: { description?: string } };
      };
      if (exceptionDetails) {
        throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      }
      return result.value;
    };
    return {
      send: ask,
      run,
      until: async (expression) => {
        while (!(await run<boolean>(`Boolean(${expression})`))) await Bun.sleep(20);
      },
      key: async (letter) => {
        const key = { key: letter, code: `Key${letter.toUpperCase()}` };
        await ask("Input.dispatchKeyEvent", { type: "keyDown", text: letter, ...key });
        await ask("Input.dispatchKeyEvent", { type: "keyUp", ...key });
      },
      close: async () => {
        await send("Target.closeTarget", { targetId });
      },
    };
  };

  return {
    open,
    close: async () => {
      // Chrome may close the connection before it answers.
      void send("Browser.close").catch(() => {});
      await running.exited;
      rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    },
  };
}
