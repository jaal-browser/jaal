// Records one live Claude Code reply through jaal's driver as a replay fixture.
// Usage: bun ai/record-claude.ts <out.jsonl> [prompt]
// It uses the installed, signed-in Claude Code and its Haiku model.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { SDKMessage } from "@anthropic-ai/claude-agent-sdk";
import { claudeDriver, type QueryFunction } from "./claude";
import type { ProviderEvent } from "./provider";

const [, , out, prompt = "In one sentence, what does a web browser's address bar do?"] = process.argv;
if (!out) throw new Error("Usage: bun ai/record-claude.ts <out.jsonl> [prompt]");

const traffic: SDKMessage[] = [];
const taps: () => Promise<QueryFunction> = async () => {
  const { query } = await import("@anthropic-ai/claude-agent-sdk");
  return (input) => {
    const run = query(input);
    const iterator = run[Symbol.asyncIterator]();
    const tapped = {
      async next() {
        const step = await iterator.next();
        if (!step.done) traffic.push(step.value);
        return step;
      },
    };
    return new Proxy(run, {
      get(target, key) {
        if (key === Symbol.asyncIterator) return () => tapped;
        const value = Reflect.get(target, key);
        return typeof value === "function" ? value.bind(target) : value;
      },
    });
  };
};

const cwd = join(import.meta.dir, "..", "target", "profiles", "claude-record");
mkdirSync(cwd, { recursive: true });
const events: ProviderEvent[] = [];
await new Promise<void>((done) => {
  const turn = claudeDriver(taps).start({
    cwd, prompt, nativeId: null, model: "haiku",
    emit(event) {
      events.push(event);
      if (event.kind === "terminal") {
        turn.close();
        done();
      }
    },
  });
});

// Keep what the decoder reads, with every identifier replaced.
const ids = new Map<string, string>();
const id = (value: string, prefix: string) => {
  if (!ids.has(value)) ids.set(value, `${prefix}-${ids.size + 1}`);
  return ids.get(value)!;
};
const rows = traffic.flatMap((message): object[] => {
  const session_id = "fixture-session";
  if (message.type === "system" && message.subtype === "init") {
    return [{ type: "system", subtype: "init", session_id, model: message.model, permissionMode: message.permissionMode }];
  }
  if (message.type === "stream_event") {
    const event = message.event.type === "message_start"
      ? { ...message.event, message: { id: id(message.event.message.id, "fixture-message"), type: "message", role: "assistant", model: message.event.message.model, content: [] } }
      : message.event;
    return [{ type: "stream_event", session_id, parent_tool_use_id: message.parent_tool_use_id, uuid: id(message.uuid, "fixture-event"), event }];
  }
  if (message.type === "result") {
    return [{
      type: "result", subtype: message.subtype, is_error: message.is_error, session_id,
      ...("result" in message ? { result: message.result } : {}),
      user_message_uuids: (message.user_message_uuids ?? []).map((uuid) => id(uuid, "fixture-user")),
    }];
  }
  return [];
});
writeFileSync(out, rows.map((row) => JSON.stringify(row)).join("\n") + "\n");
console.log(events.map((event) => event.kind).join(" "));
console.log(events.find((event) => event.kind === "terminal"));
