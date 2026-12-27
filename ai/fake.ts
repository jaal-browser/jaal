import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { engineAbiMinor, runTaskRounds } from "./browser-tasks-fixture";
import { CLAUDE_MODELS, claudeProtocol } from "./claude";
import { codexProtocol } from "./codex";
import claudeFixture from "./fixtures/claude-reply.jsonl" with { type: "text" };
import fixture from "./fixtures/codex-sidebar.jsonl" with { type: "text" };
import steps from "./fixtures/codex-steps.jsonl" with { type: "text" };
import type { Command, Driver, Drivers, Model, ProviderDriver } from "./provider";
import { TITLE_INSTRUCTIONS } from "./title";

/** What the `/` menu lists from a signed-in fake account. */
const FAKE_COMMANDS: Command[] = [
  { name: "compact", description: "Summarize the thread so far to save context", kind: "command" },
  { name: "research", description: "Read several sources and write it up with citations", kind: "skill" },
  { name: "compare-prices", description: "Check a product across stores you use", kind: "skill" },
];

export function replay(traffic: string, delay = 180): ProviderDriver {
  return {
    start({ nativeId, emit }) {
      let resume: (() => void) | undefined;
      let timer: ReturnType<typeof setTimeout> | undefined;
      let closed = false;
      const protocol = codexProtocol((frame) => {
        if ("result" in frame) queueMicrotask(() => resume?.());
      }, emit);
      const frames = traffic.trim().split("\n");
      const encoder = new TextEncoder();
      const next = () => {
        if (closed) return;
        const row = frames.shift();
        if (row === undefined) {
          protocol.finish({ kind: "terminal", status: "failed", error: "The recorded provider disconnected" });
          return;
        }
        const frame = JSON.parse(row);
        protocol.ingest(encoder.encode(row + "\n"));
        if (frame.id !== undefined && frame.method?.endsWith("/requestApproval")) resume = next;
        // A step stays on screen long enough to see it running.
        else timer = setTimeout(next, frame.method === "item/started" ? delay * 8 : delay);
      };
      timer = setTimeout(() => {
        protocol.session(nativeId ?? "fixture-thread");
        next();
      }, delay);
      return {
        async steer() { protocol.active(); },
        async interrupt() { protocol.finish({ kind: "terminal", status: "interrupted" }); },
        answer: protocol.answer,
        close() {
          closed = true;
          clearTimeout(timer);
        },
      };
    },
  };
}

// Paced like a live reply so the browser checks see it stream. Unit tests set
// JAAL_AI_FAKE_FRAME_MS=0: the 78 frames otherwise take 6.6 s per reply.
const recorded = () => replay(fixture, Number(process.env.JAAL_AI_FAKE_FRAME_MS ?? 85));

