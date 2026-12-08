// Adapted from T3 Code's CodexAdapterV2 and app-server protocol.
// See third_party/t3code for the revision and license.
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { type Frame, jsonLines, line } from "./jsonl";
import type { Model, ProbeResult, ProviderDriver, ProviderEvent } from "./provider";

export function codexExecutable(): string {
  const native = Bun.which("codex.exe");
  if (native) return native;
  if (process.platform !== "win32") {
    const installed = Bun.which("codex");
    if (installed) return installed;
  }
  const shim = Bun.which("codex.cmd");
  if (shim) {
    const packages = join(dirname(shim), "node_modules", "@openai", "codex");
    const arch = process.arch === "arm64" ? "aarch64" : "x86_64";
    const triple = arch + "-pc-windows-msvc";
    const candidates = [
      join(packages, "node_modules", "@openai", "codex-win32-" + process.arch),
      join(packages, "..", "codex-win32-" + process.arch),
      packages,
    ].flatMap((root) => ["bin", "codex"].map((folder) =>
      join(root, "vendor", triple, folder, "codex.exe")));
    const executable = candidates.find(existsSync);
    if (executable) return executable;
  }
  throw new Error("Install Codex and run codex login to use Ask.");
}

const host = (url: unknown) => {
  try {
    return new URL(String(url)).host.replace(/^www\./, "");
  } catch {
    return "";
  }
};
const clip = (text: string, length = 72) =>
  text.length > length ? text.slice(0, length - 1).trimEnd() + "…" : text;

/**
 * One quiet line for a Codex item, in the past tense once it finishes.
 * Messages, reasoning and Codex's own bookkeeping items are not steps.
 */
export function codexStep(item: Frame, done: boolean): { title: string; url?: string } | undefined {
  switch (item.type) {
    case "webSearch": {
      const action = item.action ?? {};
      const url = typeof action.url === "string" ? action.url : undefined;
      if (action.type === "openPage" && url) return { title: `${done ? "Read" : "Reading"} ${host(url)}`, url };
      if (action.type === "findInPage" && url) {
        return { title: clip(`Looked for “${action.pattern ?? ""}” on ${host(url)}`), url };
      }
      const query = action.query ?? item.query;
      return { title: query ? clip(`Searched for “${query}”`) : "Searching the web" };
    }
    case "commandExecution":
      return { title: clip(`${done ? "Ran" : "Running"} ${String(item.command ?? "a command")}`) };
    case "fileChange": {
      const count = Array.isArray(item.changes) ? item.changes.length : 0;
      return { title: `${done ? "Changed" : "Changing"} ${count === 1 ? "a file" : `${count || ""} files`.trim()}` };
    }
    case "mcpToolCall":
      return { title: clip(`${item.server}: ${item.tool}`) };
    case "dynamicToolCall":
      return { title: clip(String(item.tool)) };
    default:
      return undefined;
  }
}

const STEP_STATUS: Record<string, "completed" | "failed"> = {
  completed: "completed", failed: "failed", declined: "failed", interrupted: "failed",
};

