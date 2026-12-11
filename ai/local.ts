// Models on the user's own computer, through Ollama or LM Studio. Both are
// found on their default ports. A status check only reads their model lists.
import { loopDriver, type LoopOptions, type ReadyModel } from "./agent-loop";
import { ollamaChat, openAiChat, ServerError } from "./chat";
import type { Frame } from "./jsonl";
import { type Driver, type Model, pickModel, type ProbeResult, usageLimit } from "./provider";

/**
 * What jaal loads a model with when nothing else says. The servers' own
 * default is often 4,096 tokens, less than one page, and bigger costs memory.
 */
const CONTEXT = 16_384;
const NOT_RUNNING: ProbeResult = { status: "missing", models: [] };
const ACTION = "Local models need no account";

/** `OLLAMA_HOST` as Ollama reads it: a host, a port or an address. */
function ollamaBase(host = process.env.OLLAMA_HOST): string {
  const text = host?.trim();
  if (!text) return "http://127.0.0.1:11434";
  const scheme = /^https?:\/\//.test(text) ? text : `http://${text.startsWith(":") ? "127.0.0.1" : ""}${text}`;
  let url: URL;
  try {
    url = new URL(scheme);
  } catch {
    return "http://127.0.0.1:11434";
  }
  // 0.0.0.0 is where a server listens, not where it is.
  if (url.hostname === "0.0.0.0" || url.hostname === "[::]") url.hostname = "127.0.0.1";
  const named = /^https?:/.test(text) || /:\d+$/.test(text.replace(/\[.*\]/, ""));
  if (!named) url.port = "11434";
  return url.origin;
}

async function json(url: string, signal?: AbortSignal, body?: object): Promise<Frame> {
  const response = await fetch(url, {
    ...(body ? { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) } : {}),
    signal, timeout: false,
  });
  const value = await response.json().catch(() => ({})) as Frame;
  if (response.ok) return value;
  const error: unknown = typeof value.error === "string" ? value.error : value.error?.message;
  throw new ServerError(typeof error === "string" ? error : `The model server answered ${response.status}`, response.status);
}

const unreachable = (error: unknown) =>
  error instanceof Error && !(error instanceof ServerError) && "code" in error &&
  (error.code === "ConnectionRefused" || error.code === "ECONNREFUSED");

const failure = (name: string): LoopOptions["failure"] => (error, model) => {
  if (unreachable(error)) {
    return { kind: "terminal", status: "failed", errorKind: "provider", error: `${name} isn't running. Start it and try again.` };
  }
  if (error instanceof ServerError) {
    if (error.status === 429) return usageLimit(name, error.retryAfter ? Date.now() + error.retryAfter * 1_000 : undefined);
    if (error.status === 401) {
      return { kind: "terminal", status: "failed", errorKind: "auth", error: name === "Ollama"
        ? "This model runs on Ollama's servers. Run `ollama signin` in a terminal, then try again."
        : `${name} asks for an API token. Turn that off in its Developer page, then try again.` };
    }
    if (error.status === 404 && model) {
      return { kind: "terminal", status: "failed", errorKind: "provider", error: `${name} no longer has ${model}. Pick another model.` };
    }
  }
  return { kind: "terminal", status: "failed", errorKind: "provider", error: error instanceof Error ? error.message : String(error) };
};

type Sized = Model & { billions: number };

/** Marks the default and the small-jobs model, and drops the sizes used to pick them. */
function ranked(models: Sized[]): Model[] {
  // A cloud model sends the thread off this computer, so the user picks it.
  const here = models.filter((model) => !model.cloud);
  const main = here.find((model) => model.tools !== false) ?? here[0];
  // Below about 3 billion parameters a model rarely returns usable JSON.
  const bySize = [...here].sort((a, b) => a.billions - b.billions);
  const small = bySize.find((model) => model.billions >= 3) ?? bySize.at(-1);
  return models.map(({ billions: _, ...model }) => ({
    ...model, ...(model.id === main?.id ? { default: true } : {}), ...(model.id === small?.id ? { small: true } : {}),
  }));
}

