import { expect, test } from "bun:test";
import type { Options, Query, SDKMessage, SDKUserMessage } from "@anthropic-ai/claude-agent-sdk";
import { CLAUDE_MODELS, claudeDriver, claudeProbe, claudeProtocol, type QueryFunction } from "./claude";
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
  failing.ingest({ type: "result", subtype: "error_during_execution", is_error: true, errors: ["Claude Code lost its connection"], session_id: "s" } as unknown as SDKMessage);
  expect(failed.at(-1)).toEqual({ kind: "terminal", status: "failed", error: "Claude Code lost its connection" });
});

test("the driver runs the user's Claude Code without API keys, settings or local tools, and asks before searching the web", async () => {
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
        const allowed = await options.canUseTool!("WebSearch", { query: "jaal address bar" }, {} as never);
        expect(allowed?.behavior).toBe("allow");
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
    tools: ["WebSearch"], permissionMode: "default", includePartialMessages: true,
  });
  expect(seen!.env!.ANTHROPIC_API_KEY).toBeUndefined();
  expect(events.map((event) => event.kind).slice(0, 4)).toEqual(["session", "turn", "approval", "resolved"]);
  expect(events.find((event) => event.kind === "approval")).toMatchObject({ title: "Search the web?", detail: "jaal address bar" });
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

// The traps in T3 Code's provider rules (docs/ai.md, section 2), one test each.

/** A Query that yields what the test pushes, and records interrupts. */
function scripted() {
  const queue: SDKMessage[] = [];
  let wake: (() => void) | undefined;
  const state = { options: undefined as Options | undefined, interrupts: 0 };
  const push = (...messages: SDKMessage[]) => {
    queue.push(...messages);
    wake?.();
  };
  const query: QueryFunction = ({ options }) => {
    state.options = options;
    async function* messages(): AsyncGenerator<SDKMessage> {
      for (;;) {
        const next = queue.shift();
        if (next) yield next;
        else await new Promise<void>((resolve) => { wake = resolve; });
      }
    }
    return Object.assign(messages(), {
      interrupt: async () => { state.interrupts++; },
      close() {},
    }) as unknown as Query;
  };
  return { query, push, state };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 5));

test("trap: \"default\" is never sent to Claude Code as a model ID", async () => {
  process.env.JAAL_CLAUDE_EXECUTABLE = "C:\\Claude\\claude.exe";
  try {
    const { query, state } = scripted();
    const turn = claudeDriver(async () => query).start({ cwd: ".", prompt: "Hi", nativeId: null, model: "default", emit() {} });
    await settle();
    expect(state.options).toBeDefined();
    expect("model" in state.options!).toBeFalse();
    turn.close();
  } finally {
    delete process.env.JAAL_CLAUDE_EXECUTABLE;
  }
});

test("Clean up's small jobs run on Claude Code with no tools at all", async () => {
  process.env.JAAL_CLAUDE_EXECUTABLE = "C:\\Claude\\claude.exe";
  try {
    const { query, state } = scripted();
    const turn = claudeDriver(async () => query).start({
      cwd: ".", prompt: "Sort these tabs", nativeId: null, model: "haiku", smallJob: true, emit() {},
    });
    await settle();
    expect(state.options?.tools).toEqual([]);
    expect(state.options?.model).toBe("haiku");
    expect(state.options?.mcpServers).toEqual({});
    turn.close();
  } finally {
    delete process.env.JAAL_CLAUDE_EXECUTABLE;
  }
});

test("Claude Code gets the chosen effort, none for an effort it doesn't know, and a title job's instructions", async () => {
  process.env.JAAL_CLAUDE_EXECUTABLE = "C:\\Claude\\claude.exe";
  const options = async (input: { effort?: string; smallJob?: boolean; instructions?: string }) => {
    const { query, state } = scripted();
    const turn = claudeDriver(async () => query).start({ cwd: ".", prompt: "Hi", nativeId: null, model: "opus", ...input, emit() {} });
    await settle();
    turn.close();
    return state.options!;
  };
  try {
    expect((await options({ effort: "xhigh" })).effort).toBe("xhigh");
    expect("effort" in await options({ effort: "minimal" })).toBeFalse();
    expect("effort" in await options({})).toBeFalse();
    expect((await options({ smallJob: true, instructions: "Name this thread." })).systemPrompt).toBe("Name this thread.");
    expect(String((await options({ smallJob: true })).systemPrompt)).toStartWith("You sort browser tabs");
  } finally {
    delete process.env.JAAL_CLAUDE_EXECUTABLE;
  }
});

test("Claude's model list follows T3 Code's manifest: aliases for current models, full IDs for older ones", () => {
  const current = CLAUDE_MODELS.filter((model) => !model.legacy);
  expect(current.map(({ id, name }) => `${id} ${name}`)).toEqual(["opus Opus 5.5", "sonnet Sonnet 5.5", "haiku Haiku 5.5", "fable Fable 5.2"]);
  expect(CLAUDE_MODELS.filter((model) => model.default).map((model) => model.id)).toEqual(["opus"]);
  expect(CLAUDE_MODELS.find((model) => model.id === "claude-opus-4-6")).toEqual({
    id: "claude-opus-4-6", name: "Opus 4.6", legacy: true, efforts: ["low", "medium", "high", "max"], defaultEffort: "high",
  });
  for (const model of CLAUDE_MODELS) {
    if (model.efforts) expect(model.efforts).toContain(model.defaultEffort!);
  }
});

