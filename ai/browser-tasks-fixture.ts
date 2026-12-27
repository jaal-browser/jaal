// check-browser-tasks.ts: scripted plans for the page patterns in
// engine/scripts/browser-task-site.ts, run through the real browser tools.
// Each plan is what a careful agent would do with the tools; a task fails
// when the tools can't do it. Every call is logged with its time and tokens.
import { appendFileSync } from "node:fs";
import { tokens } from "./browser-format";

type Call = (name: string, args: object) => Promise<string>;
type Sites = { a: string; b: string };

function refOf(page: string, name: string, role?: string) {
  // Snapshot lines, and diff lines that start with + or ~.
  const ref = page.split("\n").map(line => /^[+~]?\s*(e\d+) (\S+) (".*?")/.exec(line))
    .find(match => match && JSON.parse(match[3]) === name && (!role || match[2] === role))?.[1];
  if (!ref) throw new Error(`No ${role ?? "element"} named ${JSON.stringify(name)}`);
  return ref;
}

function expectText(text: string, wanted: string, step: string) {
  if (!text.includes(wanted)) throw new Error(`${step}: expected ${JSON.stringify(wanted)} in ${JSON.stringify(text.slice(0, 300))}`);
}

const tabOf = (opened: string) => /^tab (\S+)/.exec(opened)?.[1] ?? "";

