import { expect, test } from "bun:test";
import { suggest } from "./cleanup";
import { fake } from "./fake";

test("cleanup reads a structured suggestion from the fake provider", async () => {
  expect(await suggest(fake, ".", "moves", {
    spaces: [{ id: 2, name: "Dev" }],
    tabs: [{ id: 0, title: "Fixture 1" }, { id: 1, title: "Leave this tab" }],
  })).toEqual([{ tab: 0, space: 2, reason: "Fixture belongs in Dev" }]);
});

test("cleanup rejects a tool approval from a provider", async () => {
  await expect(suggest({
    start({ emit }) {
      emit({ kind: "approval", requestId: "1", title: "Run", detail: "Tool" });
      return { async steer() {}, async interrupt() {}, answer() {}, close() {} };
    },
  }, ".", "moves", {})).rejects.toThrow("Cleanup suggestions cannot use tools");
});