test("trap: Stop waits for Claude's turn-started signal before interrupting", async () => {
  process.env.JAAL_CLAUDE_EXECUTABLE = "C:\\Claude\\claude.exe";
  try {
    const { query, push, state } = scripted();
    const events: ProviderEvent[] = [];
    const turn = claudeDriver(async () => query).start({ cwd: ".", prompt: "Hi", nativeId: null, emit: (event) => events.push(event) });
    await settle();
    push(rows[0]!);
    await settle();
    await turn.interrupt();
    expect(state.interrupts).toBe(0);
    expect(events.some((event) => event.kind === "terminal")).toBeFalse();
    push(rows[1]!);
    await settle();
    expect(state.interrupts).toBe(1);
    push({ type: "result", subtype: "error_during_execution", is_error: true, errors: [], session_id: "fixture-session" } as unknown as SDKMessage);
    await settle();
    expect(events.at(-1)).toEqual({ kind: "terminal", status: "interrupted" });
    turn.close();
  } finally {
    delete process.env.JAAL_CLAUDE_EXECUTABLE;
  }
});

test("trap: every way a turn ends settles open tool calls and approvals first", async () => {
  const toolStart = {
    type: "stream_event", session_id: "s", parent_tool_use_id: null, uuid: "u",
    event: { type: "content_block_start", index: 1, content_block: { type: "tool_use", id: "tool-1", name: "WebSearch", input: {} } },
  } as unknown as SDKMessage;
  const ends: [string, (protocol: ReturnType<typeof claudeProtocol>) => void][] = [
    ["an error result", (protocol) => protocol.ingest({ type: "result", subtype: "error_during_execution", is_error: true, errors: ["boom"], session_id: "s" } as unknown as SDKMessage)],
    ["a sign-in error", (protocol) => protocol.ingest({ type: "auth_status", isAuthenticating: false, output: [], error: "expired", session_id: "s" } as unknown as SDKMessage)],
    ["a disconnect", (protocol) => protocol.finish({ kind: "terminal", status: "failed", error: "Claude Code disconnected" })],
  ];
  for (const [name, end] of ends) {
    const events: ProviderEvent[] = [];
    const protocol = claudeProtocol((event) => events.push(event));
    protocol.ingest(rows[1]!);
    protocol.ingest(toolStart);
    const answer = protocol.approval("WebSearch", { query: "x" });
    end(protocol);
    expect(await answer).toBeFalse();
    const tail = events.slice(-3).map((event) => event.kind === "tool" ? `tool ${event.status}` : event.kind);
    expect(tail, name).toEqual(["resolved", "tool failed", "terminal"]);
  }
});

test("trap: a usage limit is classed usage_limit with its reset time", () => {
  const failed = (messages: SDKMessage[]) => {
    const events: ProviderEvent[] = [];
    const protocol = claudeProtocol((event) => events.push(event));
    for (const message of messages) protocol.ingest(message);
    return events.at(-1);
  };
  const result = (text: string) => ({ type: "result", subtype: "success", is_error: true, result: text, session_id: "s" }) as unknown as SDKMessage;
  expect(failed([
    { type: "rate_limit_event", rate_limit_info: { status: "rejected", resetsAt: 1765400000 }, uuid: "u", session_id: "s" } as unknown as SDKMessage,
    result("You've hit your limit"),
  ])).toEqual({ kind: "terminal", status: "failed", errorKind: "usage_limit", error: "You've reached your Claude usage limit.", resetsAt: 1765400000000 });
  expect(failed([result("Claude AI usage limit reached|1765400000")])).toMatchObject({ errorKind: "usage_limit", resetsAt: 1765400000000 });
  expect(failed([result("Something else broke")])).toEqual({ kind: "terminal", status: "failed", error: "Something else broke" });
});

test("trap: the status check only asks claude auth status and never opens a session", async () => {
  process.env.JAAL_CLAUDE_EXECUTABLE = "C:\\Claude\\claude.exe";
  const calls: string[][] = [];
  try {
    const signedIn = await claudeProbe(async (args) => {
      calls.push(args);
      return { stdout: JSON.stringify({ loggedIn: true, email: "kai@example.com", subscriptionType: "max" }), code: 0 };
    });
    expect(signedIn).toEqual({ status: "signedIn", account: "kai@example.com · Max", models: CLAUDE_MODELS });
    const signedOut = await claudeProbe(async () => ({ stdout: JSON.stringify({ loggedIn: false }), code: 1 }));
    expect(signedOut.status).toBe("signedOut");
  } finally {
    delete process.env.JAAL_CLAUDE_EXECUTABLE;
  }
  expect(calls).toEqual([["auth", "status", "--json"]]);
});