/** "8.0B" and "770M" in billions. */
const billions = (text: unknown) => {
  const match = /^([\d.]+)\s*([BM])/i.exec(String(text ?? ""));
  return match ? Number(match[1]) / (match[2]!.toUpperCase() === "M" ? 1_000 : 1) : 0;
};

const localDriver = (name: string, run: Driver["run"], probe: Driver["probe"]): Driver => ({
  name, local: true, stateless: true, run,
  probe: () => probe().catch((error) => {
    if (unreachable(error) || (error instanceof Error && error.name === "TimeoutError")) return NOT_RUNNING;
    throw error;
  }),
  signIn: async () => { throw new Error(ACTION); },
  signOut: async () => { throw new Error(ACTION); },
});

const PROBE_MS = 10_000;

function ollamaFacts(show: Frame) {
  const info = (show.model_info ?? {}) as Frame;
  const max = Number(info[`${info["general.architecture"]}.context_length`]) || undefined;
  const capabilities = Array.isArray(show.capabilities) ? show.capabilities as string[] : [];
  const levels = Array.isArray(show.thinking?.values) ? show.thinking.values as unknown[] : [];
  return {
    max, cloud: typeof show.remote_model === "string" && show.remote_model !== "",
    chat: capabilities.includes("completion"), tools: capabilities.includes("tools"), thinks: capabilities.includes("thinking"),
    efforts: levels.filter((level): level is string => typeof level === "string"),
    canStopThinking: !levels.length || levels.includes(false),
    defaultEffort: typeof show.thinking?.default === "string" ? show.thinking.default as string : undefined,
    configured: Number(/^\s*num_ctx\s+(\d+)/m.exec(String(show.parameters ?? ""))?.[1]) || undefined,
  };
}

export function ollama(base = ollamaBase()): Driver {
  const loaded = async (id: string, signal: AbortSignal): Promise<number> => {
    const { models } = await json(`${base}/api/ps`, signal);
    return Number((models as Frame[] ?? []).find((model) => model.model === id || model.name === id)?.context_length) || 0;
  };
  const probe = async (): Promise<ProbeResult> => {
    const signal = AbortSignal.timeout(PROBE_MS);
    const { models: tags } = await json(`${base}/api/tags`, signal);
    const models = (await Promise.all((tags as Frame[] ?? []).map(async (tag): Promise<Sized | undefined> => {
      const id = String(tag.model ?? tag.name);
      // One model Ollama can't describe must not hide the others. It is left
      // out: it could be one that answers from Ollama's servers.
      const show = await json(`${base}/api/show`, signal, { model: id }).catch(() => undefined);
      if (!show) return undefined;
      const facts = ollamaFacts(show);
      if (!facts.chat) return undefined;
      const context = facts.cloud ? facts.max : facts.configured ?? Math.min(facts.max ?? CONTEXT, CONTEXT);
      return {
        id, name: id.replace(/:latest$/, ""), billions: billions(tag.details?.parameter_size),
        ...(context ? { context } : {}), ...(facts.cloud ? { cloud: true } : {}), ...(facts.tools ? {} : { tools: false }),
        ...(facts.efforts.length ? { efforts: facts.efforts } : {}),
        ...(facts.defaultEffort ? { defaultEffort: facts.defaultEffort } : {}),
      };
    }))).filter((model) => model !== undefined);
    return { status: "signedIn", models: ranked(models), ...(models.length ? {} : { detail: "No models yet. Run `ollama pull` with a model's name." }) };
  };
  const ready: LoopOptions["ready"] = async ({ model, effort, smallJob }, signal): Promise<ReadyModel> => {
    const models = model ? [] : (await probe()).models;
    const id = model || pickModel(models, "", smallJob);
    if (!id) throw new ServerError(models.length
      ? "Your Ollama models all run on Ollama's servers. Pick one to use it."
      : "Ollama has no models yet. Run `ollama pull` with a model's name.");
    const [show, running] = await Promise.all([json(`${base}/api/show`, signal, { model: id }), loaded(id, signal)]);
    const facts = ollamaFacts(show);
    // Asking for the size it already runs with avoids loading it again.
    const wanted = facts.configured ?? Math.max(CONTEXT, running);
    const context = facts.cloud ? facts.max ?? CONTEXT : Math.min(wanted, facts.max ?? wanted);
    const think = !facts.thinks ? undefined
      : smallJob ? (facts.canStopThinking ? false : facts.efforts[0])
        : effort && facts.efforts.includes(effort) ? effort : undefined;
    return { id, context, tools: facts.tools, think, ...(facts.cloud ? {} : { contextToSet: context }) };
  };
  return localDriver("Ollama", loopDriver({ chat: ollamaChat(base), ready, failure: failure("Ollama") }), probe);
}

