import { expect, test } from "bun:test";
import { browserToolHandler, browserTools } from "./browser-tools";
import { tokens, type Node } from "./browser-format";
import { fixtureTree, fixtures } from "./browser-budget-fixtures";

const title = "Drive fixture";
const tab = "1";
const limits = [60, 60, 150, 220, 80, 60, 60, 60, 80, 50];
test("fixed tool descriptions and schemas fit their token budgets", () => {
  for (const [index, tool] of browserTools.entries()) {
    expect(tokens(tool.description)).toBeLessThanOrEqual(limits[index]);
  }
  expect(tokens(JSON.stringify(browserTools))).toBeLessThanOrEqual(1500);
});

function ref(text: string, name: string) {
  const line = text.split("\n").find(line => /^\s*e\d+ /.test(line) && line.includes(JSON.stringify(name)));
  if (!line) throw new Error("Missing ref for " + name);
  return line.trim().split(" ", 1)[0];
}

test("scripted browser journeys fit the budget", async () => {
  const all: number[] = [];
  const baseline = process.env.JAAL_PLAYWRIGHT_BUDGET
    ? await Bun.file(process.env.JAAL_PLAYWRIGHT_BUDGET).json() as Record<string, number>
    : undefined;
  for (const fixture of fixtures) {
    let state = fixture.start;
    let document = 1;
    let index = 0;
    let checked = false;
    const call = browserToolHandler(async request => {
      const step = fixture.steps[index];
      if (request.method === "open") return { ...fixtureTree(state, document), tab };
      if (request.method === "snapshot" || request.method === "read" || request.method === "find") {
        return fixtureTree(state, document, checked);
      }
      if (request.method !== step.method) throw new Error("Expected " + step.method + ", got " + request.method);
      if (request.method === "sign_in") {
        state = step.next!;
        document++;
        return { status: "signed_in" };
      }
      if (request.method !== "act") throw new Error("Unexpected browser call");
      const known = fixtureTree(state, document).nodes;
      const actionNames = request.actions.map(action => [action.type, known.find(node => node.ref === action.ref)?.name]);
      expect(actionNames).toEqual([
        ...Object.keys(step.fill ?? {}).map(name => ["fill", name]),
        ...(step.click ? [["click", step.click]] : []),
      ]);
      expect(request.actions.filter(action => action.type === "fill").map(action => action.text))
        .toEqual(Object.values(step.fill ?? {}));
      if (step.click === "Enable weekly summary") checked = true;
      if (step.next) {
        state = step.next;
        document++;
      }
      if (fixture.id === "F1") {
        return {
          diffs: request.actions.slice(0, -1).map(() => ({})),
          stopped: "approval_required", approval: "approved",
        };
      }
      return { diffs: request.actions.map(() => ({})) };
    });
    const counts: number[] = [];
    async function invoke(method: string, args: object, shows: string) {
      const result = await call(method, { title, ...args });
      expect("isError" in result && result.isError).toBe(false);
      const text = result.content[0]?.text;
      expect(text).toContain(shows);
      // Freeze the two runtime fields before measuring the replay.
      const stable = text!.replace(/(<\/?page )[a-f0-9]{8}>/g, (_match, marker) => marker + "01234567>")
        .replace(/(settled: (?:true|false) · )\d+ ms/, (_match, label) => label + "100 ms");
      counts.push(tokens(stable));
      return text!;
    }
    let page = await invoke("open", { url: "http://127.0.0.1:38419/" + state }, "tab 1");
    if (fixture.id === "F3") expect(page).toContain("Member 1-5");
    for (const [i, step] of fixture.steps.entries()) {
      index = i;
      if (step.method === "act") {
        const actions = Object.entries(step.fill ?? {}).map(([name, text]) => ({ type: "fill", ref: ref(page, name), text }));
        const batch = [...actions, ...(step.click ? [{ type: "click", ref: ref(page, step.click) }] : [])];
        const result = await invoke("act", { tab, actions: batch }, step.shows);
        if (step.next) page = result;
        if (fixture.id === "F3") expect(page).toContain(`Member ${i + 2}-5`);
      } else {
        await invoke(step.method, { tab, ...(step.text && { text: step.text }) }, step.shows);
        if (step.method === "sign_in") page = await invoke("snapshot", { tab }, "Save settings");
      }
    }
    expect(counts.length).toBeLessThanOrEqual(fixture.limit);
    all.push(...counts);
    const total = counts.reduce((a, b) => a + b, 0);
    console.log(fixture.id, counts.join(" + "), "=", total);
    if (baseline) expect(total * 2).toBeLessThanOrEqual(baseline[fixture.id]);
  }
  all.sort((a, b) => a - b);
  expect(all[Math.ceil(all.length / 2) - 1]).toBeLessThanOrEqual(600);
  expect(all[Math.ceil(all.length * 0.9) - 1]).toBeLessThanOrEqual(1600);
});

