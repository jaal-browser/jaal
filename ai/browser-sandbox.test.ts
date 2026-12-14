import { expect, test } from "bun:test";
import { browserSandbox } from "./browser-sandbox";
import { browserToolHandler, type BrowserRequest } from "./browser-tools";
import { fixtureTree } from "./browser-budget-fixtures";

async function sandbox() {
  const native = await browserSandbox(".");
  if (!native) throw new Error("Build jaal-quickjs before running the native sandbox tests");
  return native;
}

test("closing a finished QuickJS tab sends its run-scoped ID", async () => {
  const calls: BrowserRequest[] = [];
  const call = browserToolHandler(async request => {
    calls.push(request);
    return request.method === "open" ? { ...fixtureTree("shop", 1), tab: "scratch" } : { closeRequested: true };
  }, await sandbox());
  const result = await call("run", { title: "Compare prices", script: 'const t = open("https://shop.test"); return t.close();' });
  expect(result.isError).toBeFalsy();
  expect(calls.at(-1)).toMatchObject({ method: "tabs", close: "scratch" });
});

test("one QuickJS tool call navigates and reads through the guarded dispatcher", async () => {
  let page = "shop";
  let document = 1;
  let approved = false;
  const held = Promise.withResolvers<void>();
  const approval = Promise.withResolvers<void>();
  const dispatch = async (request: BrowserRequest) => {
    if (request.method === "open") return { ...fixtureTree(page, document), tab: "fixture" };
    if (request.method === "act") {
      if (page === "shop") {
        expect(request.actions).toEqual([
          { type: "fill", ref: "e103", text: "mugs" },
          { type: "click", ref: "e104" },
        ]);
        page = "results";
      } else {
        expect(request.actions).toEqual([{ type: "click", ref: "e205" }]);
        held.resolve();
        await approval.promise;
        approved = true;
        page = "product";
      }
      document++;
      return { diffs: request.actions.map(() => ({})) };
    }
    if (request.method === "snapshot" || request.method === "find") return fixtureTree(page, document);
    throw new Error("Unexpected " + request.method);
  };
  const call = browserToolHandler(dispatch, await sandbox());
  const pending = call("run", { title: "Search the shop, open the third mug and read its price", script: `
    const active = open("https://example.test/shop");
    const results = active.act([
      {type: "fill", ref: "e103", text: "mugs"},
      {type: "click", ref: "e104"},
    ]);
    if (!results.includes("Stone mug")) throw new Error("Search did not find the mug");
    active.click(tab(1).refs("mug", "link")[2]);
    return active.find("Price");
  ` });
  await Promise.race([held.promise, pending.then(() => { throw new Error("Script ended before approval"); })]);
  expect(page).toBe("results");
  expect(approved).toBe(false);
  approval.resolve();
  const result = await pending;
  expect(result.isError).toBeUndefined();
  expect(result.content[0]?.text).toContain("Price $18.00");
  expect(approved).toBe(true);
});

test("host escape attempts and a stuck script fail without using browser dispatch", async () => {
  const call = browserToolHandler(async () => { throw new Error("Unexpected browser dispatch"); }, await sandbox());
  for (const script of ["while (true) {}", "return fetch('https://example.test')", "return require('node:fs')"]) {
    const result = await call("run", { title: "Test sandbox limit", script });
    expect(result.isError).toBe(true);
    expect(result.content[0]?.text).toContain("QuickJS script failed");
  }
  expect((await call("run", { title: "Run again", script: "return 'healthy'" })).content[0]?.text).toBe("healthy");
});

test("scripts can pass JSON state to the next run in the same thread", async () => {
  const native = await sandbox();
  const dispatch = async () => { throw new Error("Unexpected browser dispatch"); };
  const memory = {};
  const first = browserToolHandler(dispatch, native, undefined, memory);
  const later = browserToolHandler(dispatch, native, undefined, memory);
  const other = browserToolHandler(dispatch, native);
  await first("run", { title: "Save fixture state", script: "state.visits = 1" });
  expect((await later("run", { title: "Read fixture state", script: "return state.visits" })).content[0]?.text).toBe("1");
  expect((await other("run", { title: "Read other state", script: "return state.visits" })).content[0]?.text).toBe("null");
});
