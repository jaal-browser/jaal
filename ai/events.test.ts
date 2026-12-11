import { expect, test } from "bun:test";
import { turnEvents, type CoreEvent } from "./events";
import { turnToolBudget } from "./turn-tool-budget";

test("message updates coalesce and a failed turn settles its steps and requests", async () => {
  const events: CoreEvent[] = [];
  const firstMessage = Promise.withResolvers<CoreEvent>();
  const emit = turnEvents("codex", (event) => {
    events.push(event);
    if (event.type === "message.updated") firstMessage.resolve(event);
  });
  emit({ kind: "session", nativeId: "provider-thread" });
  emit({ kind: "turn", turnId: "provider-turn" });
  emit({ kind: "delta", itemId: "message", text: "One " });
  emit({ kind: "delta", itemId: "message", text: "answer" });
  expect(events.map((event) => event.type)).toEqual([
    "provider_session.updated", "provider_thread.updated", "provider_turn.updated",
  ]);
  expect(await firstMessage.promise).toEqual({
    type: "message.updated", itemId: "message", role: "assistant", text: "One answer", done: false,
  });

  emit({ kind: "tool", itemId: "lookup", title: "Look up a page", status: "running" });
  emit({ kind: "approval", requestId: "approve", title: "Allow this lookup?", detail: "One page" });
  emit({ kind: "delta", itemId: "message", text: "." });
  emit({ kind: "terminal", status: "failed", error: "Disconnected", reusable: false });
  emit({ kind: "terminal", status: "completed" });
  expect(events.slice(-5)).toEqual([
    { type: "message.updated", itemId: "message", role: "assistant", text: "One answer.", done: true },
    { type: "runtime_request.updated", requestId: "approve", title: "Allow this lookup?", detail: "One page", category: "approval", status: "resolved" },
    { type: "turn_item.updated", itemId: "lookup", title: "Look up a page", category: "tool", status: "failed" },
    { type: "provider_turn.updated", turnId: "provider-turn", status: "failed" },
    { type: "turn.terminal", status: "failed", error: "Disconnected", reusable: false },
  ]);
});

for (const scenario of [
  { name: "64 tool steps", calls: 64, result: "ok", notice: "Stopped after 64 steps. Say continue to keep going." },
  { name: "100,000 result tokens", calls: 25, result: " word".repeat(4000),
    notice: "Stopped after reaching the tool result limit. Say continue to keep going." },
]) {
  test(`a turn at ${scenario.name} settles the open step and ends completed and reusable`, () => {
    const events: CoreEvent[] = [];
    const emit = turnEvents("codex", (event) => events.push(event));
    const budget = turnToolBudget(emit.completeWithNotice);
    emit({ kind: "turn", turnId: "native-turn" });
    for (let i = 1; i <= scenario.calls; i++) {
      const itemId = `step-${i}`;
      const request = budget.reserve("read", {}, true);
      emit({ kind: "tool", itemId, title: "Read a page", status: "running" });
      request.result(scenario.result);
      emit({ kind: "tool", itemId, title: "Read a page", status: "completed" });
      if (i < scenario.calls) expect(events.some((event) => event.type === "turn.terminal")).toBeFalse();
    }
    expect(events.filter((event) => event.type === "message.updated")).toEqual([{
      type: "message.updated", itemId: "jaal-tool-limit", role: "assistant", text: scenario.notice, done: true,
    }]);
    expect(events.slice(-3)).toMatchObject([
      { type: "turn_item.updated", itemId: `step-${scenario.calls}`, status: "failed" },
      { type: "provider_turn.updated", status: "completed" },
      { type: "turn.terminal", status: "completed", reusable: true },
    ]);
    expect(() => budget.reserve("read", {}, true)).toThrow("tool budget");
  });
}
