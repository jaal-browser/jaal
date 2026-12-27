import { rewindToolHandler, rewindTools, type RewindRequest } from "./rewind-tools";
import type { BrowserSandbox, HostCall, ScriptMemory } from "./browser-sandbox";
import { randomUUID } from "node:crypto";
import outsideBrowserTools from "./browser-tools.json";
import {
  actResult, applyEngineDiffs, changes, dialogOf, dialogResult, find, read, snapshot, snapshotData, tabsResult, tokens, tree,
  type Dialog,
} from "./browser-format";

type Action = { type: string; ref: string } & Record<string, unknown>;

// Where a fill's text would be, an outside agent may name a secret it set
// with `jaal secret`. Only the browser knows the value.
function isHandle(value: unknown) {
  return !!value && typeof value === "object" && Object.keys(value).length === 1 &&
    "secret" in value && typeof value.secret === "string" && /^[A-Za-z_][A-Za-z0-9_]{0,63}$/.test(value.secret);
}

export type BrowserRequest = { title: string } & (
  | { method: "tabs"; attach?: string; close?: string }
  | { method: "open"; url: string }
  | { method: "snapshot"; tab: string; mode?: "full" | "interactive"; within?: string; max_bytes?: number }
  | { method: "read"; tab: string; from?: number }
  | { method: "screenshot" | "list_accounts" | "request_takeover"; tab: string }
  | { method: "sign_in"; tab: string; hint?: string }
  | { method: "find"; tab: string; text: string }
  | { method: "act"; tab: string; actions: Action[] }
  | { method: "navigate"; tab: string; direction: "back" | "forward" });

const string = { type: "string" };
const number = { type: "number" };
const tab = { tab: string };
const title = { type: "string", minLength: 1, maxLength: 40 };

const refPattern = /^e[0-9]{1,20}$/;
// What the engine stopped besides a URL whose scheme it names.
const BLOCKED: Record<string, string> = {
  form: "form not sent: jaal can't show the user what it sends",
  download: "download refused: jaal saves no programs for agents, and no file it can't ask the user about",
  upload: "no files given: jaal can't ask the user for a folder or for lasting access to a file",
};
const maxActions = 20;
const snapshotOptions = {
  mode: { enum: ["interactive", "full"] },
  within: { type: "string", pattern: refPattern.source },
  max_bytes: { type: "integer", minimum: 256, maximum: 16_384 },
};
function object(properties: Record<string, unknown>) {
  return {
    type: "object", properties, required: Object.keys(properties), additionalProperties: false,
  };
}

const actionArguments = {
  click: {},
  hover: {},
  fill: { text: string },
  press: { key: string },
  select: { label: string },
  scroll: { delta_x: number, delta_y: number },
};

const historyAction = (type: string) => ({
  type: "object", properties: { type: { const: type } }, required: ["type"], additionalProperties: false,
});

const waitAction = {
  type: "object",
  properties: { type: { const: "wait" }, text: { type: "string", description: "Holds until this text shows, up to 5 s" } },
  required: ["type", "text"], additionalProperties: false,
};

const hoverAction = {
  type: "object", properties: { type: { const: "hover" }, ref: string }, required: ["type", "ref"], additionalProperties: false,
};

const dialogAction = {
  type: "object",
  properties: {
    type: { const: "dialog" }, accept: { type: "boolean" },
    text: { type: "string", description: "Prompt answer" },
  },
  required: ["type", "accept"], additionalProperties: false,
};

/// Threads' act also takes actions outside callers don't: waits, history
/// moves, hover and dialog answers.
function threadActions(tool: (typeof outsideBrowserTools)[number]) {
  if (tool.name !== "act") return tool;
  const actions = tool.inputSchema.properties.actions;
  if (!actions) return tool;
  return {
    ...tool,
    inputSchema: {
      ...tool.inputSchema,
      properties: {
        ...tool.inputSchema.properties,
        actions: { ...actions, items: { oneOf: [
          ...actions.items.oneOf, hoverAction, dialogAction, waitAction, historyAction("back"), historyAction("forward"),
        ] } },
      },
    },
  };
}

