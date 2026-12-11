import { expect, test } from "bun:test";
import { claudeCoreReplay, codexCoreReplay } from "./core-replay";
import { coreSchema, recordCoreEvent, settleStoredEvents } from "./core-store";
import { turnEvents, type CoreEvent } from "./events";
import { Store } from "./store";

for (const fixture of [
  { name: "Codex", run: codexCoreReplay, step: "Look up a page", approval: "Allow Fixture?",
    reply: "Jaal keeps your answer in this thread." },
  { name: "Claude", run: claudeCoreReplay, step: "Searched the web", approval: "Search the web?",
    reply: "The address bar shows the web address of the page you're viewing and lets you type a URL or search term to navigate to a website or run a search." },
]) {
  test(`${fixture.name} replay holds a step for approval and updates the same step after the answer`, async () => {
    const store = new Store(":memory:");
    store.db.exec(coreSchema);
    store.begin("local-thread", 1, "run", "What does the address bar show?", fixture.name.toLowerCase());
    const events: CoreEvent[] = [];
    const approval = Promise.withResolvers<string>();
    const finished = Promise.withResolvers<void>();
    const turn = fixture.run.start({
      cwd: ".", nativeId: null, prompt: "What does the address bar show?",
      emit: turnEvents(fixture.name.toLowerCase(), (event) => {
        recordCoreEvent(store.db, "local-thread", "run", event);
        events.push(event);
        if (event.type === "runtime_request.updated" && event.status === "open") approval.resolve(event.requestId);
        if (event.type === "turn.terminal") finished.resolve();
      }),
    });
    try {
      const requestId = await approval.promise;
      expect(events.slice(-2)).toMatchObject([
        { type: "turn_item.updated", title: fixture.step, status: "running" },
        { type: "runtime_request.updated", category: "approval", requestId, title: fixture.approval, status: "open" },
      ]);
      expect(events.some((event) => event.type === "turn.terminal")).toBeFalse();
      expect(store.db.query("SELECT title,status FROM runtime_requests").all())
        .toEqual([{ title: fixture.approval, status: "open" }]);
      turn.answer(requestId, true);
      await finished.promise;
      expect(events.find((event) => event.type === "runtime_request.updated" && event.status === "resolved"))
        .toMatchObject({ requestId, title: fixture.approval });
      expect(events.find((event) => event.type === "turn_item.updated" && event.status === "completed"))
        .toMatchObject({ title: fixture.step });
      expect(events.flatMap((event) => event.type === "message.updated" && event.done ? [event.text] : []).join(""))
        .toBe(fixture.reply);
      expect(events.at(-1)).toMatchObject({ type: "turn.terminal", status: "completed", reusable: true });
      expect(store.db.query("SELECT title,status FROM runtime_requests").all())
        .toEqual([{ title: fixture.approval, status: "resolved" }]);
      expect(store.db.query("SELECT title,status FROM turn_items").all())
        .toEqual([{ title: fixture.step, status: "completed" }]);
    } finally {
      turn.close();
      store.db.close();
    }
  });
}

test("a sidecar restart clears pending requests and steps without removing their history", () => {
  const store = new Store(":memory:");
  try {
    store.db.exec(coreSchema);
    store.begin("local", 1, "run", "One run", "codex");
    const emit = turnEvents("codex", (event) => recordCoreEvent(store.db, "local", "run", event));
    emit({ kind: "tool", itemId: "step", title: "Look up a page", status: "running" });
    emit({ kind: "approval", requestId: "approval", title: "Continue?", detail: "" });
    settleStoredEvents(store.db);
    expect(store.db.query("SELECT item_id,status FROM turn_items").all()).toEqual([{ item_id: "step", status: "failed" }]);
    expect(store.db.query("SELECT request_id,status FROM runtime_requests").all())
      .toEqual([{ request_id: "approval", status: "resolved" }]);
  } finally {
    store.db.close();
  }
});