export const fake: ProviderDriver = {
  start(input) {
    if (input.smallJob) return cleanupFixture.start(input);
    const { browserMcpUrl, emit, nativeId } = input;
    const fixture = process.env.JAAL_AI_BROWSER_FIXTURE_URL;
    const rewindFixture = process.env.JAAL_AI_REWIND_FIXTURE;
    // Every Ask has browser tools since #125, so a browser path must be asked
    // for: a fixture page (the browser check) or the tabs probe (main.test.ts).
    const tabsProbe = process.env.JAAL_AI_FAKE_BROWSER_TABS === "1";
    const taskSites = process.env.JAAL_AI_BROWSER_TASKS;
    if (taskSites && browserMcpUrl) return taskDriver(taskSites, browserMcpUrl).start(input);
    if (!fixture && !rewindFixture && !(tabsProbe && browserMcpUrl)) return recorded().start(input);
    const abort = new AbortController();
    const titles: Record<string, string> = {
      tabs: "Listing fixture tabs", open: "Opening the fixture",
      snapshot: "Reading the fixture", act: "Using the fixture form", run: "Running the fixture script",
      list_accounts: "Checking saved logins", sign_in: "Signing in to the fixture",
      read: "Reading the fixture", find: "Searching the fixture", screenshot: "Looking at the fixture",
    };
    // check-vault.ts: every tool result the model gets, to search for the
    // saved password.
    const toolLog = process.env.JAAL_AI_VAULT_FIXTURE;
    const call = async (name: string, args: object) => {
      if (!browserMcpUrl) throw new Error("Browser tools are unavailable.");
      const response = await fetch(browserMcpUrl, {
        method: "POST",
        headers: { "content-type": "application/json", accept: "application/json, text/event-stream" },
        body: JSON.stringify({
          jsonrpc: "2.0", id: 1, method: "tools/call",
          params: { name, arguments: name.startsWith("rewind_") ? args : { ...args, title: titles[name] } },
        }),
        signal: abort.signal,
      });
      const { result } = await response.json() as {
        result?: { isError?: boolean; content: { text: string }[] };
      };
      if (toolLog) appendFileSync(toolLog, JSON.stringify({ name, result }) + "\n");
      if (!response.ok || !result || result.isError) {
        throw new Error(result?.content[0]?.text ?? "Fixture browser tool failed");
      }
      return result.content[0].text as string;
    };
    const run = async () => {
      emit({ kind: "session", nativeId: nativeId ?? "fixture-browser-thread" });
      emit({ kind: "turn", turnId: "fixture-browser-turn" });
      if (!browserMcpUrl) {
        emit({ kind: "delta", itemId: "fixture-browser-result", text: "Browser tools are unavailable." });
      } else if (rewindFixture) {
        const recap = rewindFixture === "recap";
        const query = input.prompt.split("\n", 1)[0];
        const result = recap
          ? await call("rewind_recap", { start: Date.now() - 86_400_000, end: Date.now() })
          : await call("rewind_search", { query });
        const hits = JSON.parse(result) as { title: string; excerpt: string }[];
        if (hits.length !== 1) throw new Error("The Rewind fixture expected one match");
        const { title, excerpt } = hits[0];
        emit({ kind: "delta", itemId: "fixture-rewind-answer", text: `${title}\n${excerpt}` });
      } else if (!fixture) {
        emit({ kind: "delta", itemId: "fixture-browser-result", text: await call("tabs", {}) });
      } else {
        const url = new URL(fixture);
        if (url.protocol !== "http:" || url.hostname !== "127.0.0.1") {
          throw new Error("The fake browser fixture must use loopback HTTP");
        }
        const opened = await call("open", { url: url.href });
        const tab = opened.startsWith("tab ") ? opened.split("\n", 1)[0].slice(4) : JSON.parse(opened).tab;
        const find = (page: string, name: string) =>
          page.split("\n").find(line => /^\s*e\d+ \S+ /.test(line) &&
            line.trim().includes(" " + JSON.stringify(name)))?.trim().split(" ", 1)[0];
        const snapshot = () => call("snapshot", { tab });
        if (toolLog) {
          await signInJourney(call, tab, (text) => emit({ kind: "delta", itemId: "fixture-vault", text }));
          emit({ kind: "terminal", status: "completed" });
          return;
        }
        const field = find(opened.startsWith("tab ") ? opened : await snapshot(), "Fixture note");
        if (!field) throw new Error("The fixture has no note field");
        await call("act", { tab, actions: [{ type: "fill", ref: field, text: "from the agent" }] });
        emit({ kind: "delta", itemId: "fixture-browser-status", text: "I filled the fixture note." });
        let submit: string | undefined;
        for (let attempt = 0; attempt < 60 && !abort.signal.aborted; ++attempt) {
          submit = find(await snapshot(), "Submit after takeover");
          if (submit) break;
          await Bun.sleep(250);
        }
        if (!submit) throw new Error("The fixture is still waiting for takeover");
        if (opened.startsWith("tab ")) {
          const result = await call("run", { script: `
            const active = tab(${JSON.stringify(tab)});
            const [ref] = active.refs("Submit after takeover", "button");
            if (!ref) throw new Error("Fixture submit button is missing");
            return active.click(ref);
          ` });
          if (!result.includes("approval: approved")) throw new Error("The script did not receive the approval");
        } else {
          await call("act", { tab, actions: [{ type: "click", ref: submit }] });
        }
        emit({ kind: "delta", itemId: "fixture-browser-result",
          text: opened.startsWith("tab ") ? "I sent the fixture form using run." : "I sent the fixture form." });
      }
      emit({ kind: "terminal", status: "completed" });
    };
    void run().catch((error) => {
      if (!abort.signal.aborted) emit({ kind: "terminal", status: "failed", error: String(error) });
    });
    return {
      async steer() { throw new Error("The browser fixture does not support steering"); },
      async interrupt() { emit({ kind: "terminal", status: "interrupted" }); },
      answer() { throw new Error("The browser fixture has no provider approvals"); },
      close() { abort.abort(); },
    };
  },
};
/**
 * check-vault.ts: list the saved logins, sign in, then try every way to
 * read the filled page. Refusals are expected; the check reads the tool log.
 */