export function codexProtocol(write: (frame: Frame) => void, emit: (event: ProviderEvent) => void) {
  let sequence = 0;
  let terminal = false;
  let nativeId: string | undefined;
  let turnId: string | undefined;
  const approvals = new Map<string, string | number>();
  const pending = new Map<number, (frame: Frame) => void>();
  // Steps still running, so every way a turn ends settles them (T3's rule).
  const steps = new Map<string, { title: string; url?: string }>();
  const finish = (event: Extract<ProviderEvent, { kind: "terminal" }>) => {
    if (terminal) return;
    terminal = true;
    for (const [itemId, step] of steps) {
      emit({ kind: "tool", itemId, ...step, status: event.status === "completed" ? "completed" : "failed" });
    }
    steps.clear();
    emit(event);
    for (const resolve of pending.values()) resolve({ error: { message: "Codex turn ended" } });
    pending.clear();
    approvals.clear();
  };
  const request = async (method: string, params: Frame): Promise<Frame> => {
    if (terminal) throw new Error("Codex turn ended");
    const id = ++sequence;
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      const response = await new Promise<Frame>((resolve) => {
        pending.set(id, resolve);
        timer = setTimeout(() => resolve({ error: { message: method + " timed out" } }), 30_000);
        write({ id, method, params });
      });
      if (response.error) throw new Error(String(response.error.message));
      return response.result;
    } finally {
      clearTimeout(timer);
      pending.delete(id);
    }
  };
  const ingest = jsonLines((frame) => {
    const { id, method, params = {} } = frame;
    if (typeof method !== "string") {
      if (typeof id === "number") pending.get(id)?.(frame);
      return;
    }
    if (terminal) return;
    if (typeof id === "number" || typeof id === "string") {
      const command = method === "item/commandExecution/requestApproval";
      if ((command || method === "item/fileChange/requestApproval") && params.threadId === nativeId) {
        const requestId = JSON.stringify(id);
        approvals.set(requestId, id);
        emit({
          kind: "approval", requestId,
          title: command ? "Run a command?" : "Change files?",
          detail: String(params.command ?? params.reason ?? params.grantRoot ?? ""),
        });
      } else {
        write({ id, error: { code: -32601, message: "Request unavailable in jaal" } });
      }
      return;
    }
    if (params.threadId !== nativeId) return;
    if (method === "turn/started" && typeof params.turn?.id === "string") {
      const started: string = params.turn.id;
      turnId = started;
      emit({ kind: "turn", turnId: started });
    } else if (method === "item/agentMessage/delta" && params.turnId === turnId &&
               typeof params.delta === "string" && typeof params.itemId === "string") {
      emit({ kind: "delta", text: params.delta, itemId: params.itemId });
    } else if ((method === "item/started" || method === "item/completed") && params.turnId === turnId &&
               typeof params.item?.id === "string") {
      const done = method === "item/completed";
      const step = codexStep(params.item, done);
      if (!step) return;
      // Web searches carry no status; a finished item without one succeeded.
      const status = !done ? "running" : STEP_STATUS[params.item.status] === "failed" ? "failed" : "completed";
      if (done) steps.delete(params.item.id);
      else steps.set(params.item.id, step);
      emit({ kind: "tool", itemId: params.item.id, ...step, status });
    } else if (method === "serverRequest/resolved") {
      const requestId = JSON.stringify(params.requestId);
      if (approvals.delete(requestId)) emit({ kind: "resolved", requestId });
    } else if (method === "turn/completed" && params.turn?.id === turnId) {
      const status = params.turn.status;
      if (status === "completed" || status === "interrupted") finish({ kind: "terminal", status });
      else finish({ kind: "terminal", status: "failed", error: params.turn.error?.message ?? "Codex turn failed" });
    }
  });
  return {
    ingest, request, finish,
    session(id: string) {
      if (typeof id !== "string") throw new Error("Codex did not return a thread ID");
      nativeId = id;
      emit({ kind: "session", nativeId });
    },
    active() {
      if (!nativeId || !turnId) throw new Error("Codex is still starting");
      return { threadId: nativeId, turnId };
    },
    answer(requestId: string, accept: boolean) {
      const id = approvals.get(requestId);
      if (id === undefined) throw new Error("This approval has already been resolved");
      write({ id, result: { decision: accept ? "accept" : "decline" } });
      approvals.delete(requestId);
      emit({ kind: "resolved", requestId });
    },
  };
}

function codexEnvironment() {
  const env = { ...process.env };
  delete env.OPENAI_API_KEY;
  delete env.CODEX_API_KEY;
  delete env.CODEX_MANAGED_BY_NPM;
  return env;
}

function appServer(cwd: string, emit: (event: ProviderEvent) => void) {
  const proc = Bun.spawn([codexExecutable(), "app-server", "--stdio",
    "-c", "mcp_servers={}", "-c", 'approval_policy="on-request"',
    "-c", 'sandbox_mode="read-only"', "-c", 'model_provider="openai"'], {
    cwd, env: codexEnvironment(), stdin: "pipe", stdout: "pipe", stderr: "ignore", windowsHide: true,
  });
  const protocol = codexProtocol((frame) => {
    proc.stdin.write(line(frame));
    proc.stdin.flush();
  }, emit);
  const initialize = async () => {
    await protocol.request("initialize", { clientInfo: { name: "jaal", version: "0.1.0" } });
    proc.stdin.write(line({ method: "initialized" }));
    proc.stdin.flush();
  };
  return { proc, protocol, initialize };
}