export const browserTools = [
  {
    name: "tabs",
    description: "List, attach or close finished background tabs you opened.",
    inputSchema: { ...object({ title, attach: string, close: string }), required: ["title"] },
  },
  ...outsideBrowserTools.filter(({ name }) => name !== "tabs" && name !== "sign_in" && name !== "request_takeover")
    .map(threadActions),
  { name: "list_accounts", description: "Saved logins here.", inputSchema: object({ title, ...tab }) },
  {
    name: "sign_in",
    description: "Sign in with a saved login.",
    inputSchema: { ...object({ title, ...tab, hint: string }), required: ["title", "tab"] },
  },
  { name: "request_takeover", description: "Hand this tab to the user.", inputSchema: object({ title, ...tab }) },
];

const runTool = {
  name: "run",
  description: "Combine dependent browser operations in one synchronous QuickJS script. Use tabs(), tab(id), open(url), signIn(tab), and takeover(tab, reason). open returns a tab with .page (the first snapshot). Close unneeded background tabs you opened with t.close(). Tabs support snapshot(options), act(actions), click(ref), fill({ref: text}), read(from), find(text), refs(text, role?), and wait(milliseconds). refs returns matching element IDs in page order. Other tab methods return text. Example: const t = open(url); t.click(t.refs('Details', 'link')[0]); return t.read(); Look up new refs after navigation in the same script. Use return to send a short result and state to keep JSON data in the thread. Site writes still wait for user approval in jaal.",
  inputSchema: object({
    title: { type: "string", minLength: 1, maxLength: 128 },
    script: { type: "string", minLength: 1, maxLength: 32_768 },
  }),
};

function record(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("Expected an object");
  }
  return value as Record<string, unknown>;
}

function exact(value: Record<string, unknown>, keys: string[]) {
  if (Object.keys(value).length !== keys.length || keys.some((key) => !Object.hasOwn(value, key))) {
    throw new Error("Unexpected browser tool arguments");
  }
}

