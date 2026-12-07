import { expect, test } from "bun:test";
import type { Options, Query, SDKMessage, SDKUserMessage } from "@anthropic-ai/claude-agent-sdk";
import { claudeDriver, claudeProtocol, type QueryFunction } from "./claude";
import { replayClaude } from "./fake";
import fixture from "./fixtures/claude-reply.jsonl" with { type: "text" };
import type { ProviderEvent } from "./provider";

const rows: SDKMessage[] = fixture.trim().split("\n").map((row) => JSON.parse(row));
const reply = "The address bar shows the web address of the page you're viewing and lets you type a URL or search term to navigate to a website or run a search.";
const text = (events: ProviderEvent[]) => events.flatMap((event) => event.kind === "delta" ? [event.text] : []).join("");

test("a recorded Claude Code reply streams into one completed thread turn", async () => {
  const events: ProviderEvent[] = [];
  await new Promise<void>((done) => {
    replayClaude(fixture, 0).start({ cwd: ".", prompt: "Test", nativeId: null, emit(event) {
      events.push(event);
      if (event.kind === "terminal") done();
    } });
  });
  expect(events[0]).toEqual({ kind: "session", nativeId: "fixture-session" });
  expect(events[1]).toEqual({ kind: "turn", turnId: "fixture-message-1" });
  expect(text(events)).toBe(reply);
  expect(events.filter((event) => event.kind === "terminal")).toEqual([{ kind: "terminal", status: "completed" }]);
});

test("a steered message keeps the turn open until Claude answers it too", () => {
  const events: ProviderEvent[] = [];
  const protocol = claudeProtocol((event) => events.push(event));
  protocol.sent("first");
  protocol.sent("second");
  const result = rows.at(-1)!;
  protocol.ingest({ ...result, user_message_uuids: ["first"] } as SDKMessage);
  expect(events.some((event) => event.kind === "terminal")).toBeFalse();
  protocol.ingest({ ...result, user_message_uuids: ["second"] } as SDKMessage);
  expect(events.at(-1)).toEqual({ kind: "terminal", status: "completed" });
});

test("Stop reports interrupted and an error result reports Claude's words", () => {
  const stopped: ProviderEvent[] = [];
  const protocol = claudeProtocol((event) => stopped.push(event));
  for (const row of rows.slice(0, 5)) protocol.ingest(row);
  protocol.interrupting();
  protocol.ingest({ type: "result", subtype: "error_during_execution", is_error: true, errors: [], session_id: "fixture-session" } as unknown as SDKMessage);
  expect(stopped.at(-1)).toEqual({ kind: "terminal", status: "interrupted" });

  const failed: ProviderEvent[] = [];
  const failing = claudeProtocol((event) => failed.push(event));
  failing.ingest({ type: "result", subtype: "error_during_execution", is_error: true, errors: ["Usage limit reached"], session_id: "s" } as unknown as SDKMessage);
  expect(failed.at(-1)).toEqual({ kind: "terminal", status: "failed", error: "Usage limit reached" });
});

test("the driver runs the user's Claude Code without API keys, settings or local tools, and asks before using the web", async () => {
  process.env.JAAL_CLAUDE_EXECUTABLE = "C:\\Claude\\claude.exe";
  process.env.ANTHROPIC_API_KEY = "must-not-reach-claude";
  let seen: Options | undefined;
  const prompts: string[] = [];
  const query: QueryFunction = ({ prompt, options }) => {
    seen = options;
    async function* messages(): AsyncGenerator<SDKMessage> {
      for await (const message of prompt as AsyncIterable<SDKUserMessage>) {
        prompts.push(String(message.message.content));
        yield* rows.slice(0, 3);
        const allowed = await options.canUseTool!("WebFetch", { url: "https://example.org" }, {} as never);
        expect(allowed.behavior).toBe("allow");
        yield* rows.slice(3, -1);
        yield { ...rows.at(-1)!, user_message_uuids: [message.uuid] } as SDKMessage;
      }
    }
    return Object.assign(messages(), { interrupt: async () => undefined, close() {} }) as unknown as Query;
  };
  const events: ProviderEvent[] = [];
  try {
    await new Promise<void>((done) => {
      const turn = claudeDriver(async () => query).start({
        cwd: "C:\\profile\\jaal-ai\\workspace", prompt: "What is this?", nativeId: "earlier-session", model: "haiku",
        emit(event) {
          events.push(event);
          if (event.kind === "approval") turn.answer(event.requestId, true);
          if (event.kind === "terminal") done();
        },
      });
    });
  } finally {
    delete process.env.JAAL_CLAUDE_EXECUTABLE;
    delete process.env.ANTHROPIC_API_KEY;
  }
  expect(prompts).toEqual(["What is this?"]);
  expect(seen).toMatchObject({
    pathToClaudeCodeExecutable: "C:\\Claude\\claude.exe", cwd: "C:\\profile\\jaal-ai\\workspace", model: "haiku",
    resume: "earlier-session", settingSources: [], mcpServers: {}, strictMcpConfig: true,
    tools: ["WebFetch", "WebSearch"], permissionMode: "default", includePartialMessages: true,
  });
  expect(seen!.env!.ANTHROPIC_API_KEY).toBeUndefined();
  expect(events.map((event) => event.kind).slice(0, 4)).toEqual(["session", "turn", "approval", "resolved"]);
  expect(events.find((event) => event.kind === "approval")).toMatchObject({ title: "Open a page?", detail: "https://example.org" });
  expect(text(events)).toBe(reply);
  expect(events.at(-1)).toEqual({ kind: "terminal", status: "completed" });
});

test("Stop before Claude Code starts a turn cancels it", async () => {
  const terminal = await new Promise<ProviderEvent>((done) => {
    const turn = claudeDriver(() => new Promise(() => {})).start({
      cwd: ".", prompt: "Hi", nativeId: null, emit(event) {
        if (event.kind === "terminal") done(event);
      },
    });
    void turn.interrupt();
  });
  expect(terminal).toEqual({ kind: "terminal", status: "cancelled" });
});
