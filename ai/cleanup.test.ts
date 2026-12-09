import { expect, test } from "bun:test";
import { cleanupInput, recapInput, suggest } from "./cleanup";
import { fake } from "./fake";

test("cleanup reads a structured suggestion from the fake provider", async () => {
  expect(await suggest(fake, ".", "moves", {
    spaces: [{ id: 2, name: "Dev" }],
    tabs: [{ id: 0, title: "Fixture 1" }, { id: 1, title: "Leave this tab" }],
  })).toEqual({ moves: [{ tab: 0, space: 2, folder: null, reason: "Fixture belongs in Dev" }], related: [] });
});

test("cleanup rejects a tool approval from a provider", async () => {
  await expect(suggest({
    start({ emit }) {
      emit({ kind: "approval", requestId: "1", title: "Run", detail: "Tool" });
      return { async steer() {}, async interrupt() {}, answer() {}, close() {} };
    },
  }, ".", "moves", {})).rejects.toThrow("Cleanup suggestions cannot use tools");
});

test("an entire 40-tab batch retains each ID and stays within the request budget", () => {
  const tabs = Array.from({ length: 40 }, (_, id) => ({
    id, title: '\u9577\u3044\u30da\u30fc\u30b8'.repeat(100), url: "https://example.org/" + "x".repeat(400), text: "about the page ".repeat(150),
  }));
  const input = cleanupInput({ tabs, spaces: [{ name: "Dev", instruction: "work ".repeat(100) }] }) as { tabs: { id: number }[] };
  expect(input.tabs.map((tab) => tab.id)).toEqual(tabs.map((tab) => tab.id));
  expect(Buffer.byteLength(JSON.stringify(input))).toBeLessThanOrEqual(5_300);
  expect(() => cleanupInput({ tabs: [...tabs, tabs[0]] })).toThrow("up to 40 tabs");
});

test("cleanup stops a provider after it exceeds the reply budget", async () => {
  let closed = false;
  await expect(suggest({
    start({ emit }) {
      emit({ kind: "delta", text: "x".repeat(1201), itemId: "oversize" });
      return { async steer() {}, async interrupt() {}, answer() {}, close() { closed = true; } };
    },
  }, ".", "moves", {})).rejects.toThrow("output budget");
  expect(closed).toBe(true);
});

test("a recap names each stretch by its ID from the fake provider", async () => {
  expect(await suggest(fake, ".", "recap", {
    stretches: [{ id: 7, pages: [{ title: "Translation lookaside buffer", site: "en.wikipedia.org" }] }],
  })).toEqual({ names: [[7, "Reading Translation lookaside buffer", "Read the fixture pages."]] });
});

test("a recap keeps six stretches of six short pages", () => {
  const page = { title: "t".repeat(200), site: "s".repeat(200) };
  const stretches = Array.from({ length: 30 }, (_, id) => ({ id, pages: Array(9).fill(page) }));
  const input = recapInput({ stretches }) as { stretches: { pages: { title: string }[] }[] };
  expect(input.stretches).toHaveLength(6);
  expect(input.stretches[0].pages).toHaveLength(6);
  expect(input.stretches[0].pages[0].title).toHaveLength(60);
});

test("a recap of escaped, multibyte titles keeps every ID and fits the request budget", async () => {
  const page = { title: '"\長'.repeat(60), site: "ペ".repeat(60) };
  const stretches = Array.from({ length: 30 }, (_, id) => ({ id, pages: Array(9).fill(page) }));
  const input = recapInput({ stretches }) as { stretches: { id: number; pages: unknown[] }[] };
  expect(input.stretches.map(stretch => stretch.id)).toEqual([0, 1, 2, 3, 4, 5]);
  expect(input.stretches.every(stretch => stretch.pages.length >= 1)).toBe(true);
  expect(new TextEncoder().encode(JSON.stringify(input)).length).toBeLessThanOrEqual(5_300);
  await expect(suggest(fake, ".", "recap", { stretches })).resolves.toHaveProperty("names");
});