export function parseBrowserTool(name: unknown, input: unknown, outside = false): BrowserRequest {
  const args = record(input ?? {});
  if (typeof args.title !== "string" || !args.title.trim() || Array.from(args.title).length > 40 ||
      /[\p{Cc}\p{Cf}]/u.test(args.title)) {
    throw new Error("Provide a tool title of up to 40 characters");
  }
  const title = args.title.trim();
  if (name === "tabs") {
    if (!outside && Object.hasOwn(args, "close")) {
      exact(args, ["title", "close"]);
      if (typeof args.close !== "string" || !args.close.trim() || args.close.length > 128) {
        throw new Error("Expected an agent tab ID");
      }
      return { method: name, title, close: args.close };
    }
    exact(args, Object.hasOwn(args, "attach") ? ["title", "attach"] : ["title"]);
    if (args.attach !== undefined && (typeof args.attach !== "string" ||
        !/^\d{1,10}:\d{1,10}$/.test(args.attach))) {
      throw new Error("Expected a tab ID from this space");
    }
    return typeof args.attach === "string" ? { method: name, title, attach: args.attach } :
      { method: name, title };
  }
  if (name === "open") {
    exact(args, ["title", "url"]);
    if (typeof args.url !== "string" || args.url.length > 8192) throw new Error("Invalid URL");
    const url = new URL(args.url);
    if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) {
      throw new Error("Expected an HTTP(S) URL without credentials");
    }
    return { method: name, title, url: url.href };
  }
  if (name !== "snapshot" && name !== "screenshot" && name !== "read" && name !== "find" &&
      name !== "sign_in" && name !== "list_accounts" && name !== "request_takeover" && name !== "act") {
    throw new Error("Unknown browser tool");
  }
  const optional = name === "snapshot" ? Object.keys(snapshotOptions) : name === "read" ? ["from"]
    : name === "sign_in" ? ["hint"] : [];
  exact(args, ["title", "tab", ...optional.filter(key => Object.hasOwn(args, key)),
    ...(name === "act" ? ["actions"] : name === "find" ? ["text"] : [])]);
  if (typeof args.tab !== "string" || !args.tab || args.tab.length > 128) {
    throw new Error("Invalid tab ID");
  }
  if (name === "find") {
    if (typeof args.text !== "string" || !args.text.trim() || args.text.length > 512) {
      throw new Error("Provide nonempty search text");
    }
    return { method: name, title, tab: args.tab, text: args.text };
  }
  if (name === "snapshot") {
    const { mode, within, max_bytes } = args;
    if (mode !== undefined && mode !== "full" && mode !== "interactive" ||
        within !== undefined && (typeof within !== "string" || !refPattern.test(within)) ||
        max_bytes !== undefined && (typeof max_bytes !== "number" || !Number.isInteger(max_bytes) ||
          max_bytes < snapshotOptions.max_bytes.minimum || max_bytes > snapshotOptions.max_bytes.maximum)) {
      throw new Error("Invalid snapshot options");
    }
    return { method: name, title, tab: args.tab, ...mode && { mode },
      ...typeof within === "string" && { within }, ...typeof max_bytes === "number" && { max_bytes } };
  }
  if (name === "read") {
    const { from } = args;
    if (from !== undefined && (typeof from !== "number" || !Number.isSafeInteger(from) || from < 0)) {
      throw new Error("Expected a nonnegative line offset");
    }
    return { method: name, title, tab: args.tab, ...typeof from === "number" && { from } };
  }
  if (name === "sign_in" && args.hint !== undefined) {
    if (typeof args.hint !== "string" || args.hint.length > 128 || /[\p{Cc}\p{Cf}]/u.test(args.hint)) {
      throw new Error("Provide a short account hint");
    }
    return { method: name, title, tab: args.tab, hint: args.hint };
  }
  if (name !== "act") return { method: name, title, tab: args.tab };
  if (!Array.isArray(args.actions) || args.actions.length < 1 || args.actions.length > maxActions) {
    throw new Error("Expected 1 to 20 browser actions");
  }
  const parsed = args.actions.map((input): Action => {
    const action = record(input);
    const { type, ref } = action;
    if (type === "back" || type === "forward") {
      exact(action, ["type"]);
      return { type, ref: "" };
    }
    if (type === "dialog") {
      exact(action, Object.hasOwn(action, "text") ? ["type", "accept", "text"] : ["type", "accept"]);
      if (typeof action.accept !== "boolean" ||
          action.text !== undefined && (typeof action.text !== "string" || action.text.length > 2000)) {
        throw new Error("Answer a dialog with accept and optional text");
      }
      return { type, ref: "", accept: action.accept, ...typeof action.text === "string" && { text: action.text } };
    }
    if (type === "wait") {
      exact(action, ["type", "text"]);
      if (typeof action.text !== "string" || !action.text.trim() || action.text.length > 200) {
        throw new Error("Wait for nonempty text of up to 200 characters");
      }
      return { type, ref: "", text: action.text };
    }
    if (typeof type !== "string" || !Object.hasOwn(actionArguments, type) ||
        typeof ref !== "string" || !refPattern.test(ref)) {
      throw new Error("Expected a supported action and an element ref");
    }
    const fields = actionArguments[type as keyof typeof actionArguments];
    exact(action, ["type", "ref", ...Object.keys(fields)]);
    for (const [key, schema] of Object.entries(fields)) {
      const value = action[key];
      if (outside && type === "fill" && isHandle(value)) continue;
      if (schema.type === "string" ? typeof value !== "string" || value.length > 64_000 :
        typeof value !== "number" || !Number.isFinite(value)) {
        throw new Error("Invalid action argument");
      }
    }
    return { ...action, type, ref };
  });
  if (Buffer.byteLength(JSON.stringify(parsed)) > 64 * 1024) {
    throw new Error("The action batch exceeds the browser's size limit");
  }
  return { method: name, title, tab: args.tab, actions: parsed };
}