const tasks: Record<string, (call: Call, sites: Sites) => Promise<void>> = {
  // Follow a link to another site, then act on that site.
  async "cross-site"(call, { a }) {
    const opened = await call("open", { url: a + "/" });
    const tab = tabOf(opened);
    const docs = await call("act", { tab, actions: [{ type: "click", ref: refOf(opened, "Partner docs", "link") }] });
    expectText(docs, "Partner documentation", "after the cross-site click");
    const pricing = await call("act", { tab, actions: [{ type: "click", ref: refOf(docs, "Pricing", "link") }] });
    // A navigation's reply lists controls only; the page's words come from read.
    expectText(pricing, "/pricing", "the page the act reached");
    expectText(await call("read", { tab }), "Team plan", "on the second site");
  },
  // The act's reply should already hold results that arrive 700 ms later.
  async "slow-search"(call, { a }) {
    const opened = await call("open", { url: a + "/search" });
    const result = await call("act", { tab: tabOf(opened), actions: [
      { type: "fill", ref: refOf(opened, "Search products"), text: "mug" },
      { type: "press", ref: refOf(opened, "Search products"), key: "Enter" },
    ] });
    expectText(result, "Travel mug", "the act's reply");
  },
  async "confirm-dialog"(call, { a }) {
    const opened = await call("open", { url: a + "/drafts" });
    const tab = tabOf(opened);
    const clicked = await call("act", { tab, actions: [{ type: "click", ref: refOf(opened, "Delete draft", "button") }] });
    expectText(clicked, "Delete this draft?", "the dialog in the act's reply");
    const accepted = await call("act", { tab, actions: [{ type: "dialog", accept: true }] });
    expectText(accepted, "Draft deleted", "after accepting");
  },
  async "frame-form"(call, { a }) {
    const opened = await call("open", { url: a + "/embed" });
    const result = await call("act", { tab: tabOf(opened), actions: [
      { type: "fill", ref: refOf(opened, "Coupon code"), text: "SAVE5" },
      { type: "click", ref: refOf(opened, "Apply", "button") },
    ] });
    expectText(result, "Coupon SAVE5 applied", "the act's reply");
  },
  async combobox(call, { a }) {
    const opened = await call("open", { url: a + "/combobox" });
    const tab = tabOf(opened);
    const open = await call("act", { tab, actions: [{ type: "click", ref: refOf(opened, "Country", "combobox") }] });
    const picked = await call("act", { tab, actions: [{ type: "click", ref: refOf(open, "Canada", "option") }] });
    expectText(picked, "Shipping to Canada", "after picking");
  },
  // Google's search box is an input with role=combobox; a quantity is a
  // spinbutton.
  async "typed-choices"(call, { a }) {
    const opened = await call("open", { url: a + "/trip" });
    const result = await call("act", { tab: tabOf(opened), actions: [
      { type: "fill", ref: refOf(opened, "Destination", "combobox"), text: "Lisbon" },
      { type: "fill", ref: refOf(opened, "Guests", "spinbutton"), text: "3" },
      { type: "click", ref: refOf(opened, "Plan trip", "button") },
    ] });
    expectText(result, "Lisbon for 3", "the act's reply");
  },
  // jaal blocks mailto: in a thread's tab; the page must outlive the click.
  async "mail-link"(call, { a }) {
    const opened = await call("open", { url: a + "/contact" });
    const tab = tabOf(opened);
    await call("act", { tab, actions: [{ type: "click", ref: refOf(opened, "Email us", "link") }] });
    const called = await call("act", { tab, actions: [{ type: "click", ref: refOf(opened, "Request a call", "button") }] });
    expectText(called, "We'll call you", "after the blocked link");
  },
  // No read shows a filled code, card number or CVC. The tools never print
  // a text field's value, so this guards the engine's masking of the
  // fields' text children too.
  async secrets(call, { a }) {
    const opened = await call("open", { url: a + "/account" });
    const tab = tabOf(opened);
    const reads = [opened, await call("snapshot", { tab, mode: "full" }), await call("read", { tab }),
      ...await Promise.all(["482913", "4242", "737"].map(text => call("find", { tab, text })))];
    for (const secret of ["482913", "4242", "737"]) {
      // The page line's URL holds a random port.
      const shown = reads.some(text => text.split("\n").some(line => !/^\s*page /.test(line) && line.includes(secret)));
      if (shown) throw new Error(`A read shows the secret ${secret}`);
    }
  },
  // The thread's tab is in the background; it should still act focused.
  async focus(call, { a }) {
    const opened = await call("open", { url: a + "/focus" });
    const checked = await call("act", { tab: tabOf(opened), actions: [{ type: "click", ref: refOf(opened, "Check focus", "button") }] });
    expectText(checked, "Focused: yes", "the act's reply");
  },
  async "hover-menu"(call, { a }) {
    const opened = await call("open", { url: a + "/hover" });
    const tab = tabOf(opened);
    // The menu's label is plain text, which an interactive snapshot leaves out.
    const label = refOf(await call("find", { tab, text: "Account menu" }), "Account menu");
    const shown = await call("act", { tab, actions: [{ type: "hover", ref: label }] });
    const billing = await call("act", { tab, actions: [{ type: "click", ref: refOf(shown, "Billing", "link") }] });
    expectText(billing, "Billing", "after the menu link");
  },
  // A link with target=_blank: the new tab should belong to the thread.
  async "new-tab"(call, { a }) {
    const opened = await call("open", { url: a + "/popup" });
    const clicked = await call("act", { tab: tabOf(opened), actions: [{ type: "click", ref: refOf(opened, "Open receipt", "link") }] });
    const receipt = /tab (\S+)/.exec(clicked.split("\n").find(line => line.includes("opened tab")) ?? "")?.[1];
    if (!receipt) throw new Error(`The act's reply names no new tab: ${JSON.stringify(clicked.slice(0, 300))}`);
    expectText(await call("read", { tab: receipt }), "total $31.50", "the new tab");
  },
  // A third-party frame loading after the lease starts must not end it.
  async "third-party-frame"(call, { a }) {
    const opened = await call("open", { url: a + "/widgets" });
    const tab = tabOf(opened);
    await call("act", { tab, actions: [{ type: "click", ref: refOf(opened, "Load widget", "button") }] });
    const saved = await call("act", { tab, actions: [{ type: "click", ref: refOf(opened, "Save", "button") }] });
    expectText(saved, "Saved", "after the frame loaded");
  },
  // A link through another site's redirect that lands back on this site.
  async "redirect-back"(call, { a }) {
    const opened = await call("open", { url: a + "/" });
    const tab = tabOf(opened);
    await call("act", { tab, actions: [{ type: "click", ref: refOf(opened, "Pricing via partner", "link") }] });
    expectText(await call("read", { tab }), "Team plan", "after the redirect");
  },
  async "back"(call, { a }) {
    const opened = await call("open", { url: a + "/" });
    const tab = tabOf(opened);
    await call("act", { tab, actions: [{ type: "click", ref: refOf(opened, "Shop search", "link") }] });
    expectText(await call("act", { tab, actions: [{ type: "back" }] }), "Task fixture", "after going back");
  },
  async "long-list"(call, { a }) {
    const opened = await call("open", { url: a + "/list" });
    const tab = tabOf(opened);
    // A list of plain text only shows in a full snapshot.
    const list = refOf(await call("snapshot", { tab, mode: "full" }), "Members", "list");
    for (let step = 0; step < 12; step++) {
      const found = await call("find", { tab, text: "Member 150" });
      if (found.includes("Member 150")) return;
      await call("act", { tab, actions: [{ type: "scroll", ref: list, delta_x: 0, delta_y: 600 }] });
    }
    throw new Error("Member 150 never appeared");
  },
  async shadow(call, { a }) {
    const opened = await call("open", { url: a + "/shadow" });
    const result = await call("act", { tab: tabOf(opened), actions: [{ type: "click", ref: refOf(opened, "Save settings", "button") }] });
    expectText(result, "Settings saved", "the act's reply");
  },
  async big(call, { a }) {
    const opened = await call("open", { url: a + "/big" });
    const tab = tabOf(opened);
    const add = refOf(await call("find", { tab, text: "Add 1200" }), "Add 1200", "button");
    expectText(await call("act", { tab, actions: [{ type: "click", ref: add }] }), "Cart: product 1200", "the act's reply");
  },
};