export function lmStudio(base = "http://127.0.0.1:1234"): Driver {
  const list = async (signal?: AbortSignal): Promise<Frame[]> => {
    const { models } = await json(`${base}/api/v1/models`, signal);
    if (!Array.isArray(models)) throw new ServerError("jaal needs LM Studio 0.4 or newer");
    return (models as Frame[]).filter((model) => model.type === "llm");
  };
  const running = (model: Frame) => (model.loaded_instances as Frame[] | undefined)?.[0];
  const contextOf = (model: Frame) =>
    Number(running(model)?.config?.context_length) || Math.min(Number(model.max_context_length) || CONTEXT, CONTEXT);
  const probe = async (): Promise<ProbeResult> => {
    const found = await list(AbortSignal.timeout(PROBE_MS)).catch((error) => {
      // Another program can own this port.
      if (error instanceof ServerError && error.status === 404) return undefined;
      throw error;
    });
    if (!found) return NOT_RUNNING;
    const models = found.map((model): Sized => ({
      id: String(model.key), name: String(model.display_name ?? model.key), billions: billions(model.params_string),
      context: contextOf(model), ...(model.capabilities?.trained_for_tool_use ? {} : { tools: false }),
    }));
    return { status: "signedIn", models: ranked(models), ...(models.length ? {} : { detail: "No models yet. Download one in LM Studio." }) };
  };
  // What jaal loaded itself. LM Studio keeps such a model until someone unloads it.
  const ours = new Set<string>();
  // A title and a reply can want the same model at once.
  const loading = new Map<string, Promise<string>>();
  const load = (key: string, context_length: number) => {
    const earlier = loading.get(key);
    if (earlier) return earlier;
    const started = (async () => {
      // An earlier load can have finished since the caller read the list.
      const now = (await list()).find((model) => model.key === key);
      const instance = now && running(now)?.id as string | undefined;
      if (instance) return instance;
      const answer = await json(`${base}/api/v1/models/load`, undefined, { model: key, context_length });
      const loaded = String(answer.instance_id ?? key);
      ours.add(loaded);
      return loaded;
    })().finally(() => loading.delete(key));
    loading.set(key, started);
    return started;
  };
  const ready: LoopOptions["ready"] = async ({ model, smallJob }, signal): Promise<ReadyModel> => {
    const models = await list(signal);
    const id = model || pickModel((await probe()).models, "", smallJob);
    const found = models.find((item) => item.key === id);
    if (!found) throw new ServerError(id ? `LM Studio no longer has ${id}` : "LM Studio has no models yet. Download one first.", id ? 404 : undefined);
    const context = contextOf(found);
    const using = running(found)?.id as string | undefined ?? await load(id, context);
    signal.throwIfAborted();
    return { id: using, context, tools: found.capabilities?.trained_for_tool_use === true };
  };
  return {
    ...localDriver("LM Studio", loopDriver({ chat: openAiChat(`${base}/v1`), ready, failure: failure("LM Studio") }), probe),
    close() {
      for (const instance_id of ours) {
        void json(`${base}/api/v1/models/unload`, AbortSignal.timeout(PROBE_MS), { instance_id }).catch(() => {});
      }
      ours.clear();
    },
  };
}