type BrowserToolResult = {
  isError?: boolean;
  content: ({ type: "text"; text: string } | {
    type: "image"; mimeType: string; data: string; text?: never;
  })[];
};

const textResult = (text: string) => ({ content: [{ type: "text" as const, text }] });

const signInStatuses = new Set([
  "signed_in", "filled", "needs_code", "needs_user", "denied",
  "no_account", "no_signin_form", "wrong_site", "locked",
]);

function openedTabs(value: unknown) {
  const ids = value && typeof value === "object" && "opened" in value ? value.opened : undefined;
  return Array.isArray(ids) ? ids.filter((id): id is string => typeof id === "string") : [];
}

const clip = (value: unknown, limit: number) =>
  typeof value === "string" ? value.slice(0, limit) : "";

// The browser already strips secrets from these answers. This keeps only the
// documented fields, so nothing else the browser might add reaches the model.
function vaultResult(method: string, result: unknown): unknown {
  if (method === "list_accounts") {
    return (Array.isArray(result) ? result : []).slice(0, 50).map((item) => {
      const account = record(item);
      return {
        id: clip(account.id, 128), username: clip(account.username, 256),
        label: clip(account.label, 256), source: clip(account.source, 32),
      };
    });
  }
  const answer: Record<string, unknown> =
    result && typeof result === "object" && !Array.isArray(result) ? { ...result } : {};
  const status = signInStatuses.has(String(answer.status)) ? String(answer.status) : "needs_user";
  const account = answer.account && typeof answer.account === "object" ? record(answer.account) : undefined;
  return {
    status,
    ...(account && { account: { username: clip(account.username, 256), label: clip(account.label, 256) } }),
    ...(typeof answer.note === "string" && { note: clip(answer.note, 200) }),
  };
}