test("scoped reads, find, and snapshots respect budgets without returning editable values", async () => {
  const nodes: Node[] = [
    { ref: "e1", role: "textbox", name: "Password", password: true, value: "secret", children: ["e2"] },
    { ref: "e2", role: "StaticText", name: "secret" },
    { ref: "e3", role: "heading", name: "Find this text" },
    ...Array.from({ length: 250 }, (_, i) => ({
      ref: "e" + (i + 4), role: "StaticText", name: "Find this " + i + " 😃".repeat(75),
    })),
  ];
  const call = browserToolHandler(async () => ({ nodes }));
  async function output(method: string, args: object) {
    return (await call(method, { title, tab, ...args })).content[0]!.text!;
  }
  expect(await output("snapshot", { within: "e1" })).toContain('e1 textbox "Password" password');
  expect(await output("snapshot", { within: "e2", mode: "full" })).not.toContain("secret");
  const page = await output("snapshot", { mode: "full", max_bytes: 300 });
  expect(Buffer.byteLength(page)).toBeLessThanOrEqual(300);
  expect(page).toContain("more nodes");
  const first = await output("read", {});
  expect(first).not.toContain("secret");
  expect(tokens(first)).toBeLessThanOrEqual(2000);
  const from = Number(first.match(/Read from=(\d+)/)?.[1]);
  expect(from).toBeGreaterThan(0);
  expect(await output("read", { from })).not.toContain("# Find this text");
  const found = await output("find", { text: "find this" });
  expect(found).toContain("more matches");
  expect(tokens(found)).toBeLessThanOrEqual(300);
  expect(await output("find", { text: "secret" })).toBe("No matches.");
});

test("a wait in a batch holds until late results show, then reports one net change", async () => {
  const box = { ref: "e1", role: "searchbox", name: "Search" };
  let pressed = 0;
  let samples = 0;
  const sent: string[][] = [];
  const call = browserToolHandler(async request => {
    if (request.method === "act") {
      sent.push(request.actions.map(action => action.type));
      pressed = samples;
      return { diffs: request.actions.map(() => ({})) };
    }
    samples++;
    // Results arrive on the fifth sample after Enter, as from a slow search API.
    const results = pressed && samples - pressed >= 5 ? [{ ref: "e9", role: "link", name: "Travel mug" }] : [];
    return { nodes: [box, ...results] };
  });
  await call("snapshot", { title, tab });
  const result = await call("act", { title, tab, actions: [
    { type: "fill", ref: "e1", text: "mug" }, { type: "press", ref: "e1", key: "Enter" },
    { type: "wait", text: "travel mug" },
  ] });
  const text = result.content[0]?.text ?? "";
  expect(sent).toEqual([["fill", "press"]]);
  expect(text).toContain('ok wait "travel mug"');
  expect(text).toContain('+ e9 link "Travel mug"');
  expect(text).toContain("settled: true");
});

test("a wait for text that never shows stops the batch", async () => {
  const sent: string[][] = [];
  const call = browserToolHandler(async request => {
    if (request.method === "act") {
      sent.push(request.actions.map(action => action.type));
      return { diffs: request.actions.map(() => ({})) };
    }
    return { nodes: [{ ref: "e1", role: "button", name: "Load" }] };
  });
  await call("snapshot", { title, tab });
  const result = await call("act", { title, tab, actions: [
    { type: "wait", text: "Never shown" }, { type: "click", ref: "e1" },
  ] });
  expect(result.content[0]?.text).toContain("stopped: wait_timed_out");
  expect(sent).toEqual([]);
}, 10_000);

