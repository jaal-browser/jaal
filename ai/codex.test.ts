import { expect, test } from "bun:test";
import { codexProtocol } from "./codex";
import { replay } from "./fake";
import fixture from "./fixtures/codex-reply.jsonl" with { type: "text" };
import { line, type Frame } from "./jsonl";
import type { ProviderEvent } from "./provider";
import { Store } from "./store";

const rows = fixture.trim().split("\n");
const encoder = new TextEncoder();

test("Codex replies complete once, even if app-server disconnects after completion", () => {
  const events: ProviderEvent[] = [];
  const received: Frame[] = [];
  const protocol = codexProtocol((frame) => received.push(frame), (event) => events.push(event));
  protocol.session("fixture-thread");
  const bytes = encoder.encode(fixture.replace("Jaal keeps your", "Jaal keeps café"));
  for (const byte of bytes) protocol.ingest(Uint8Array.of(byte));
  protocol.finish({ kind: "terminal", status: "failed" });
  expect(events.filter((event) => event.kind === "terminal")).toEqual([{ kind: "terminal", status: "completed" }]);
  expect(events.flatMap((event) => event.kind === "delta" ? [event.text] : []).join("")).toBe("Jaal keeps café answer in this thread.");
  expect(received).toEqual([]);
});

test("a runtime request pauses replay and resolves on approval", async () => {
  const events: ProviderEvent[] = [];
  const approval = line({
    id: 19, method: "item/commandExecution/requestApproval",
    params: { threadId: "fixture-thread", turnId: "fixture-turn", itemId: "command", command: "echo hello" },
  }).trim();
  const driver = replay([rows[0], approval, ...rows.slice(1)].join("\n"), 0);
  await new Promise<void>((done) => {
    const turn = driver.start({ cwd: ".", prompt: "Test", nativeId: null, emit(event) {
      events.push(event);
      if (event.kind === "approval") {
        expect(events.some((event) => event.kind === "delta")).toBeFalse();
        queueMicrotask(() => turn.answer(event.requestId, true));
      }
      if (event.kind === "terminal") {
        turn.close();
        done();
      }
    } });
  });
  expect(events.map((event) => event.kind)).toEqual(["session", "turn", "approval", "resolved", "delta", "delta", "terminal"]);
});

test("a stopped turn emits interrupted and a truncated replay fails", async () => {
  for (const stop of [true, false]) {
    const terminal = await new Promise<ProviderEvent>((done) => {
      const turn = replay(rows.slice(0, 2).join("\n"), 0).start({
        cwd: ".", prompt: "Follow-up", nativeId: "fixture-thread", emit(event) {
          if (event.kind === "turn" && stop) void turn.interrupt();
          if (event.kind === "terminal") {
            turn.close();
            done(event);
          }
        },
      });
    });
    expect(terminal).toMatchObject({ kind: "terminal", status: stop ? "interrupted" : "failed" });
  }
});

test("one SQLite thread keeps the provider ID, reply and close state across runs", () => {
  const store = new Store(":memory:");
  try {
    store.begin("local", 2, "run-1", "What changed?", "fake");
    store.record("local", "run-1", { kind: "session", nativeId: "native" });
    for (const text of ["One ", "answer"]) {
      store.record("local", "run-1", { kind: "delta", text, itemId: "reply" });
    }
    store.record("local", "run-1", { kind: "terminal", status: "completed" });
    expect(store.begin("local", 2, "run-2", "Continue", "fake").native_id).toBe("native");
    store.shelve("local", true);
    expect(store.db.query("SELECT space,closed FROM threads").get()).toEqual({ space: 2, closed: 1 });
    expect(store.db.query("SELECT text FROM messages ORDER BY rowid").all()).toEqual([
      { text: "What changed?" }, { text: "One answer" }, { text: "Continue" },
    ]);
  } finally {
    store.db.close();
  }
});