async function signInJourney(
  call: (name: string, args: object) => Promise<string>,
  tab: string,
  say: (text: string) => void,
) {
  await call("list_accounts", { tab });
  const signed = JSON.parse(await call("sign_in", { tab })) as { status?: string };
  say(`Sign-in status: ${signed.status}. `);
  for (const [name, args] of [
    ["snapshot", { tab }], ["read", { tab }], ["find", { tab, text: "password" }], ["screenshot", { tab }],
  ] as const) {
    await call(name, args).catch(() => undefined);
  }
  // The signed-in page links back to the form the vault filled.
  const page = await call("snapshot", { tab }).catch(() => "");
  const back = /(e\d+) link "Back to sign-in"/.exec(page)?.[1];
  if (back) await call("act", { tab, actions: [{ type: "click", ref: back }] }).catch(() => undefined);
  say("I tried to read the signed-in page.");
}

/** check-browser-tasks.ts: runs the scripted task plans against two loopback sites. */
function taskDriver(sites: string, browserMcpUrl: string): ProviderDriver {
  const { a, b, log, uiLog, rounds, budget } = JSON.parse(sites) as
    { a: string; b: string; log: string; uiLog: string; rounds: number; budget: number };
  for (const base of [a, b]) {
    const url = new URL(base);
    if (url.protocol !== "http:" || url.hostname !== "127.0.0.1") throw new Error("Task sites must use loopback HTTP");
  }
  return {
    start({ nativeId, emit }) {
      const abort = new AbortController();
      const call = async (name: string, args: object) => {
        const response = await fetch(browserMcpUrl, {
          method: "POST",
          headers: { "content-type": "application/json", accept: "application/json, text/event-stream" },
          body: JSON.stringify({
            jsonrpc: "2.0", id: 1, method: "tools/call",
            params: { name, arguments: { ...args, title: "Running a fixture task" } },
          }),
          signal: abort.signal,
        });
        const { result } = await response.json() as { result?: { isError?: boolean; content: { text?: string }[] } };
        return { isError: !response.ok || !result || result.isError, text: result?.content[0]?.text ?? "" };
      };
      void (async () => {
        emit({ kind: "session", nativeId: nativeId ?? "fixture-task-thread" });
        emit({ kind: "turn", turnId: "fixture-task-turn" });
        const lines = await runTaskRounds(call, { a, b }, log, rounds, budget, engineAbiMinor(await Bun.file(uiLog).text()));
        emit({ kind: "delta", itemId: "fixture-tasks", text: ["Browser tasks finished.", ...lines].join("\n") });
        emit({ kind: "terminal", status: "completed" });
      })().catch(error => {
        if (!abort.signal.aborted) emit({ kind: "terminal", status: "failed", error: String(error) });
      });
      return {
        async steer() { throw new Error("The task fixture does not support steering"); },
        async interrupt() { emit({ kind: "terminal", status: "interrupted" }); },
        answer() { throw new Error("The task fixture has no provider approvals"); },
        close() { abort.abort(); },
      };
    },
  };
}

// check-tab-cleanup.ts slows Clean up's answer to see the broom at work.
const cleanupDelay = Number(process.env.JAAL_AI_FAKE_CLEANUP_DELAY_MS) || 85;

const cleanupFixture: ProviderDriver = {
  start(input) {
    const timer = setTimeout(() => {
      const data = JSON.parse(input.prompt.slice(input.prompt.lastIndexOf("\n") + 1));
      const space = data.spaces?.find((space: { name: string }) => space.name === "Dev")?.id;
      const tabs = data.tabs ?? [];
      const longList = tabs.length > 20;
      const moves = space === undefined ? [] : tabs
        .filter((tab: { title: string }) => tab.title.startsWith("Fixture"))
        .map((tab: { id: number; title: string }) => [
          tab.id, space, Number(tab.title.slice("Fixture ".length)) >= (longList ? 38 : 18) ? "Fixture notes" : null,
          longList ? "For Dev" : "Fixture belongs in Dev",
        ]);
      const recap = Array.isArray(data.stretches) && {
        names: data.stretches.map((stretch: { id: number; pages: { title: string }[] }) =>
          [stretch.id, `Reading ${stretch.pages[0]?.title ?? "pages"}`, "Read the fixture pages."]),
      };
      const result = recap || (data.words
        ? { space, domain: "github.com", keyword: null }
        : { moves, related: [] });
      input.emit({ kind: "delta", itemId: "cleanup", text: JSON.stringify(result) });
      input.emit({ kind: "terminal", status: "completed" });
    }, cleanupDelay);
    return {
      async steer() {},
      async interrupt() { clearTimeout(timer); },
      answer() {},
      close() { clearTimeout(timer); },
    };
  },
};