/** Codex names its fast, cheap models this way, or says so in the description. */
const SMALL = /mini|nano|luna|affordable|simpler tasks|easier tasks/i;
const PLANS: Record<string, string> = { plus: "Plus", pro: "Pro", team: "Team", business: "Business", enterprise: "Enterprise", edu: "Edu", go: "Go", free: "Free" };

/** Reads the ChatGPT account and its models from app-server. Nothing is sent to a model. */
export async function codexProbe(): Promise<ProbeResult> {
  try {
    codexExecutable();
  } catch {
    return { status: "missing", detail: "Install Codex, then sign in with ChatGPT.", models: [] };
  }
  const { proc, protocol, initialize } = appServer(process.cwd(), () => {});
  const pump = (async () => {
    const reader = proc.stdout.getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      protocol.ingest(value);
    }
  })().catch(() => {});
  try {
    await initialize();
    const { account } = await protocol.request("account/read", { refreshToken: false });
    if (account?.type !== "chatgpt") return { status: "signedOut", models: [] };
    const plan = PLANS[account.planType];
    const listed = await protocol.request("model/list", {}).catch(() => ({ data: [] }));
    const models = (listed.data as Frame[] ?? []).filter((model) => !model.hidden && typeof model.id === "string")
      .map((model): Model => ({
        id: model.id,
        name: model.displayName || model.id,
        ...(model.isDefault ? { default: true } : {}),
        ...(SMALL.test(`${model.id} ${model.description ?? ""}`) ? { small: true } : {}),
      }));
    return { status: "signedIn", account: [account.email, plan].filter(Boolean).join(" · ") || undefined, models };
  } finally {
    proc.kill();
    await pump;
  }
}

async function codexCommand(args: string[], timeout: number) {
  const proc = Bun.spawn([codexExecutable(), ...args], {
    env: codexEnvironment(), stdin: "ignore", stdout: "ignore", stderr: "ignore", windowsHide: true,
  });
  const timer = setTimeout(() => proc.kill(), timeout);
  const code = await proc.exited;
  clearTimeout(timer);
  return code;
}

/** OpenAI's own `codex login`: it opens the browser and finishes on its localhost callback. */
export async function codexSignIn() {
  if (await codexCommand(["login"], 10 * 60_000) !== 0) throw new Error("Codex couldn't finish signing in. Try again.");
}

export async function codexSignOut() {
  if (await codexCommand(["logout"], 30_000) !== 0) throw new Error("Couldn't sign out of Codex.");
}

export const codex: ProviderDriver = {
  start({ cwd, prompt, nativeId, model, emit }) {
    const { proc, protocol, initialize } = appServer(cwd, emit);
    const fail = (error: unknown) => protocol.finish({
      kind: "terminal", status: "failed", error: error instanceof Error ? error.message : String(error),
    });
    const pump = async () => {
      const reader = proc.stdout.getReader();
      try {
        for (;;) {
          const { done, value } = await reader.read();
          if (done) break;
          protocol.ingest(value);
        }
        fail("Codex app-server disconnected");
      } catch (error) {
        fail(error);
      } finally {
        reader.releaseLock();
      }
    };
    void pump();
    let cancelled = false;
    const start = async () => {
      await initialize();
      const { account } = await protocol.request("account/read", { refreshToken: false });
      if (account?.type !== "chatgpt") throw new Error("Run codex login with ChatGPT to use Ask.");
      const options = { cwd, sandbox: "read-only", approvalPolicy: "on-request", ...(model ? { model } : {}) };
      const { thread } = nativeId
        ? await protocol.request("thread/resume", { ...options, threadId: nativeId })
        : await protocol.request("thread/start", options);
      if (cancelled) return;
      protocol.session(thread.id);
      await protocol.request("turn/start", {
        threadId: thread.id, input: [{ type: "text", text: prompt }],
      });
    };
    void start().catch(fail);
    return {
      async steer(text) {
        const { threadId, turnId } = protocol.active();
        await protocol.request("turn/steer", {
          threadId, expectedTurnId: turnId, input: [{ type: "text", text }],
        });
      },
      async interrupt() {
        let active;
        try {
          active = protocol.active();
        } catch {
          cancelled = true;
          protocol.finish({ kind: "terminal", status: "cancelled" });
          return;
        }
        await protocol.request("turn/interrupt", active);
      },
      answer: protocol.answer,
      close: () => proc.kill(),
    };
  },
};
