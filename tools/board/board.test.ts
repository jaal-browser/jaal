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
  test("the top line counts working, blocked and in review, and shows the engine build", () => {
    const html = render(board([item({}), item({ title: "Mac port", area: "Mac", status: "blocked", now: "Needs an SSD" }), item({ title: "Dev install", status: "in review" })]));
    expect(html).toContain('<b class="n">1</b><span>working</span>');
    expect(html).toContain('<a class="stat alarm" href="#blocked"><b class="n">1</b><span>blocked</span></a>');
    expect(html).toContain('<b class="n">1</b><span>in review</span>');
    expect(html).toContain("Engine build passed");
    expect(html).toContain('<meta http-equiv="refresh" content="60">');
  });

  test("blocked work gets its own lane with what it waits on", () => {
    const html = render(board([item({ title: "Mac port", area: "Mac", status: "blocked", now: "Needs an SSD" })]));
    const lane = html.slice(html.indexOf('<section class="lane"'), html.indexOf('<div class="areas">'));
    expect(lane).toContain("Mac port");
    expect(lane).toContain("Needs an SSD");
  });

  test("an item finds its PR by branch and shows that PR's checks", () => {
    const html = render(board([item({ branch: "ui/real-favicons" })]));
    expect(html).toContain('<a class="chip pr" href="https://github.com/jaal-browser/jaal/pull/75" title="Draft, checks fail"><i class="dot blocked"></i>#75</a>');
  });

  test("text from work.json is escaped", () => {
    const html = render(board([item({ title: "<script>alert(1)</script>" })]));
    expect(html).not.toContain("<script>alert(1)</script>");
    expect(html).toContain("&#60;script&#62;");
  });

  test("when GitHub is unreachable the page says so instead of going blank", () => {
    const html = render(board([item({})], { open: "Couldn't reach GitHub: offline", runs: "Couldn't reach GitHub: offline" }));
    expect(html).toContain("Couldn&#39;t reach GitHub: offline");
    expect(html).toContain("Engine build unknown");
  });
});
