import { expect, test } from "bun:test";
import { turnEvents, type CoreEvent } from "./events";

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
