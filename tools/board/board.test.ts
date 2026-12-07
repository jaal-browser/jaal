import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Board, type Item, checksState, parseWork, readWork, render } from "./board";

const item = (over: Partial<Item>): Item => ({
  title: "Real site favicons", area: "UI", model: "Sol", status: "working", now: "Draft PR up", updated: "2026-12-07T09:00:00Z", ...over,
});

const board = (items: Item[], over: Partial<Board> = {}): Board => ({
  generated: new Date("2026-12-07T10:00:00Z"),
  work: { items },
  open: [{ number: 75, title: "Show real favicons", branch: "ui/real-favicons", draft: true, updated: "2026-12-07T09:30:00Z", url: "https://github.com/jaal-browser/jaal/pull/75", checks: "failing" }],
  merged: [],
  runs: [{ workflow: "Engine (Windows)", title: "Engine (Windows)", branch: "main", status: "completed", conclusion: "success", started: "2026-12-07T05:00:00Z", ended: "2026-12-07T06:10:00Z", url: "https://github.com/jaal-browser/jaal/actions/runs/1" }],
  releases: [],
  laptop: { freeRam: 4e9, totalRam: 16e9, freeDisk: 100e9, totalDisk: 700e9, drive: "C:", worktrees: [] },
  ...over,
});

describe("work.json", () => {
  test("the committed list parses", () => {
    const work = parseWork(readFileSync(join(import.meta.dir, "work.json"), "utf8"));
    expect(work.items.length).toBeGreaterThan(0);
  });

  test("a typo in a status names the item and the allowed values", () => {
    const text = JSON.stringify({ items: [item({ status: "wip" as Item["status"] })] });
    expect(() => parseWork(text)).toThrow('"Real site favicons" has status "wip"; use one of queued, working, blocked, in review, merged, done');
  });

  test("an unknown area is refused", () => {
    expect(() => parseWork(JSON.stringify({ items: [item({ area: "docs" as Item["area"] })] }))).toThrow('has area "docs"');
  });

  test("needs takes a known kind and an ask", () => {
    const ok = item({ needs: { kind: "try", ask: "Open jaal Dev and try Ask" } });
    expect(parseWork(JSON.stringify({ items: [ok] })).items[0].needs).toEqual({ kind: "try", ask: "Open jaal Dev and try Ask" });
    const typo = item({ needs: { kind: "test" as "try", ask: "Try it" } });
    expect(() => parseWork(JSON.stringify({ items: [typo] }))).toThrow('"Real site favicons" has needs {"kind":"test","ask":"Try it"}; use { "kind": one of decide, try, review, unblock, "ask": "what to do" }');
    expect(() => parseWork(JSON.stringify({ items: [item({ needs: { kind: "decide", ask: "" } })] }))).toThrow("has needs");
  });
});

describe("local work file", () => {
  const seed = { items: [item({ title: "Seed item" })] };
  let dir: string;

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "jaal-board-"));
    writeFileSync(join(dir, "work.json"), JSON.stringify(seed));
  });

  afterEach(() => rmSync(dir, { recursive: true }));

  test("uses the seed until a local file exists, then uses the local list", () => {
    expect(readWork(dir)).toEqual(seed);
    const local = { items: [item({ title: "Local item" })] };
    writeFileSync(join(dir, "work.local.json"), JSON.stringify(local));
    expect(readWork(dir)).toEqual(local);
  });

  test("rejects a bad local item and names its file, title and allowed statuses", () => {
    const local = { items: [item({ title: "Local item", status: "wip" as Item["status"] })] };
    writeFileSync(join(dir, "work.local.json"), JSON.stringify(local));
    expect(() => readWork(dir)).toThrow('work.local.json: "Local item" has status "wip"; use one of queued, working, blocked, in review, merged, done');
  });
});

describe("checks state", () => {
  test("one failed check fails the PR even while others run", () => {
    expect(checksState([{ status: "COMPLETED", conclusion: "FAILURE" }, { status: "IN_PROGRESS", conclusion: "" }])).toBe("failing");
  });
  test("a check still in progress means running", () => {
    expect(checksState([{ status: "COMPLETED", conclusion: "SUCCESS" }, { status: "QUEUED", conclusion: "" }])).toBe("running");
  });
  test("all green passes, and no checks says so", () => {
    expect(checksState([{ status: "COMPLETED", conclusion: "SUCCESS" }])).toBe("passing");
    expect(checksState([])).toBe("none");
  });
});

