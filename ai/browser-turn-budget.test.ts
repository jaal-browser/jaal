import { expect, test } from "bun:test";
import { browserToolHandler } from "./browser-tools";
import { limitBrowserToolCalls } from "./browser-turn-budget";
import { turnToolBudget } from "./turn-tool-budget";

test("an invalid browser step is refused before the engine and does not stop the turn", async () => {
  let seen = 0;
  const dispatch = browserToolHandler(async () => {
    seen++;
    return [];
  });
  const stopped: string[] = [];
  const call = limitBrowserToolCalls(dispatch, turnToolBudget((notice) => stopped.push(notice)));
  expect(await call("act", { title: "Many actions", tab: "a", actions: Array.from({ length: 21 }, () =>
    ({ type: "click", ref: "e1" })) })).toEqual({
    isError: true, content: [{ type: "text", text: "A browser action batch can contain up to 20 actions." }],
  });
  expect(seen).toBe(0);
  expect(await call("tabs", { title: "List tabs" })).not.toHaveProperty("isError");
  expect(seen).toBe(1);
  expect(stopped).toEqual([]);
});