test.each([1, 2])("a wait outlasts a question the user answers during read %i", async asked => {
  let reads = -1;
  const call = browserToolHandler(async () => {
    const waited = ++reads === asked;
    if (waited) await Bun.sleep(5_300);
    // The page shows the answer a moment after the user gave it.
    return { nodes: [{ ref: "e1", role: "StaticText", name: reads > asked ? "Not saved" : "Saving" }],
      ...(waited && { waited }) };
  });
  await call("snapshot", { title, tab });
  const result = await call("act", { title, tab, actions: [{ type: "wait", text: "Not saved" }] });
  expect(result.content[0]?.text).toContain('ok wait "Not saved"');
}, 10_000);

test("acts return only the settled change across the batch", async () => {
  const button = { ref: "e1", role: "button", name: "Run" };
  const status = { ref: "e2", role: "heading", name: "Starting" };
  const transient = { ref: "e3", role: "heading", name: "Intermediate" };
  const final = { ...status, name: "Finished" };
  const untouched = Array.from({ length: 10 }, (_, index) => ({
    ref: "e" + (index + 4), role: "link", name: "Unchanged link " + index,
  }));
  let samples = 0;
  const call = browserToolHandler(async request => {
    if (request.method === "act") {
      return { diffs: [{ upsert: [transient] }, { removed: ["e3"] }] };
    }
    const state = [status, { ...status, name: "Updating" }][samples++] ?? final;
    return { nodes: [button, state, ...untouched] };
  });
  await call("snapshot", { title, tab });
  const result = await call("act", { title, tab, actions: [
    { type: "click", ref: "e1" }, { type: "click", ref: "e1" },
  ] });
  const text = result.content[0]?.text;
  expect(text).toContain("settled: true");
  expect(text).toContain('~ e2 heading "Finished"');
  expect(text).not.toContain("Intermediate");
  expect(text).not.toContain("Unchanged link");
  expect(samples).toBe(4);
});

test("a dialog the click opens stops the batch and shows its message as page text", async () => {
  const sent: Record<string, unknown>[][] = [];
  let open = false;
  const call = browserToolHandler(async request => {
    if (request.method === "act") {
      sent.push(request.actions);
      if (request.actions[0]?.type === "dialog") {
        open = false;
        return { diffs: [{}] };
      }
      open = true;
      return { diffs: [], stopped: "dialog",
        dialog: { type: "confirm", message: "Delete this draft?", origin: "https://drafts.example" } };
    }
    return open ? { nodes: [], dialog: { type: "confirm", message: "Delete this draft?" } }
      : { nodes: [{ ref: "e1", role: "button", name: "Delete draft" },
        sent.length < 2 ? { ref: "e2", role: "StaticText", name: "One draft" }
          : { ref: "e3", role: "StaticText", name: "Draft deleted" }] };
  });
  await call("snapshot", { title, tab });
  const clicked = (await call("act", { title, tab, actions: [{ type: "click", ref: "e1" }] })).content[0]?.text ?? "";
  expect(clicked).toContain("stopped: dialog");
  const marked = /<page (\w+)>\ndialog confirm "Delete this draft\?" \(drafts\.example\)\n<\/page \1>/.test(clicked);
  expect(marked).toBe(true);
  expect((await call("snapshot", { title, tab })).content[0]?.text).toContain('dialog confirm "Delete this draft?"');
  const answered = (await call("act", { title, tab, actions: [{ type: "dialog", accept: true }] })).content[0]?.text;
  expect(sent.at(-1)).toEqual([{ type: "dialog", ref: "", accept: true }]);
  expect(answered).toContain("ok dialog accepted");
  expect(answered).toContain('StaticText "Draft deleted"');
});

// Closing a list of options removes more lines than the page has left, so the
// reply is the whole page. It must still say what the click did.
test("a whole-page reply keeps the text the action changed", async () => {
  const country = { ref: "e1", role: "combobox", name: "Country" };
  const intro = { ref: "e2", role: "StaticText", name: "Where should we ship?" };
  const options = Array.from({ length: 20 }, (_, i) => ({ ref: `e${i + 10}`, role: "option", name: `Country ${i}` }));
  let picked = false;
  const call = browserToolHandler(async request => {
    if (request.method === "act") {
      picked = true;
      return { diffs: [{}] };
    }
    return { nodes: picked ? [country, intro, { ref: "e3", role: "StaticText", name: "Shipping to Canada" }]
      : [country, intro, ...options] };
  });
  await call("snapshot", { title, tab });
  const reply = (await call("act", { title, tab, actions: [{ type: "click", ref: "e10" }] })).content[0]?.text;
  expect(reply).toContain("\nsnapshot\n");
  expect(reply).toContain('StaticText "Shipping to Canada"');
  expect(reply).not.toContain("Where should we ship?");
});

