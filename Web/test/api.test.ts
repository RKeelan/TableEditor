import { afterEach, beforeAll, describe, expect, spyOn, test } from "bun:test";
import { postAction } from "../src/lib/api";
import { NoAnswerError } from "../src/lib/errors";

const realFetch = globalThis.fetch;

beforeAll(() => {
  // The API root is worked out from the page's address.
  (globalThis as { window?: unknown }).window = {
    location: { pathname: "/" },
  };
});

afterEach(() => {
  globalThis.fetch = realFetch;
});

/** A server that never answers, as a dropped connection looks to the page:
 *  the request fails only when its signal gives up on it. */
function neverAnswers() {
  globalThis.fetch = ((_: unknown, init?: RequestInit) =>
    new Promise((_resolve, reject) => {
      init?.signal?.addEventListener("abort", () =>
        reject(init.signal?.reason),
      );
    })) as typeof fetch;
}

describe("an action the server does not answer", () => {
  test("is given up on, saying to reload and look", async () => {
    neverAnswers();
    const posted = postAction("story", "submit", {}, {}, { timeoutMs: 20 });
    await expect(posted).rejects.toBeInstanceOf(NoAnswerError);
    await expect(posted).rejects.toThrow(
      "Reload the page to check whether your changes were saved.",
    );
  });

  test("stopped by its caller is not reported as unanswered", async () => {
    neverAnswers();
    const stop = new AbortController();
    const posted = postAction(
      "story",
      "submit",
      {},
      {},
      { signal: stop.signal, timeoutMs: 1000 },
    );
    stop.abort();
    await expect(posted).rejects.not.toBeInstanceOf(NoAnswerError);
  });

  test("is waited for by its caller alone where it sets no deadline", async () => {
    neverAnswers();
    const timeout = spyOn(AbortSignal, "timeout");
    const stop = new AbortController();
    const posted = postAction(
      "story",
      "submit",
      {},
      {},
      { signal: stop.signal, timeoutMs: null },
    );
    stop.abort();
    await expect(posted).rejects.not.toBeInstanceOf(NoAnswerError);
    expect(timeout).not.toHaveBeenCalled();
    timeout.mockRestore();
  });
});

describe("an action the server answers", () => {
  test("resolves to what it said", async () => {
    globalThis.fetch = (async () =>
      new Response(JSON.stringify({ confirmation: "Done." }), {
        status: 200,
      })) as unknown as typeof fetch;
    const answer = await postAction("story", "submit", {}, {});
    expect(answer.confirmation).toBe("Done.");
  });
});