export function browserToolHandler(
  dispatch: (request: BrowserRequest) => Promise<unknown>,
  sandbox?: BrowserSandbox,
  lifetime = new AbortController().signal,
  memory: ScriptMemory = {},
  outside = false,
) {
  const pages = new Map<string, NonNullable<ReturnType<typeof tree>>>();
  const samples = new Map<string, NonNullable<ReturnType<typeof tree>>>();
  // Tabs whose last sample timed out with a snapshot still in flight. The
  // engine's tree may be newer than ours, so engine diffs can't be applied.
  const unsynced = new Set<string>();
  const pending = new Map<string, Promise<unknown>>();

  type Page = NonNullable<ReturnType<typeof tree>>;

  /// Samples the tab through its guarded queue until `done` accepts a sample
  /// or `limit` passes. Without `done`, waits for two samples within 1%.
  /// The browser holds a sample back while the user answers a question. A
  /// `patient` call waits for it, and its limit starts over after the answer.
  async function sampleTab(call: { tab: string; title: string }, previous: Page | undefined,
      limit: number, done?: (page: Page) => boolean, seen?: (value: unknown) => void, patient = !!done) {
    let start: number | undefined;
    let after: Page | undefined;
    let settled = false;
    let timedOut = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const deadline = patient ? undefined : new Promise<undefined>(resolve => {
      start = performance.now();
      timer = setTimeout(() => { timedOut = true; resolve(undefined); }, limit);
    });
    try {
      while (!timedOut) {
        let waited = false;
        const sample = dispatch({ method: "snapshot", tab: call.tab, title: call.title }).then(value => {
          seen?.(value);
          waited = !!value && typeof value === "object" && "waited" in value;
          // An open dialog blocks the page; the caller reports it.
          return dialogOf(value) ? undefined : tree(value);
        }, () => undefined);
        const next = await (deadline ? Promise.race([deadline, sample]) : sample);
        if (!next) break;
        if (start === undefined || (patient && waited)) start = performance.now();
        settled = done ? done(next) : !!previous && changes(previous, next) <= 0.01;
        previous = after = next;
        const left = limit - (performance.now() - start);
        if (settled || (patient && left <= 0)) break;
        await Bun.sleep(Math.min(100, Math.max(0, left)));
      }
    } finally {
      clearTimeout(timer);
    }
    if (timedOut) unsynced.add(call.tab);
    else unsynced.delete(call.tab);
    return { after, settled };
  }

  /// Runs an act batch. A `wait` action splits it: the actions before it run,
  /// then the tab is sampled until the text shows. The reply is one net diff.
  async function act(call: Extract<BrowserRequest, { method: "act" }>): Promise<BrowserToolResult> {
    const before = pages.get(call.tab);
    const start = performance.now();
    const outcomes: string[] = [];
    let after = samples.get(call.tab);
    let settled = false;
    // Tabs the page opened, which the browser put under this thread, and a
    // dialog the page opened.
    const opened = new Set<string>();
    let dialog: Dialog | undefined;
    const seen = (value: unknown) => {
      for (const id of openedTabs(value)) opened.add(id);
      dialog ??= dialogOf(value);
    };
    const segments: Action[][] = [[]];
    for (const action of call.actions) {
      if (["wait", "back", "forward"].includes(action.type)) segments.push([action], []);
      else segments[segments.length - 1].push(action);
    }
    for (const segment of segments.filter(segment => segment.length)) {
      if (segment[0].type === "wait") {
        const text = String(segment[0].text);
        const found = (page: Page) => find(page, text) !== "No matches.";
        ({ after, settled } = await sampleTab(call, after, 5000, found, seen));
        outcomes.push(settled ? `ok wait ${JSON.stringify(text)}` : "stopped: wait_timed_out");
        if (!settled) break;
        continue;
      }
      if (segment[0].type === "back" || segment[0].type === "forward") {
        const moved = await dispatch({ method: "navigate", tab: call.tab, title: call.title, direction: segment[0].type })
          .then(() => true, () => false);
        outcomes.push(moved ? `ok ${segment[0].type}` : `stopped: ${segment[0].type}_unavailable`);
        if (!moved) break;
        ({ after, settled } = await sampleTab(call, undefined, 5000, undefined, seen));
        continue;
      }
      let result: unknown;
      try {
        result = await dispatch({ ...call, actions: segment });
      } catch (error) {
        // Earlier parts of the batch ran, so the reply must say so: the
        // agent would repeat them after a bare error.
        if (!outcomes.length) throw error;
        outcomes.push(`stopped: ${(error instanceof Error ? error.message : String(error)).slice(0, 160)}`);
        after = undefined;
        break;
      }
      seen(result);
      if (!result || typeof result !== "object" || !("diffs" in result) || !Array.isArray(result.diffs)) {
        const text = JSON.stringify(result) ?? "null";
        return textResult([tokens(text) <= 500 ? text : "[? truncated]", ...outcomes].join("\n"));
      }
      outcomes.push(...segment.slice(0, result.diffs.length).map(action => action.type === "dialog"
        ? `ok dialog ${action.accept ? "accepted" : "dismissed"}` : `ok ${action.type} ${action.ref}`));
      const stop = "stopped" in result ? String(result.stopped) : "";
      if (stop === "Use sign_in") return { ...textResult(["Use sign_in", ...outcomes].join("\n")), isError: true };
      if (["page_blocked", "navigation_outside_grant", "unsupported_target"].includes(stop)) {
        return textResult([`Browser action blocked (${stop}). Do not try another route.`, ...outcomes].join("\n"));
      }
      const approved = "approval" in result && result.approval === "approved";
      // Engines before the dialog support time out while a dialog blocks the page.
      if (stop) outcomes.push(stop === "timed_out" ? "stopped: timed_out. The page may be showing a dialog. Ask the user to close it."
        : `stopped: ${stop}`);
      if (approved) outcomes.push("approval: approved");
      if (approved && "withheld" in result) outcomes.push(`another request: ${String(result.withheld).slice(0, 160)}`);
      if ("navigation_blocked" in result && typeof result.navigation_blocked === "string") {
        const blocked = result.navigation_blocked;
        outcomes.push(Object.hasOwn(BLOCKED, blocked) ? BLOCKED[blocked] : `navigation blocked: ${blocked.slice(0, 20)}: URLs`);
      }
      // A4 already waits for navigation before reporting its last action.
      // Sample the AX tree through the same guarded tab queue to detect late changes.
      const previous = !stop && after ? applyEngineDiffs(after, result.diffs) : undefined;
      // An engine that settles on DOM quiet read each diff once the page
      // stopped changing, so its diffs are the page. Older engines don't, so
      // the page is sampled until it holds still.
      if (!stop && after && previous && !unsynced.has(call.tab) && "settle" in result && result.settle === "dom") {
        const url = "url" in result && typeof result.url === "string" ? result.url : after.url;
        after = { ...after, ...previous, url };
        settled = true;
      // site_changed: the click led to another site and the lease followed
      // it (left_site: older engines, where the browser leases the tab
      // again). Either way the reply shows the new page.
      } else if (!stop || ["stale_ref", "site_changed", "left_site"].includes(stop) || approved) {
        ({ after, settled } = await sampleTab(call, previous, 5000, undefined, seen, approved));
      } else {
        after = undefined;
      }
      if (stop) break;
    }
    if (after && !dialog) {
      pages.set(call.tab, after);
      samples.set(call.tab, after);
    } else {
      samples.delete(call.tab);
      // The page behind a dialog is the one the model last read, so the
      // answer's reply can show what the answer changed.
      if (!dialog) pages.delete(call.tab);
    }
    outcomes.push(...Array.from(opened, id => `opened tab ${id}`));
    const elapsed = Math.round(performance.now() - start);
    if (dialog) {
      return textResult(dialogResult([...outcomes, `settled: false · ${elapsed} ms`].join("\n"), dialog));
    }
    return textResult(actResult(before, after, outcomes, elapsed, settled));
  }

  /// The browser names a new tab once, on the run's next reply, which can be
  /// a read of another tab that ran alongside the click.
  async function present(call: BrowserRequest): Promise<BrowserToolResult> {
    if (call.method === "act") return act(call);
    const result = await dispatch(call);
    if (call.method === "tabs" && call.close) {
      pages.delete(call.close);
      samples.delete(call.close);
      unsynced.delete(call.close);
    }
    const reply = answer(call, result);
    const opened = openedTabs(result).map(id => `opened tab ${id}`);
    const first = reply.content[0];
    if (first?.type === "text") first.text = [first.text, ...opened].join("\n");
    return reply;
  }

  function answer(call: Exclude<BrowserRequest, { method: "act" }>, result: unknown): BrowserToolResult {
    const dialog = dialogOf(result);
    if (dialog) return textResult(dialogResult("", dialog));
    if (call.method === "sign_in" || call.method === "list_accounts") result = vaultResult(call.method, result);
    if (call.method === "screenshot" && typeof result === "string") {
      return { content: [{ type: "image", mimeType: "image/png", data: result }] };
    }
    const page = tree(result);
    if (call.method === "open" && page?.tab) {
      page.url ??= call.url;
      pages.set(page.tab, page);
      samples.set(page.tab, page);
      return textResult(snapshot(page));
    }
    if (page && "tab" in call) {
      samples.set(call.tab, page);
      unsynced.delete(call.tab);
    }
    if (call.method === "snapshot" && page) {
      if (!call.within) pages.set(call.tab, page);
      return textResult(snapshot(page, call.mode, call.within, call.max_bytes));
    }
    if (call.method === "read" && page) return textResult(read(page, call.from ?? 0));
    if (call.method === "find" && page) return textResult(find(page, call.text));
    if (call.method === "tabs" && Array.isArray(result)) return textResult(tabsResult(result));
    if (call.method === "request_takeover") {
      pages.delete(call.tab);
      samples.delete(call.tab);
    }
    const text = JSON.stringify(result) ?? "null";
    const budget = call.method === "sign_in" ? 40 : call.method === "request_takeover" ? 60 : 500;
    return textResult(tokens(text) <= budget ? text : "[? truncated]");
  }

  async function fixed(name: unknown, input: unknown): Promise<BrowserToolResult> {
    try {
      const call = parseBrowserTool(name, input, outside);
      if (!("tab" in call) || call.method === "request_takeover" || call.method === "sign_in") {
        return await present(call);
      }
      const current = Promise.resolve(pending.get(call.tab)).catch(() => {}).then(() => present(call));
      pending.set(call.tab, current);
      try {
        return await current;
      } finally {
        if (pending.get(call.tab) === current) pending.delete(call.tab);
      }
    } catch (error) {
      const message = String(error);
      return { ...textResult(tokens(message) <= 60 ? message : "Browser tool failed."), isError: true };
    }
  }

  let running = false;
  return async (name: unknown, input: unknown): Promise<BrowserToolResult> => {
    if (name !== "run" || !sandbox) return fixed(name, input);
    if (running) return { ...textResult("A browser script is already running"), isError: true };
    running = true;
    try {
      const args = record(input);
      exact(args, ["title", "script"]);
      if (typeof args.title !== "string" || args.title.length > 128 || /[\p{Cc}\p{Cf}]/u.test(args.title)) {
        throw new Error("Provide a short, plain-text script title");
      }
      const label = Array.from(args.title.trim()).slice(0, 40).join("");
      const step = parseBrowserTool("tabs", { title: label }).title;
      if (typeof args.script !== "string" || !args.script.trim() ||
          args.script.includes("\0") || Buffer.byteLength(args.script) > 32_768) {
        throw new Error("Expected a script of up to 32 KiB");
      }
      const signal = AbortSignal.any([lifetime, AbortSignal.timeout(60_000)]);
      const result = await sandbox(args.script, signal, scriptHost(fixed, step, 64), memory);
      const value: unknown = JSON.parse(result);
      const text = typeof value === "string" ? value : result;
      return textResult(tokens(text) <= 1000 ? text : "[? browser script output exceeded 1000 tokens]");
    } catch (error) {
      return { ...textResult(error instanceof Error ? error.message : String(error)), isError: true };
    } finally {
      running = false;
    }
  };
}

