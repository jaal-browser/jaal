import { expect, test } from "bun:test";
import { rewindToolHandler } from "./rewind-tools";
import { Store } from "./store";
import { serveBrowserTools } from "./browser-tools";

test("Rewind records the exact excerpt payload sent to the model", async () => {
  const store = new Store(":memory:");
  store.begin("thread", 1, "run", "What was I reading about TLBs?", "fake");
  const row = { visit: 7, time: 100, space: 2, title: "TLBs", url: "https://example.test/tlb", excerpt: "\uE000TLBs\uE001 cache page translations." };
  const call = rewindToolHandler(async query => {
    expect(query.method).toBe("rewind_search");
    return [row];
  }, text => store.rewindSent("run", text));
  const result = await call("rewind_search", { query: "What was I reading about TLBs?" });
  const text = result.content[0]?.text;
  expect(JSON.parse(text!)).toEqual([{ ...row, excerpt: "TLBs cache page translations." }]);
  expect(store.db.query("SELECT role,text FROM messages WHERE role='rewind'").get()).toEqual({ role: "rewind", text });
  store.db.close();
});

test("Rewind open only accepts a visit shown in the current run", async () => {
  const opened: number[] = [];
  const call = rewindToolHandler(async request => {
    if (request.method === "rewind_open") {
      opened.push(request.visit);
      return "Opened the Rewind visit";
    }
    return [{ visit: 7, time: 100, space: 2, title: "TLBs", url: "https://example.test/tlb", excerpt: "TLBs cache translations." }];
  }, () => {});
  expect(await call("rewind_open", { visit: 7 })).toMatchObject({ isError: true });
  await call("rewind_recap", { start: 0, end: 200 });
  await call("rewind_open", { visit: 7 });
  expect(opened).toEqual([7]);
});

test("Rewind tools are unavailable without the thread capability", async () => {
  const server = serveBrowserTools(async () => { throw new Error("Unexpected dispatch"); }, undefined, { browser: false });
  try {
    const response = await fetch(server.url, {
      method: "POST", headers: { "content-type": "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call",
        params: { name: "rewind_search", arguments: { query: "TLBs" } } }),
    });
    expect(await response.json()).toMatchObject({ result: { isError: true } });
  } finally {
    await server.close();
  }
});

test("Rewind recap sends the requested stretch and records its bounded excerpts", async () => {
  const receipts: string[] = [];
  const excerpt = "x".repeat(340);
  const row = { visit: 8, time: 110, space: 2, title: "TLBs", url: "https://example.test/tlb", excerpt };
  const call = rewindToolHandler(async request => {
    expect(request).toMatchObject({ method: "rewind_recap", start: 100, end: 200 });
    return [row];
  }, text => receipts.push(text));

  const result = await call("rewind_recap", { start: 100, end: 200 });

  expect(result.content).toEqual([{ type: "text", text: JSON.stringify([{ ...row, excerpt: excerpt.slice(0, 300) }]) }]);
  expect(receipts).toEqual([result.content[0]?.text]);
  expect(await call("rewind_recap", { start: 200, end: 100 })).toMatchObject({ isError: true });
  expect(receipts).toHaveLength(1);
});