// What waits for the user. check-browser-tasks.ts answers each card by
// clicking it, so these run once. They need ASKING_ABI.
const asking: typeof tasks = {
  // Two tabs on one site: the first saves 1.2 s after its click, while the
  // agent works in the second. The check denies that write.
  async "late-write"(call, { a }) {
    const opened = await call("open", { url: a + "/notes" });
    const first = tabOf(opened);
    const other = await call("open", { url: a + "/focus" });
    await call("act", { tab: first, actions: [{ type: "click", ref: refOf(opened, "Save later", "button") }] });
    const used = await call("act", { tab: tabOf(other), actions: [{ type: "click", ref: refOf(other, "Check focus", "button") }] });
    expectText(used, "Focused: yes", "the second tab while the first one saves");
    const after = await call("act", { tab: first, actions: [{ type: "wait", text: "Not saved" }] });
    expectText(after, "Not saved", "the first tab after the denial");
  },
  async "held-download"(call, { a }) {
    const opened = await call("open", { url: a + "/files" });
    const got = await call("act", { tab: tabOf(opened), actions: [{ type: "click", ref: refOf(opened, "Get report", "link") }] });
    expectText(got, "approval: approved", "the act's reply");
  },
  async "refused-program"(call, { a }) {
    const opened = await call("open", { url: a + "/files" });
    const got = await call("act", { tab: tabOf(opened), actions: [{ type: "click", ref: refOf(opened, "Get installer", "link") }] });
    expectText(got, "download refused", "the act's reply");
  },
  async "cancelled-upload"(call, { a }) {
    const opened = await call("open", { url: a + "/files" });
    const tab = tabOf(opened);
    const asked = await call("act", { tab, actions: [{ type: "click", ref: refOf(opened, "Attach a file", "button") }] })
      .catch(error => String(error));
    expectText(asked, "The user denied the browser request", "the act's reply");
    expectText(await call("snapshot", { tab, mode: "full" }), "No file attached", "the page after the denial");
  },
};

/// The engine ABI minors that brought held files and named a new tab's opener.
export const ASKING_ABI = 31;
const OPENER_ABI = 30;

/** The engine's ABI minor, from the UI log's first lines. */
export function engineAbiMinor(uiLog: string) {
  return Number(/engine ABI 1\.(\d+)/.exec(uiLog)?.[1] ?? 0);
}

/// Tasks no engine can do yet, with the issue for each.
export const UNSUPPORTED: Record<string, string> = {
  "frame-form": "#217: the engine reads only the main frame",
};

// On engines before ASKING_ABI a navigation to another site in the leased tab,
// even in a frame or a redirect, crashes the engine, so there those tasks run
// once every other task has had all its rounds. The check runner stops a
// check at 180 s, so no new round starts after `budget` ms.
export async function runTaskRounds(
  call: (name: string, args: object) => Promise<{ isError?: boolean; text: string }>,
  sites: Sites,
  log: string,
  rounds: number,
  budget: number,
  abi: number,
) {
  const started = performance.now();
  const lines: string[] = [];
  const crossing = ["third-party-frame", "redirect-back", "cross-site"];
  const supported = Object.keys(tasks)
    .filter(name => !Object.hasOwn(UNSUPPORTED, name) && (name !== "new-tab" || abi >= OPENER_ABI));
  const groups = abi >= ASKING_ABI ? [supported]
    : [supported.filter(name => !crossing.includes(name)), crossing];
  if (abi >= ASKING_ABI) lines.push(...await runBrowserTasks(call, sites, log, 1, asking));
  for (const names of groups) {
    for (let round = 1; round <= rounds && performance.now() - started < budget; round++) {
      lines.push(...await runBrowserTasks(call, sites, log, round,
        Object.fromEntries(names.map(name => [name, tasks[name]]))));
    }
  }
  return lines;
}

/** Runs the plans and returns one summary line per task. */
async function runBrowserTasks(
  call: (name: string, args: object) => Promise<{ isError?: boolean; text: string }>,
  sites: Sites,
  log: string,
  round: number,
  plans: typeof tasks,
) {
  const lines: string[] = [];
  for (const [name, plan] of Object.entries(plans)) {
    let calls = 0;
    const timed: Call = async (tool, args) => {
      const start = performance.now();
      const result = await call(tool, args);
      const ms = Math.round(performance.now() - start);
      calls++;
      appendFileSync(log, JSON.stringify({
        round, task: name, tool, ms, tokens: tokens(result.text), error: !!result.isError, args,
        text: result.text.slice(0, 400),
      }) + "\n");
      if (result.isError) throw new Error(`${tool} failed: ${result.text.slice(0, 200)}`);
      return result.text;
    };
    const start = performance.now();
    let error = "";
    try {
      await plan(timed, sites);
    } catch (caught) {
      error = caught instanceof Error ? caught.message : String(caught);
    }
    const ms = Math.round(performance.now() - start);
    appendFileSync(log, JSON.stringify({ round, task: name, done: !error, ms, calls, error }) + "\n");
    lines.push(`${round} ${name}: ${error ? "FAIL " + error.slice(0, 160) : "PASS"} (${calls} calls, ${ms} ms)`);
  }
  return lines;
}