/** A script's browser calls, each shown to the user as `step`. */
export function scriptHost(
  tool: (name: unknown, input: unknown) => Promise<BrowserToolResult>, step: string, limit: number,
): HostCall {
  let calls = 0;
  return async (method, input, active) => {
    if (++calls > limit) return { error: `Browser script reached its ${limit}-call limit` };
    const args = record(input);
    if (method === "wait") {
      exact(args, ["milliseconds"]);
      const ms = args.milliseconds;
      if (typeof ms !== "number" || !Number.isInteger(ms) || ms < 0 || ms > 2000) {
        return { error: "Use a wait between 0 and 2000 milliseconds" };
      }
      await Bun.sleep(ms);
      return { text: "" };
    }
    if (method === "request_takeover") {
      if (typeof args.reason !== "string" || args.reason.length > 128) return { error: "Invalid takeover reason" };
      delete args.reason;
    }
    active.throwIfAborted();
    const reply = await tool(method, { ...args, title: step });
    const text = reply.content[0]?.text;
    if (!text || reply.isError || text.startsWith("Browser action blocked (")) {
      return { error: text ?? "Browser call returned no text" };
    }
    return { text };
  };
}

export function serveBrowserTools(
  dispatch: (request: BrowserRequest | RewindRequest) => Promise<unknown>,
  sandbox?: BrowserSandbox,
  options: { observe?: (name: unknown, args: unknown, result: BrowserToolResult) => void; memory?: ScriptMemory; rewind?: (text: string) => void; browser?: boolean } = {},
) {
  const path = "/" + randomUUID();
  const controller = new AbortController();
  const call = browserToolHandler(dispatch, sandbox, controller.signal, options.memory);
  const rewind = options.rewind && rewindToolHandler(dispatch, options.rewind);
  const tools = [
    ...(options.browser === false ? [] : browserTools),
    ...(options.browser !== false && sandbox ? [runTool] : []),
    ...(rewind ? rewindTools : []),
  ];
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    maxRequestBodySize: 256 * 1024,
    idleTimeout: 0,
    async fetch(request) {
      if (new URL(request.url).pathname !== path || request.headers.has("origin") ||
          request.headers.get("host") !== server.url.host) {
        return new Response(null, { status: 404 });
      }
      if (request.method !== "POST") return new Response(null, { status: 405 });
      const data = await request.json().catch(() => null);
      const frame = typeof data === "object" && data !== null
        ? data as { id?: unknown; jsonrpc?: unknown; method?: unknown; params?: { name?: unknown; arguments?: unknown } }
        : null;
      const reply = (body: object) => Response.json({ jsonrpc: "2.0", id: frame?.id ?? null, ...body });
      if (!frame || frame.jsonrpc !== "2.0" || typeof frame.method !== "string") {
        return reply({ error: { code: -32600, message: "Invalid MCP request" } });
      }
      if (frame.id === undefined) return new Response(null, { status: 202 });
      switch (frame.method) {
        case "initialize":
          return reply({
            result: {
              protocolVersion: "2025-03-26",
              serverInfo: { name: "jaal", version: "1" },
              capabilities: { tools: {} },
            },
          });
        case "ping":
          return reply({ result: {} });
        case "tools/list":
          return reply({ result: { tools } });
        case "tools/call": {
          const name = frame.params?.name;
          const result = rewind && typeof name === "string" && rewindTools.some(tool => tool.name === name)
            ? await rewind(name, frame.params?.arguments)
            : options.browser === false
              ? { isError: true, content: [{ type: "text" as const, text: "Browser tool unavailable" }] }
              : await call(name, frame.params?.arguments);
          options.observe?.(frame.params?.name, frame.params?.arguments, result);
          return reply({ result });
        }
        default:
          return reply({ error: { code: -32601, message: "Unknown MCP method" } });
      }
    },
  });
  return { url: new URL(path, server.url).href, close: () => { controller.abort(); return server.stop(true); } };
}

class SignInRequired extends Error {}

export function normalizeBrowserToolResult(call: BrowserRequest, result: unknown): unknown {
  // Outside clients get the lines A4's snapshot shows, not the engine's whole
  // tree. In that tree a label's text comes before its field, with the field's name.
  const page = tree(result);
  if (call.method === "open" && page) return snapshotData(page);
  if (call.method === "snapshot" && page) return snapshotData(page, call.mode, call.within, call.max_bytes);
  if (call.method === "act" && result && typeof result === "object" && "stopped" in result) {
    if (result.stopped === "Use sign_in") throw new SignInRequired("Use sign_in");
    if (["page_blocked", "navigation_outside_grant", "unsupported_target"].includes(String(result.stopped))) {
      return { ...result, note: "This browser action is blocked. Do not try another route." };
    }
  }
  return result;
}