describe("page", () => {
  // The HTML of one section, from its id to the next section, so a test can say where a row landed.
  const part = (html: string, id: string) => {
    const from = html.indexOf(`id="${id}"`);
    expect(from).toBeGreaterThan(-1);
    const next = html.indexOf("<section", from);
    return html.slice(from, next === -1 ? undefined : next);
  };

  test("sections come in priority order: needs you, blocked or failing, moving, done", () => {
    const html = render(board([item({})]));
    const order = ["needs", "trouble", "moving", "done"].map((id) => html.indexOf(`id="${id}"`));
    expect(order.every((at) => at > -1)).toBe(true);
    expect([...order].sort((a, b) => a - b)).toEqual(order);
    expect(html).toContain('<meta http-equiv="refresh" content="60">');
  });

  test("an item that needs the developer shows its ask under Needs you and nowhere else", () => {
    const mac = item({ title: "Mac port", area: "Mac", status: "blocked", now: "Waits on hardware", needs: { kind: "unblock", ask: "Plug an SSD into the Mac mini" } });
    const html = render(board([mac, item({ title: "Tab drag" })], { open: [] }));
    expect(part(html, "needs")).toContain("Unblock");
    expect(part(html, "needs")).toContain("Plug an SSD into the Mac mini");
    expect(part(html, "trouble")).not.toContain("Mac port");
    expect(part(html, "moving")).not.toContain("Mac port");
    expect(html).toContain("<title>1 need you · jaal work</title>");
  });

  test("a draft release asks to be published or deleted", () => {
    const html = render(board([], { releases: [{ tag: "private-alpha-1", name: "Private Alpha 1", draft: true, prerelease: true, date: "2026-12-07T09:00:00Z" }] }));
    expect(part(html, "needs")).toContain("Publish or delete the draft release Private Alpha 1");
  });

  test("with nothing to do the page says so", () => {
    const html = render(board([], { open: [] }));
    expect(part(html, "needs")).toContain("Nothing needs you right now.");
    expect(part(html, "trouble")).toContain("Nothing is blocked or failing.");
  });

  test("blocked work, failing PRs and failed builds share one section, with what blocked work waits on", () => {
    const failedRun = { workflow: "Engine (Windows)", title: "Engine (Windows)", branch: "main", status: "completed", conclusion: "failure", started: "2026-12-07T05:00:00Z", ended: "2026-12-07T06:10:00Z", url: "https://github.com/jaal-browser/jaal/actions/runs/2" };
    const html = render(board([item({ title: "Library redesign", status: "blocked", now: "Paused by request" })], { runs: [failedRun] }));
    const trouble = part(html, "trouble");
    expect(trouble).toContain("Library redesign");
    expect(trouble).toContain("Paused by request");
    expect(trouble).toContain("Engine (Windows) failed");
    expect(trouble).toContain("Show real favicons");
    expect(trouble).toContain("checks failing");
  });

  test("a moving item is one line: title, who and PR state, found by branch", () => {
    const html = render(board([item({ branch: "ui/real-favicons", now: "Draft PR up" })]));
    const moving = part(html, "moving");
    expect(moving).toContain('<span class="t" title="Draft PR up">Real site favicons</span>');
    expect(moving).toContain('<span class="who">Sol</span>');
    expect(moving).toContain('<a class="pr bad" href="https://github.com/jaal-browser/jaal/pull/75"><span class="num">#75</span> checks failing</a>');
  });

  test("done work and merged PRs fold into one counted line", () => {
    const merged = [{ number: 70, title: "Check both toolchains", branch: "build/msvc", mergedAt: "2026-12-07T08:00:00Z", url: "https://github.com/jaal-browser/jaal/pull/70" }];
    const html = render(board([item({ title: "Private Alpha 1", status: "done" })], { merged }));
    const done = part(html, "done");
    expect(done).toContain('<details id="done-list">');
    expect(done).toContain("1 item<span class=\"sep\"> · </span>1 PR merged in 3 days");
    expect(done).toContain("Check both toolchains");
    expect(part(html, "moving")).not.toContain("Private Alpha 1");
  });

  test("a healthy laptop is one quiet line; low memory, low disk and merged worktrees speak up", () => {
    const calm = render(board([]));
    expect(calm).toContain("4.0 GB memory free");
    expect(calm).not.toContain('class="warn"');
    expect(calm).toContain("0 worktrees</span>");
    const worktrees = [{ name: "t3-1", branch: "ui/old", created: "2026-12-06T00:00:00Z", bytes: 9e9, merged: true }];
    const busy = render(board([], { laptop: { freeRam: 3e8, totalRam: 16e9, freeDisk: 13e9, totalDisk: 700e9, drive: "C:", worktrees } }));
    expect(busy).toContain('<span class="warn">');
    expect(busy).toContain("300 MB of 16 GB memory free");
    expect(busy).toContain("13 GB free on C:");
    expect(busy).toContain("1 merged worktree to remove");
  });

  test("text from work.json is escaped", () => {
    const html = render(board([item({ title: "<script>alert(1)</script>", needs: { kind: "decide", ask: "<b>pick</b>" } })]));
    expect(html).not.toContain("<script>alert(1)</script>");
    expect(html).not.toContain("<b>pick</b>");
    expect(html).toContain("&#60;script&#62;");
  });

  test("when GitHub is unreachable the page says so instead of going blank", () => {
    const html = render(board([item({})], { open: "Couldn't reach GitHub: offline", runs: "Couldn't reach GitHub: offline" }));
    expect(html).toContain("Couldn&#39;t reach GitHub: offline");
    expect(html).toContain("Engine build unknown");
  });
});
