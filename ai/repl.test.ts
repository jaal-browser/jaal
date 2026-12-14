import { expect, test } from "bun:test";
import { browserSandbox } from "./browser-sandbox";
import type { BrowserRequest } from "./browser-tools";
import { fixtureTree } from "./browser-budget-fixtures";
import { type FetchRequest, replSession } from "./repl";

const title = "Driving the fixture";

async function session(dispatch: (request: BrowserRequest | FetchRequest) => Promise<unknown>) {
  const sandbox = await browserSandbox(".");
  if (!sandbox) throw new Error("Build jaal-quickjs before running the native sandbox tests");
  const repl = replSession(dispatch, sandbox);
  return { run: (code: string) => repl.run({ title, code }), close: repl.close };
}

/** One tab the session opened, and everything the scripts asked of it. */
function fixture() {
  const asked: (BrowserRequest | FetchRequest)[] = [];
  const dispatch = async (request: BrowserRequest | FetchRequest) => {
    asked.push(request);
    if (request.method === "fetch") return { status: 200, headers: {}, body: "x".repeat(200_000) };
    if (request.method === "tabs") return [{ tab: "t1", title: "Shop", url: "https://example.test/shop" }];
    if (request.method === "open") return { ...fixtureTree("shop", 1), tab: "t1" };
    if (request.method === "act") return { diffs: request.actions.map(() => ({})) };
    if (request.method === "request_takeover") return { status: "needs_user" };
    return fixtureTree("shop", 1);
  };
  return { asked, dispatch };
}

test("bindings last from one script to the next and end with the session", async () => {
  const { asked, dispatch } = fixture();
  const first = await session(dispatch);
  await first.run(`const shop = openTab("https://example.test/shop"); let visits = 1;`);
  expect(await first.run("visits += 1; `${shop.id} ${visits}`")).toBe("t1 2");
  expect(asked.map(({ method, title }) => [method, title])).toEqual([["open", title]]);

  const other = await session(dispatch);
  await expect(other.run("visits")).rejects.toThrow("visits");
  first.close();
  await expect(first.run("visits")).rejects.toThrow("The session ended");
  other.close();
});

test("the helpers an Aside user knows drive the session's own tabs", async () => {
  const { asked, dispatch } = fixture();
  const repl = await session(dispatch);
  try {
    expect(JSON.parse(await repl.run("listBrowserTabs()"))).toEqual([
      { id: "t1", title: "Shop", url: "https://example.test/shop" },
    ]);
    expect(await repl.run(`const tab1 = attachBrowserTab("t1"); snapshot(tab1)`)).toContain("e10");
    await expect(repl.run(`attachBrowserTab("t9")`)).rejects.toThrow("Only tabs this session opened");
    expect(await repl.run("typeof tab1.close")).toBe("undefined");
    await repl.run(`handOff(tab1, {reason: "Solve the CAPTCHA"})`);
    expect(asked.at(-1)).toMatchObject({ method: "request_takeover", tab: "t1" });
  } finally {
    repl.close();
  }
});

test("a secret's handle reaches the browser as a name", async () => {
  const { asked, dispatch } = fixture();
  const repl = await session(dispatch);
  try {
    await repl.run(`const page = openTab("https://example.test/shop"); page.fill({ e103: secret("KEY") })`);
    const act = asked.find((request) => request.method === "act");
    expect(act).toMatchObject({ actions: [{ type: "fill", ref: "e103", text: { secret: "KEY" } }] });
    for (const use of ["secret('KEY')", "`${secret('KEY')}`", "page.find(secret('KEY'))", "openTab(secret('KEY'))"]) {
      await expect(repl.run(use)).rejects.toThrow("A secret works only");
    }
  } finally {
    repl.close();
  }
});

test("fetch hands the browser a secret's name and gets up to 256 KiB back", async () => {
  const { asked, dispatch } = fixture();
  const repl = await session(dispatch);
  try {
    const code = `fetch("https://api.example.com/", { headers: { Authorization: ["Bearer ", secret("KEY")] } }).text().length`;
    expect(await repl.run(code)).toBe("200000");
    expect(asked).toEqual([{
      method: "fetch", title, url: "https://api.example.com/", verb: "GET",
      headers: [["Authorization", ["Bearer ", { secret: "KEY" }]]],
    }]);
  } finally {
    repl.close();
  }
});

test("one script runs at a time, and closing ends one that waits on the browser", async () => {
  const held = Promise.withResolvers<unknown>();
  const repl = await session(() => held.promise);
  const waiting = repl.run(`openTab("https://example.test/")`);
  await expect(repl.run("1")).rejects.toThrow("already running");
  repl.close();
  await expect(waiting).rejects.toThrow("The session ended");
});

test("a script needs a title the user can read and up to 32 KiB of code", async () => {
  const { dispatch } = fixture();
  const repl = await session(dispatch);
  await expect(repl.run("")).rejects.toThrow("Expected code");
  await expect(repl.run("x".repeat(33_000))).rejects.toThrow("Expected code");
  const sandbox = await browserSandbox(".");
  const other = replSession(dispatch, sandbox!);
  await expect(other.run({ title: "a\u202eb", code: "1" })).rejects.toThrow();
  await expect(other.run({ title, code: "1", extra: true })).rejects.toThrow("Unexpected argument extra");
  repl.close();
  other.close();
});