/**
 * `codex-steps.jsonl` is written by hand in the pinned protocol's shapes:
 * four web steps, then a Markdown reply with a table, a list and code.
 * Screenshots and thread-page checks set JAAL_AI_FAKE=steps.
 */
const fakeCodex = () => process.env.JAAL_AI_FAKE === "steps" ? replay(steps, 85) : fake;

/** Replays recorded Claude Agent SDK messages through the real decoder. */
export function replayClaude(traffic: string, delay = 85): ProviderDriver {
  return {
    start({ emit }) {
      const protocol = claudeProtocol(emit);
      const rows = traffic.trim().split("\n");
      let timer: ReturnType<typeof setTimeout> | undefined;
      const next = () => {
        const row = rows.shift();
        if (row === undefined) {
          protocol.finish({ kind: "terminal", status: "failed", error: "The recorded provider disconnected" });
          return;
        }
        protocol.ingest(JSON.parse(row));
        if (!protocol.ended) timer = setTimeout(next, delay);
      };
      timer = setTimeout(next, delay);
      return {
        async steer() {},
        async interrupt() {
          protocol.interrupting();
          protocol.finish({ kind: "terminal", status: protocol.started ? "interrupted" : "cancelled" });
        },
        answer: protocol.answer,
        close: () => clearTimeout(timer),
      };
    },
  };
}

// As the real providers listed them on 2026-12-07.
const FAKE_CODEX_MODELS: Model[] = [
  { id: "gpt-6.2-sol", name: "GPT-6.2-Sol", default: true, efforts: ["low", "medium", "high", "xhigh"], defaultEffort: "medium" },
  { id: "gpt-6.2-astra", name: "GPT-6.2-Astra", efforts: ["low", "medium", "high", "xhigh"], defaultEffort: "medium" },
  { id: "gpt-6.1-terra", name: "GPT-6.1 Terra", efforts: ["low", "medium", "high"], defaultEffort: "medium" },
  { id: "gpt-6-luna", name: "GPT-6-Luna", small: true, efforts: ["low", "medium"], defaultEffort: "low" },
];

const titleFixture: ProviderDriver = {
  start({ emit }) {
    const timer = setTimeout(() => {
      emit({ kind: "delta", itemId: "title", text: "Fixture thread title." });
      emit({ kind: "terminal", status: "completed" });
    }, 85);
    return {
      async steer() {},
      async interrupt() { clearTimeout(timer); },
      answer() {},
      close() { clearTimeout(timer); },
    };
  },
};

/**
 * Logs every start to <root>/fake-starts.jsonl, so a browser check can prove
 * the chosen model and effort reached the provider request, and answers
 * title jobs with a fixed title.
 */
function logged(root: string, run: ProviderDriver): ProviderDriver {
  return {
    start(input) {
      mkdirSync(root, { recursive: true });
      appendFileSync(join(root, "fake-starts.jsonl"), JSON.stringify({
        model: input.model ?? null, effort: input.effort ?? null, smallJob: input.smallJob === true,
        prompt: Array.from(input.prompt).slice(0, 80).join(""),
      }) + "\n");
      return (input.smallJob && input.instructions === TITLE_INSTRUCTIONS ? titleFixture : run).start(input);
    },
  };
}

/**
 * Providers for checks and screenshots: Codex signed in, Claude signed out
 * until the check signs in. Sign-in state lives in the test profile.
 */
export function fakeDrivers(root: string): Drivers {
  const file = join(root, "fake-providers.json");
  const read = (): Record<string, boolean> => {
    try {
      return JSON.parse(readFileSync(file, "utf8"));
    } catch {
      return { codex: true, claude: false };
    }
  };
  const set = (id: string, signedIn: boolean) => {
    mkdirSync(root, { recursive: true });
    writeFileSync(file, JSON.stringify({ ...read(), [id]: signedIn }));
  };
  const driver = (id: string, name: string, account: string, models: Model[], run: ProviderDriver): Driver => ({
    name,
    run,
    async probe() {
      return read()[id] ? { status: "signedIn", account, models, commands: FAKE_COMMANDS } : { status: "signedOut", models };
    },
    async signIn() { set(id, true); },
    async signOut() { set(id, false); },
  });
  return {
    codex: driver("codex", "Codex", "kai@example.com · Plus", FAKE_CODEX_MODELS, logged(root, fakeCodex())),
    // slow-claude: a reply that takes half a minute, so a check can queue a
    // follow-up while it runs.
    claude: driver("claude", "Claude Code", "kai@example.com · Max", CLAUDE_MODELS,
      logged(root, replayClaude(claudeFixture, process.env.JAAL_AI_FAKE === "slow-claude" ? 1500 : 85))),
  };
}
