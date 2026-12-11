// The two ways a model server streams one reply: OpenAI's chat completions
// (LM Studio and most others) and Ollama's own API. Ollama's OpenAI endpoint
// can't set the context size, and its default is 4,096 tokens on most
// machines, less than one page and jaal's tools.
import type { Frame } from "./jsonl";

export interface ToolCall {
  id: string;
  name: string;
  /** JSON text, as the model wrote it. */
  arguments: string;
}

export interface ToolDefinition {
  name: string;
  description: string;
  inputSchema: object;
}

export type Message =
  | { role: "system" | "user"; content: string }
  | { role: "assistant"; content: string; calls?: ToolCall[] }
  | { role: "tool"; content: string; callId: string; name: string };

export interface ChatRequest {
  model: string;
  messages: Message[];
  tools: ToolDefinition[];
  /** Ollama only: the context to load the model with. Unset keeps the server's. */
  contextToSet?: number;
  /** Ollama only: a named level, or false to answer without thinking. */
  think?: string | false;
  /** Ollama only: the reply must be JSON. */
  json?: boolean;
  signal: AbortSignal;
}

export type Chunk =
  /** The server answered. The first words can take much longer, while the model thinks. */
  | { kind: "open" }
  | { kind: "text"; text: string }
  | { kind: "call"; call: ToolCall };
export type Chat = (request: ChatRequest) => AsyncGenerator<Chunk>;

/** A refusal or failure from the server, with what it said. */
export class ServerError extends Error {
  constructor(message: string, readonly status?: number, readonly retryAfter?: number) {
    super(message);
  }
}

const errorText = (error: unknown) =>
  typeof error === "string" ? error
    : error && typeof error === "object" && typeof (error as Frame).message === "string" ? (error as Frame).message as string
      : undefined;

async function post(url: string, body: object, signal: AbortSignal): Promise<ReadableStream<Uint8Array>> {
  const response = await fetch(url, {
    method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body), signal,
    // Loading a large model can pass Bun's five-minute limit.
    timeout: false,
  });
  if (response.ok && response.body) return response.body;
  const text = await response.text().catch(() => "");
  let message: string | undefined;
  try {
    message = errorText((JSON.parse(text) as Frame).error);
  } catch {
    message = text.trim().slice(0, 300);
  }
  const retryAfter = Number(response.headers.get("retry-after"));
  throw new ServerError(message || `The model server answered ${response.status}`, response.status, retryAfter || undefined);
}

async function* lines(body: ReadableStream<Uint8Array>): AsyncGenerator<string> {
  const decoder = new TextDecoder();
  let rest = "";
  for await (const bytes of body) {
    rest += decoder.decode(bytes, { stream: true });
    const rows = rest.split("\n");
    rest = rows.pop()!;
    for (const row of rows) if (row.trim()) yield row.trim();
  }
  if (rest.trim()) yield rest.trim();
}

const CUT_OFF = "The model server stopped in the middle of the reply";

const toolDefinitions = (tools: ToolDefinition[]) => tools.length
  ? { tools: tools.map(({ name, description, inputSchema }) => ({ type: "function", function: { name, description, parameters: inputSchema } })) }
  : {};

/** A server that reads the arguments refuses the whole request when they aren't a JSON object. */
function parsed(text: string): object {
  try {
    const value: unknown = JSON.parse(text || "{}");
    if (value && typeof value === "object" && !Array.isArray(value)) return value;
  } catch {
    // The tool already told the model its arguments weren't JSON.
  }
  return {};
}

export const openAiChat = (base: string): Chat => async function* ({ model, messages, tools, signal }) {
  const body = await post(`${base}/chat/completions`, {
    model, stream: true, ...toolDefinitions(tools),
    messages: messages.map((message) => message.role === "tool"
      ? { role: "tool", content: message.content, tool_call_id: message.callId }
      : message.role === "assistant" && message.calls?.length
        ? { role: "assistant", content: message.content, tool_calls: message.calls.map((call) => ({
            id: call.id, type: "function", function: { name: call.name, arguments: JSON.stringify(parsed(call.arguments)) } })) }
        : { role: message.role, content: message.content }),
  }, signal);
  yield { kind: "open" };
  const calls: ToolCall[] = [];
  let finished = false;
  for await (const row of lines(body)) {
    if (!row.startsWith("data:")) continue;
    const data = row.slice(5).trim();
    if (data === "[DONE]") {
      finished = true;
      break;
    }
    const frame = JSON.parse(data) as Frame;
    if (frame.error) throw new ServerError(errorText(frame.error) ?? "The model server failed");
    const choice = frame.choices?.[0];
    if (typeof choice?.delta?.content === "string" && choice.delta.content) yield { kind: "text", text: choice.delta.content };
    for (const part of choice?.delta?.tool_calls ?? []) {
      // A call arrives in pieces: its name first, then its arguments.
      const call = calls[part.index ?? calls.length] ??= { id: part.id || crypto.randomUUID(), name: "", arguments: "" };
      call.name += part.function?.name ?? "";
      call.arguments += part.function?.arguments ?? "";
    }
    if (choice?.finish_reason) finished = true;
  }
  if (!finished) throw new ServerError(CUT_OFF);
  for (const call of calls) if (call) yield { kind: "call", call };
};

export const ollamaChat = (base: string): Chat => async function* ({ model, messages, tools, contextToSet, think, json, signal }) {
  const body = await post(`${base}/api/chat`, {
    model, stream: true, ...toolDefinitions(tools),
    ...(contextToSet ? { options: { num_ctx: contextToSet } } : {}),
    ...(think !== undefined ? { think } : {}),
    ...(json ? { format: "json" } : {}),
    messages: messages.map((message) => message.role === "tool"
      ? { role: "tool", content: message.content, tool_name: message.name }
      : message.role === "assistant" && message.calls?.length
        ? { role: "assistant", content: message.content, tool_calls: message.calls.map((call) => ({
            function: { name: call.name, arguments: parsed(call.arguments) } })) }
        : { role: message.role, content: message.content }),
  }, signal);
  yield { kind: "open" };
  for await (const row of lines(body)) {
    const frame = JSON.parse(row) as Frame;
    if (frame.error) throw new ServerError(errorText(frame.error) ?? "Ollama failed");
    if (typeof frame.message?.content === "string" && frame.message.content) yield { kind: "text", text: frame.message.content };
    for (const { function: call } of frame.message?.tool_calls ?? []) {
      if (typeof call?.name === "string") {
        yield { kind: "call", call: { id: crypto.randomUUID(), name: call.name, arguments: JSON.stringify(call.arguments ?? {}) } };
      }
    }
    if (frame.done) return;
  }
  throw new ServerError(CUT_OFF);
};

/** Drops a leading `<think>…</think>`, which some servers leave in the reply's text. */
export function withoutThinking(emit: (text: string) => void) {
  const open = "<think>";
  const close = "</think>";
  let held = "";
  let state: "start" | "thinking" | "reply" = "start";
  return {
    push(text: string) {
      if (state === "reply") return emit(text);
      held += text;
      if (state === "start") {
        const start = held.trimStart();
        if (start.length < open.length && open.startsWith(start)) return;
        state = start.startsWith(open) ? "thinking" : "reply";
      }
      if (state === "thinking") {
        const end = held.indexOf(close);
        if (end < 0) return;
        state = "reply";
        held = held.slice(end + close.length).trimStart();
      }
      if (held) emit(held);
      held = "";
    },
    /** A reply that was only the start of a tag is text after all. */
    end() {
      if (state === "start" && held) emit(held);
    },
  };
}
