// Opt-in model eval. Only synthetic fixture pages and prompts reach the provider.
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { browserSandbox } from "./browser-sandbox";
import { fixturePage, fixtures, fixtureTree } from "./browser-budget-fixtures";
import { serveBrowserTools } from "./browser-tools";
import { createCodex } from "./codex";
import type { ProviderEvent } from "./provider";

if (!process.argv.includes("--live-model")) throw new Error("Pass --live-model to use the signed-in Codex account");
const cwd = join(import.meta.dir, "../target/profiles/browser-run-eval");
mkdirSync(cwd, { recursive: true });
const sandbox = await browserSandbox(cwd);
if (!sandbox) throw new Error("Build the native debug QuickJS library first");
const codex = createCodex();
const tasks = [
  ["Fill each field with any dummy value and submit the form.", 2],
  ["Search for mugs, open the third result, and report its price.", 2],
  ["Collect all member names from all five pages. Report the full list.", 2],
  ["Use the fixture vault to sign in, enable the weekly summary and save settings.", 4],
] as const;

for (const [index, fixture] of fixtures.entries()) {
  const selected = process.argv.filter(arg => /^F[1-4]$/.test(arg));
  if (selected.length && !selected.includes(fixture.id)) continue;
  const [task, limit] = tasks[index];
  const start = fixtureTree(fixture.start, 1).url;
  let state = fixture.start;
  let document = 1;
  let checked = false;
  let foundPrice = false;
  let opened = false;
  const filled = new Set<string>();
  const calls: unknown[] = [];
  const server = serveBrowserTools(async request => {
    const page = fixtureTree(state, document, checked);
    if (request.method === "open") {
      if (request.url !== start) throw new Error("Only this fixture URL can be opened");
      opened = true;
      return { ...page, tab: "1" };
    }
    if (request.method === "tabs") {
      return opened ? [{ tab: "1", spaceTab: "1:1", title: fixturePage(state).heading, url: page.url }] : [];
    }
    if (!opened || !("tab" in request) || request.tab !== "1") throw new Error("Unknown fixture tab");
    if (request.method === "snapshot" || request.method === "read" || request.method === "find") {
      if (state === "product" && (request.method === "read" || request.method === "find")) foundPrice = true;
      return page;
    }
    if (request.method === "sign_in" && state === "login") {
      state = "settings";
      document++;
      return "Signed in";
    }
    if (request.method !== "act") throw new Error("Unexpected fixture action");
    const diffs = [];
    for (const action of request.actions) {
      const node = page.nodes.find(node => node.ref === action.ref);
      if (!node) throw new Error("Stale fixture ref");
      if (action.type === "fill" && node.role === "textbox" && typeof action.text === "string" && action.text.trim()) {
        filled.add(node.name);
      } else if (action.type === "click") {
        const control = fixturePage(state).controls?.find(control => control.name === node.name);
        if (control?.role === "checkbox") checked = !checked;
        else if (control?.next) {
          if (state === "form" && filled.size !== 8 || state === "shop" && !filled.has("Search") ||
              state === "settings" && !checked) {
            throw new Error("Fixture prerequisites were not met");
          }
          state = control.next;
          document++;
          diffs.push({});
          break;
        } else throw new Error("Unexpected fixture control");
      } else throw new Error("Unsupported fixture action");
      diffs.push({});
    }
    return state === "submitted" || state === "saved"
      ? { diffs, stopped: "approval_required", approval: "approved" } : { diffs };
  }, sandbox, {
    observe(name, args, result) {
      calls.push(name);
      if (process.argv.includes("--trace")) console.log(fixture.id, JSON.stringify({ name, args, result }));
    },
  });

  const finished = Promise.withResolvers<Extract<ProviderEvent, { kind: "terminal" }>>();
  let answer = "";
  const turn = codex.driver.start({
    cwd, nativeId: null, model: process.env.JAAL_RUN_EVAL_MODEL, browserMcpUrl: server.url,
    prompt: `Use jaal run for this synthetic browser fixture. Open ${start}. ${task}
Combine dependent operations inside a script, including ref lookup and reading results after navigation. Browser approval and vault steps are simulated by the fixture.`,
    emit(event) {
      if (event.kind === "terminal") finished.resolve(event);
      if (event.kind === "delta") answer += event.text;
      if (event.kind === "approval") finished.reject(new Error("An unexpected provider approval stopped the eval"));
    },
  });
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    const terminal = await Promise.race([finished.promise, new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(new Error("Model eval timed out")), 120_000);
    })]);
    const succeeded = [
      state === "submitted", state === "product" && (foundPrice || answer.includes("$18.00")) && answer.includes("18.00"),
      state === "table5" && Array.from({ length: 25 }, (_, i) => `Member ${Math.floor(i / 5) + 1}-${i % 5 + 1}`)
        .every(name => answer.includes(name)),
      state === "saved" && checked,
    ][index];
    console.log(fixture.id, JSON.stringify({ calls, limit, state, succeeded, terminal, answer }));
    if (terminal.status !== "completed" || !succeeded || !calls.includes("run") || calls.length > limit) process.exitCode = 1;
  } catch (error) {
    console.error(fixture.id, String(error));
    process.exitCode = 1;
  } finally {
    clearTimeout(timer);
    turn.close();
    await server.close();
  }
}