test("a dialog answer needs accept, and only threads' act offers it", async () => {
  const call = browserToolHandler(async () => ({ diffs: [] }));
  const result = await call("act", { title, tab, actions: [{ type: "dialog" }] });
  expect(result.isError).toBe(true);
  const act = browserTools.find(tool => tool.name === "act");
  expect(JSON.stringify(act)).toContain('"const":"dialog"');
  expect(JSON.stringify(act)).toContain('"const":"hover"');
});

test("links show where they lead, as a path on the page's own site", async () => {
  const call = browserToolHandler(async () => ({
    url: "https://shop.example/", nodes: [
      { ref: "e1", role: "RootWebArea", name: "Shop", children: ["e2", "e3"] },
      { ref: "e2", role: "link", name: "Pricing", url: "https://shop.example/pricing?plan=team" },
      { ref: "e3", role: "link", name: "Docs", url: "https://docs.example.org/start" },
    ],
  }));
  const text = (await call("snapshot", { title, tab })).content[0]?.text ?? "";
  expect(text).toContain('e2 link "Pricing" → /pricing?…');
  expect(text).not.toContain("plan=team");
  expect(text).toContain('e3 link "Docs" → docs.example.org/start');
});

test("a click that leads to another site replies with the new site's page", async () => {
  let left = false;
  const call = browserToolHandler(async request => {
    if (request.method === "act") {
      left = true;
      return { diffs: [], stopped: "left_site" };
    }
    return left
      ? { url: "https://docs.example.org/", nodes: [
        { ref: "e7", role: "RootWebArea", name: "Partner docs", children: ["e8"] },
        { ref: "e8", role: "heading", name: "Partner documentation", level: 1 },
      ] }
      : { url: "https://shop.example/", nodes: [
        { ref: "e1", role: "RootWebArea", name: "Shop", children: ["e2"] },
        { ref: "e2", role: "link", name: "Partner docs", url: "https://docs.example.org/" },
      ] };
  });
  await call("snapshot", { title, tab });
  const text = (await call("act", { title, tab, actions: [{ type: "click", ref: "e2" }] })).content[0]?.text ?? "";
  expect(text).toContain("stopped: left_site");
  expect(text).toContain("snapshot · navigated");
  expect(text).toContain('e8 heading "Partner documentation"');
});

test("an act's reply shows text the action changed, like a status message", async () => {
  let saved = false;
  const call = browserToolHandler(async request => {
    if (request.method === "act") {
      saved = true;
      return { diffs: [{}] };
    }
    return { nodes: [
      { ref: "e1", role: "main", name: "", children: ["e2", "e3"] },
      { ref: "e2", role: "button", name: "Save settings" },
      { ref: "e3", role: "paragraph", name: saved ? "Settings saved" : "" },
    ] };
  });
  await call("snapshot", { title, tab });
  const text = (await call("act", { title, tab, actions: [{ type: "click", ref: "e2" }] })).content[0]?.text ?? "";
  expect(text).toContain('paragraph "Settings saved"');
});

test("an engine that settles on DOM quiet needs no sampling after an act", async () => {
  const methods: string[] = [];
  const call = browserToolHandler(async request => {
    methods.push(request.method);
    if (request.method === "act") {
      return { settle: "dom", diffs: [{ upsert: [{ ref: "e3", role: "paragraph", name: "Settings saved" }], removed: [] }] };
    }
    return { nodes: [
      { ref: "e1", role: "main", name: "", children: ["e2"] },
      { ref: "e2", role: "button", name: "Save settings" },
    ] };
  });
  await call("snapshot", { title, tab });
  const text = (await call("act", { title, tab, actions: [{ type: "click", ref: "e2" }] })).content[0]?.text ?? "";
  expect(methods).toEqual(["snapshot", "act"]);
  expect(text).toContain("settled: true");
});

test("a click whose lease followed it to another site shows the new page", async () => {
  let moved = false;
  const call = browserToolHandler(async request => {
    if (request.method === "act") {
      moved = true;
      return { diffs: [], stopped: "site_changed", settle: "dom", navigation_blocked: "file" };
    }
    return moved
      ? { url: "https://docs.example.org/", nodes: [{ ref: "e9", role: "RootWebArea", name: "Docs", children: [] }] }
      : { url: "https://shop.example/", nodes: [
        { ref: "e1", role: "RootWebArea", name: "Shop", children: ["e2"] },
        { ref: "e2", role: "link", name: "Docs", url: "https://docs.example.org/" },
      ] };
  });
  await call("snapshot", { title, tab });
  const text = (await call("act", { title, tab, actions: [{ type: "click", ref: "e2" }] })).content[0]?.text ?? "";
  expect(text).toContain("stopped: site_changed");
  expect(text).toContain("navigation blocked: file: URLs");
  expect(text).toContain('page "Docs" "https://docs.example.org/"');
});

test("a form jaal can't read says it wasn't sent", async () => {
  const call = browserToolHandler(async request => request.method === "act"
    ? { diffs: [], settle: "dom", navigation_blocked: "form" }
    : { nodes: [{ ref: "e1", role: "button", name: "Upload" }] });
  await call("snapshot", { title, tab });
  const text = (await call("act", { title, tab, actions: [{ type: "click", ref: "e1" }] })).content[0]?.text ?? "";
  expect(text).toContain("form not sent: jaal can't show the user what it sends");
});

test.each([
  ["download", "download refused: jaal saves no programs for agents"],
  ["upload", "no files given: jaal can't ask the user for a folder"],
])("a refused %s says why", async (blocked, why) => {
  const call = browserToolHandler(async request => request.method === "act"
    ? { diffs: [], settle: "dom", navigation_blocked: blocked }
    : { nodes: [{ ref: "e1", role: "button", name: "Get it" }] });
  await call("snapshot", { title, tab });
  const text = (await call("act", { title, tab, actions: [{ type: "click", ref: "e1" }] })).content[0]?.text ?? "";
  expect(text).toContain(why);
  expect(text).not.toContain("URLs");
});

test("a batch that fails after a wait still says which actions ran", async () => {
  const button = { ref: "e1", role: "button", name: "Place order" };
  let acts = 0;
  const call = browserToolHandler(async request => {
    if (request.method !== "act") return { nodes: [button, { ref: "e2", role: "heading", name: "Confirmed" }] };
    if (++acts === 2) throw new Error("The user denied the browser request");
    return { diffs: request.actions.map(() => ({})) };
  });
  await call("snapshot", { title, tab });
  const result = await call("act", { title, tab, actions: [
    { type: "click", ref: "e1" }, { type: "wait", text: "Confirmed" }, { type: "click", ref: "e1" },
  ] });
  expect(result.content[0]?.text).toContain("ok click e1");
  expect(result.content[0]?.text).toContain("stopped: The user denied the browser request");
});

test("a later part the browser blocks still says which actions ran", async () => {
  let acts = 0;
  const call = browserToolHandler(async request => {
    if (request.method !== "act") return { nodes: [{ ref: "e1", role: "button", name: "Save" }] };
    return ++acts === 2 ? { diffs: [], stopped: "page_blocked" } : { diffs: request.actions.map(() => ({})) };
  });
  await call("snapshot", { title, tab });
  const result = await call("act", { title, tab, actions: [
    { type: "click", ref: "e1" }, { type: "wait", text: "Save" }, { type: "click", ref: "e1" },
  ] });
  expect(result.content[0]?.text).toStartWith("Browser action blocked (page_blocked)");
  expect(result.content[0]?.text).toContain("ok click e1");
});

test("a read names a tab that a click alongside it opened", async () => {
  const call = browserToolHandler(async () => ({ nodes: [{ ref: "e1", role: "heading", name: "Orders" }], opened: ["7"] }));
  const result = await call("read", { title, tab });
  expect(result.content).toHaveLength(1);
  expect(result.content[0]?.text).toContain("opened tab 7");
});
