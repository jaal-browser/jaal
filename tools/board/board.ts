/*
 * jaal work board: one HTML page that answers "what do I need to know?" in order: what
 * needs the developer, what is blocked or failing, what is moving, and what got done.
 * Builds, the alpha and this laptop sit below; the laptop only speaks up when it's a problem.
 *
 *   bun tools/board/board.ts           write target/board/index.html once
 *   bun tools/board/board.ts --watch   rewrite it every 60 seconds; the open page reloads itself
 *
 * The manager agent keeps tools/board/work.local.json, seeded from work.json. Its shape:
 *
 *   {
 *     "alpha": {
 *       "name": "Private Alpha 1",              shown on the alpha card
 *       "release": "private-alpha-1",           GitHub release tag, for the download link
 *       "installer": "C:\\...\\jaal-browser-alpha-Setup.exe"   local Velopack installer
 *     },
 *     "items": [
 *       {
 *         "title": "Real site favicons",        short, says what the work is
 *         "area": "UI",                         AI | engine | UI | extensions | Mac | build | perf
 *         "model": "Sol",                       Sol | Opus; leave out while queued
 *         "status": "working",                  queued | working | blocked | in review | merged | done
 *         "thread": "t3-thread://v2/<env>/<thread id>",   the helper's T3 thread, if any
 *         "pr": 75,                             PR number, if any
 *         "branch": "ui/real-favicons",         optional; finds the PR when "pr" is missing
 *         "now": "Draft PR: show real favicons for saved pages",   one line: what is happening now
 *         "updated": "2026-12-07T04:45:00-05:00",                  ISO time of the last change
 *         "needs": {                            only while the developer must act; the item
 *           "kind": "try",                      then shows under "Needs you" and nowhere else
 *           "ask": "Open jaal Dev and try Ask on a few pages"     decide | try | review | unblock
 *         }
 *       }
 *     ]
 *   }
 *
 * For a blocked item, "now" says what it waits on. When only the developer can clear it (the
 * Mac mini's SSD), add "needs" with kind "unblock". Draft GitHub releases show under "Needs you"
 * on their own. Unknown areas, statuses or needs kinds stop the script with the item's title,
 * so a typo shows up at once instead of as a missing row.
 */

import { existsSync, readFileSync, renameSync, mkdirSync, statSync, statfsSync, writeFileSync, readdirSync } from "node:fs";
import { lstat, readdir } from "node:fs/promises";
import { freemem, homedir, totalmem } from "node:os";
import { dirname, join, parse, resolve } from "node:path";

const AREAS = ["AI", "engine", "UI", "extensions", "Mac", "build", "perf"] as const;
const STATUSES = ["queued", "working", "blocked", "in review", "merged", "done"] as const;
const MODELS = ["Sol", "Opus"] as const;
const NEEDS = ["decide", "try", "review", "unblock"] as const;

type Area = (typeof AREAS)[number];
type Status = (typeof STATUSES)[number];
export type Needs = { kind: (typeof NEEDS)[number]; ask: string };

export type Item = {
  title: string;
  area: Area;
  model?: (typeof MODELS)[number];
  status: Status;
  thread?: string;
  pr?: number;
  branch?: string;
  now: string;
  updated: string;
  needs?: Needs;
};
export type Alpha = { name: string; release?: string; installer?: string };
export type Work = { alpha?: Alpha; items: Item[] };

export type Check = "passing" | "failing" | "running" | "none";
export type OpenPr = { number: number; title: string; branch: string; draft: boolean; updated: string; url: string; checks: Check };
export type MergedPr = { number: number; title: string; branch: string; mergedAt: string; url: string };
export type Run = { workflow: string; title: string; branch: string; status: string; conclusion: string; started: string; ended?: string; url: string };
export type Release = { tag: string; name: string; draft: boolean; prerelease: boolean; date: string };
export type AlphaState = Alpha & { version?: string; installerBytes?: number; installerDate?: string; releaseUrl?: string; downloadUrl?: string };
export type Worktree = { name: string; branch: string; created: string; bytes: number; merged: boolean };
export type Laptop = { freeRam: number; totalRam: number; freeDisk: number; totalDisk: number; drive: string; worktrees: Worktree[] };

export type Board = {
  generated: Date;
  work: Work;
  alpha?: AlphaState;
  open: OpenPr[] | string;
  merged: MergedPr[] | string;
  runs: Run[] | string;
  releases: Release[] | string;
  laptop: Laptop;
};

const REPO = "jaal-browser/jaal";
const ROOT = resolve(import.meta.dir, "../..");
const OUT_FILE = join(ROOT, "target/board/index.html");
const WORKTREES = process.env.JAAL_WORKTREES ?? join(homedir(), ".t3/worktrees/jaal");
const WORKFLOWS = [
  { name: "Engine (Windows)", branch: undefined },
  { name: "Fast checks", branch: "main" },
];
const REFRESH_SECONDS = 60;
const MERGED_DAYS = 3;

export function readWork(dir = import.meta.dir): Work {
  const name = existsSync(join(dir, "work.local.json")) ? "work.local.json" : "work.json";
  return parseWork(readFileSync(join(dir, name), "utf8"), name);
}

export function parseWork(text: string, file = "work.json"): Work {
  const raw = JSON.parse(text);
  if (!Array.isArray(raw?.items)) throw new Error(`${file}: "items" must be a list`);
  for (const item of raw.items) {
    const name = item?.title ?? JSON.stringify(item);
    if (typeof item?.title !== "string" || !item.title) throw new Error(`${file}: an item has no title: ${name}`);
    if (!AREAS.includes(item.area)) throw new Error(`${file}: "${name}" has area "${item.area}"; use one of ${AREAS.join(", ")}`);
    if (!STATUSES.includes(item.status)) throw new Error(`${file}: "${name}" has status "${item.status}"; use one of ${STATUSES.join(", ")}`);
    if (item.model !== undefined && !MODELS.includes(item.model)) throw new Error(`${file}: "${name}" has model "${item.model}"; use Sol or Opus`);
    if (item.pr !== undefined && !Number.isInteger(item.pr)) throw new Error(`${file}: "${name}" has pr "${item.pr}"; use the PR number`);
    if (typeof item.now !== "string") throw new Error(`${file}: "${name}" needs a one-line "now"`);
    if (Number.isNaN(Date.parse(item.updated))) throw new Error(`${file}: "${name}" needs an ISO "updated" time`);
    if (item.needs !== undefined && (!NEEDS.includes(item.needs?.kind) || typeof item.needs.ask !== "string" || !item.needs.ask)) {
      throw new Error(`${file}: "${name}" has needs ${JSON.stringify(item.needs)}; use { "kind": one of ${NEEDS.join(", ")}, "ask": "what to do" }`);
    }
  }
  return raw as Work;
}

type Rollup = { status?: string; conclusion?: string; state?: string }[];

export function checksState(rollup: Rollup | null | undefined): Check {
  if (!rollup?.length) return "none";
  const results = rollup.map((c) => (c.conclusion || c.state || "").toUpperCase());
  if (results.some((r) => ["FAILURE", "ERROR", "TIMED_OUT", "CANCELLED", "ACTION_REQUIRED", "STARTUP_FAILURE"].includes(r))) return "failing";
  if (rollup.some((c) => c.status && c.status !== "COMPLETED") || results.some((r) => ["", "PENDING", "EXPECTED"].includes(r))) return "running";
  return "passing";
}

async function gh<T>(args: string[]): Promise<T> {
  const proc = Bun.spawn(["gh", ...args, "--repo", REPO], { stdout: "pipe", stderr: "pipe" });
  const [out, err, code] = await Promise.all([new Response(proc.stdout).text(), new Response(proc.stderr).text(), proc.exited]);
  if (code !== 0) throw new Error(err.trim().split("\n")[0] || `gh exited ${code}`);
  return JSON.parse(out);
}

const failed = (e: unknown) => `Couldn't reach GitHub: ${e instanceof Error ? e.message : String(e)}`;

async function openPrs(): Promise<OpenPr[]> {
  type Pr = { number: number; title: string; headRefName: string; isDraft: boolean; updatedAt: string; url: string; statusCheckRollup: Rollup | null };
  const list = await gh<Pr[]>(["pr", "list", "--state", "open", "--limit", "60", "--json", "number,title,headRefName,isDraft,updatedAt,url,statusCheckRollup"]);
  return list.map((p) => ({
    number: p.number, title: p.title, branch: p.headRefName, draft: p.isDraft, updated: p.updatedAt, url: p.url, checks: checksState(p.statusCheckRollup),
  }));
}

async function mergedPrs(): Promise<MergedPr[]> {
  const list = await gh<{ number: number; title: string; headRefName: string; mergedAt: string; url: string }[]>(["pr", "list", "--state", "merged", "--limit", "100", "--json", "number,title,headRefName,mergedAt,url"]);
  return list
    .map((p) => ({ number: p.number, title: p.title, branch: p.headRefName, mergedAt: p.mergedAt, url: p.url }))
    .sort((a, b) => b.mergedAt.localeCompare(a.mergedAt));
}

async function latestRuns(): Promise<Run[]> {
  return Promise.all(WORKFLOWS.map(async ({ name, branch }) => {
    const args = ["run", "list", "--workflow", name, "--limit", "1", "--json", "displayTitle,headBranch,status,conclusion,startedAt,updatedAt,url"];
    if (branch) args.push("--branch", branch);
    const [run] = await gh<{ displayTitle: string; headBranch: string; status: string; conclusion: string; startedAt: string; updatedAt: string; url: string }[]>(args);
    if (!run) return { workflow: name, title: "No runs yet", branch: branch ?? "", status: "none", conclusion: "", started: "", url: `https://github.com/${REPO}/actions` };
    return {
      workflow: name, title: run.displayTitle, branch: run.headBranch, status: run.status, conclusion: run.conclusion,
      started: run.startedAt, ended: run.status === "completed" ? run.updatedAt : undefined, url: run.url,
    };
  }));
}

async function releases(): Promise<Release[]> {
  const list = await gh<{ tagName: string; name: string; isDraft: boolean; isPrerelease: boolean; publishedAt: string; createdAt: string }[]>(["release", "list", "--limit", "8", "--json", "tagName,name,isDraft,isPrerelease,publishedAt,createdAt"]);
  return list.map((r) => ({
    tag: r.tagName, name: r.name || r.tagName, draft: r.isDraft, prerelease: r.isPrerelease,
    date: r.isDraft || r.publishedAt.startsWith("0001") ? r.createdAt : r.publishedAt,
  }));
}

// Velopack writes releases.<channel>.json next to the installer; it holds the real version.
function velopackVersion(installer: string): string | undefined {
  const dir = dirname(installer);
  for (const file of readdirSync(dir).filter((f) => /^releases\..+\.json$/.test(f))) {
    try {
      const asset = JSON.parse(readFileSync(join(dir, file), "utf8")).Assets?.[0];
      if (asset?.Version) return asset.Version;
    } catch {}
  }
}

async function alphaState(alpha: Alpha | undefined): Promise<AlphaState | undefined> {
  if (!alpha) return undefined;
  const state: AlphaState = { ...alpha };
  if (alpha.installer && existsSync(alpha.installer)) {
    const stat = statSync(alpha.installer);
    state.installerBytes = stat.size;
    state.installerDate = stat.mtime.toISOString();
    state.version = velopackVersion(alpha.installer);
  }
  if (alpha.release) {
    try {
      const release = await gh<{ url: string; assets: { name: string; url: string }[] }>(["release", "view", alpha.release, "--json", "url,assets"]);
      state.releaseUrl = release.url;
      state.downloadUrl = release.assets.find((a) => /Setup\.exe$/i.test(a.name))?.url;
      state.version ??= release.assets.map((a) => a.name.match(/\d+\.\d+\.\d+(?:-[\w.]+?)?(?=-windows|-alpha-full|$)/)?.[0]).find(Boolean);
    } catch {}
  }
  return state;
}

// A worktree holds a Cargo target of many GB in tens of thousands of files; walking
// directories in parallel keeps the whole set to a second or two on a warm disk.
async function folderBytes(dir: string, slots = { free: 64 }): Promise<number> {
  while (slots.free <= 0) await Bun.sleep(1);
  slots.free--;
  const entries = await readdir(dir, { withFileTypes: true }).catch(() => []);
  slots.free++;
  const parts = await Promise.all(entries.map(async (entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return folderBytes(path, slots);
    if (entry.isFile()) return (await lstat(path).catch(() => ({ size: 0 }))).size;
    return 0;
  }));
  return parts.reduce((sum, n) => sum + n, 0);
}

async function git(dir: string, args: string[]): Promise<string> {
  const proc = Bun.spawn(["git", "-C", dir, ...args], { stdout: "pipe", stderr: "ignore" });
  return (await new Response(proc.stdout).text()).trim();
}

async function gitBranch(dir: string): Promise<string> {
  const branch = await git(dir, ["symbolic-ref", "--short", "-q", "HEAD"]);
  if (branch) return branch;
  const sha = await git(dir, ["rev-parse", "--short", "HEAD"]);
  return sha ? `detached at ${sha}` : "not a git checkout";
}

async function laptop(mergedBranches: Set<string>): Promise<Laptop> {
  const disk = statfsSync(parse(WORKTREES).root || "/");
  const names = existsSync(WORKTREES) ? readdirSync(WORKTREES).filter((n) => statSync(join(WORKTREES, n)).isDirectory()) : [];
  const slots = { free: 64 };
  const worktrees = await Promise.all(names.map(async (name) => {
    const dir = join(WORKTREES, name);
    const branch = await gitBranch(dir);
    return { name, branch, created: statSync(dir).birthtime.toISOString(), bytes: await folderBytes(dir, slots), merged: mergedBranches.has(branch) };
  }));
  worktrees.sort((a, b) => b.bytes - a.bytes);
  return {
    freeRam: freemem(), totalRam: totalmem(),
    freeDisk: disk.bavail * disk.bsize, totalDisk: disk.blocks * disk.bsize, drive: parse(WORKTREES).root.replace(/[\\/]$/, ""),
    worktrees,
  };
}

async function gather(): Promise<Board> {
  const work = readWork();
  const [open, merged, runs, rels, alpha] = await Promise.all([
    openPrs().catch(failed), mergedPrs().catch(failed), latestRuns().catch(failed), releases().catch(failed), alphaState(work.alpha),
  ]);
  const mainBranch = new Set(["main"]);
  const mergedBranches = new Set(typeof merged === "string" ? [] : merged.map((p) => p.branch).filter((b) => !mainBranch.has(b)));
  return { generated: new Date(), work, alpha, open, merged, runs, releases: rels, laptop: await laptop(mergedBranches) };
}

/* ---------- Render ---------- */

const esc = (s: unknown) => String(s ?? "").replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

export function ago(iso: string | undefined, now: Date): string {
  if (!iso) return "";
  const s = Math.max(0, (now.getTime() - Date.parse(iso)) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  return `${Math.floor(s / 86400)}d ago`;
}

export function duration(seconds: number): string {
  if (seconds < 60) return `${Math.round(seconds)}s`;
  const m = Math.floor(seconds / 60);
  return m < 60 ? `${m}m` : `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m`;
}

export function bytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(n >= 1e10 ? 0 : 1)} GB`;
  if (n >= 1e6) return `${Math.round(n / 1e6)} MB`;
  return `${Math.max(1, Math.round(n / 1e3))} KB`;
}

const prUrl = (n: number) => `https://github.com/${REPO}/pull/${n}`;
const RELEASES_URL = `https://github.com/${REPO}/releases`;
const LOW_SHARE = 0.1;

function runState(run: Run): { tone: string; word: string } {
  if (run.status === "none") return { tone: "queued", word: "no runs" };
  if (run.status !== "completed") return { tone: "working", word: run.status === "queued" ? "queued" : "running" };
  if (run.conclusion === "success") return { tone: "done", word: "passed" };
  if (run.conclusion === "cancelled" || run.conclusion === "skipped") return { tone: "queued", word: run.conclusion };
  return { tone: "blocked", word: "failed" };
}

const NEED_WORD: Record<Needs["kind"], string> = { decide: "Decide", try: "Try", review: "Review", unblock: "Unblock" };
const CHEVRON = `<svg class="chev" viewBox="0 0 16 16" aria-hidden="true"><path d="M6 4l4 4-4 4"/></svg>`;

type Ctx = { now: Date; open: OpenPr[]; openBy: Map<number, OpenPr>; mergedBy: Map<number, MergedPr> };

const prFor = (item: Item, ctx: Ctx) => item.pr ?? (item.branch ? ctx.open.find((p) => p.branch === item.branch)?.number : undefined);

// A PR's state in one or two words; failing checks beat everything else.
function prState(n: number | undefined, ctx: Ctx): string {
  if (!n) return "";
  const live = ctx.openBy.get(n);
  const [word, tone] = live
    ? live.checks === "failing" ? ["checks failing", "bad"] : live.checks === "running" ? ["checks running", ""] : live.draft ? ["draft", ""] : ["ready", "good"]
    : ctx.mergedBy.has(n) ? ["merged", "merged"] : ["", ""];
  return `<a class="pr ${tone}" href="${prUrl(n)}"><span class="num">#${n}</span>${word ? ` ${word}` : ""}</a>`;
}

function titleOf(item: Item): string {
  return item.thread
    ? `<a class="t" href="${esc(item.thread)}" title="${esc(item.now)}">${esc(item.title)}</a>`
    : `<span class="t" title="${esc(item.now)}">${esc(item.title)}</span>`;
}

// Every work row shares one grid: dot, what, who, PR. A detail line, when given, sits under the title.
function row(tone: string, title: string, detail: string, who: string, pr: string): string {
  return `<li class="row"><i class="dot ${tone}"></i><span class="main">${title}${detail ? `<span class="d">${esc(detail)}</span>` : ""}</span><span class="who">${esc(who)}</span><span class="state">${pr}</span></li>`;
}

const itemRow = (item: Item, ctx: Ctx, detail = false) =>
  row(item.status.replace(" ", "-"), titleOf(item), detail ? item.now : "", item.model ?? "", prState(prFor(item, ctx), ctx));

function section(id: string, heading: string, count: number | "", body: string): string {
  return `<section class="sec" id="${id}"><h2>${heading}${count ? `<span class="count">${count}</span>` : ""}</h2>${body}</section>`;
}

function disclosure(id: string, summary: string, body: string): string {
  return `<details id="${id}"><summary>${CHEVRON}${summary}</summary>${body}</details>`;
}

const empty = (message: string) => `<p class="empty">${esc(message)}</p>`;
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const joinDots = (parts: string[]) => parts.filter(Boolean).join(`<span class="sep"> · </span>`);

export function render(board: Board): string {
  const now = board.generated;
  const items = board.work.items;
  const open = Array.isArray(board.open) ? board.open : [];
  const ctx: Ctx = {
    now, open,
    openBy: new Map(open.map((p) => [p.number, p])),
    mergedBy: new Map((Array.isArray(board.merged) ? board.merged : []).map((p) => [p.number, p])),
  };
  const newest = (a: Item, b: Item) => b.updated.localeCompare(a.updated);
  const finished = (i: Item) => i.status === "done" || i.status === "merged";

  // 1. Needs you: items the manager flagged, plus draft releases waiting to be published.
  const needs = items.filter((i) => i.needs && !finished(i)).map((i) =>
    need(i.needs!.kind, i.needs!.ask, joinDots([titleOf(i), esc(i.model ?? ""), prState(prFor(i, ctx), ctx)])));
  const drafts = Array.isArray(board.releases) ? board.releases.filter((r) => r.draft) : [];
  if (drafts.length) {
    const ask = drafts.length === 1 ? `Publish or delete the draft release ${drafts[0].name}` : `Publish or delete ${drafts.length} draft releases`;
    needs.push(need("review", ask, `<a class="t" href="${RELEASES_URL}">${esc(drafts.map((r) => r.name).join(", "))}</a>`));
  }

  // 2. Blocked or failing: a failed workflow, a PR with failing checks, a blocked item.
  const runs = Array.isArray(board.runs) ? board.runs : [];
  const trouble = [
    ...runs.filter((r) => runState(r).word === "failed")
      .map((r) => row("blocked", `<a class="t" href="${esc(r.url)}">${esc(r.workflow)} failed</a>`, `${r.title} on ${r.branch}, ${ago(r.ended ?? r.started, now)}`, "", "")),
    ...open.filter((p) => p.checks === "failing")
      .map((p) => row("blocked", `<a class="t" href="${esc(p.url)}">${esc(p.title)}</a>`, `Checks fail on ${p.branch}`, "", prState(p.number, ctx))),
    ...items.filter((i) => i.status === "blocked" && !i.needs).sort(newest).map((i) => itemRow(i, ctx, true)),
  ];

  // 3. Moving now: one line per item in flight; hover a title for what it's doing.
  const moving = items.filter((i) => (i.status === "working" || i.status === "in review") && !i.needs)
    .sort((a, b) => (a.status === b.status ? 0 : a.status === "working" ? -1 : 1) || newest(a, b));
  const queued = items.filter((i) => i.status === "queued" && !i.needs).sort(newest);
  const linked = new Set(items.map((i) => prFor(i, ctx)).filter(Boolean));
  const otherPrs = open.filter((p) => !linked.has(p.number) && p.checks !== "failing");
  const later = [
    queued.length ? disclosure("queued", `${queued.length} queued`, `<ul class="rows">${queued.map((i) => itemRow(i, ctx)).join("")}</ul>`) : "",
    otherPrs.length
      ? disclosure("other-prs", plural(otherPrs.length, "other open PR"), `<ul class="rows">${otherPrs.map((p) =>
        row(p.draft ? "queued" : "in-review", `<a class="t" href="${esc(p.url)}">${esc(p.title)}</a>`, "", "", prState(p.number, ctx))).join("")}</ul>`)
      : "",
  ].join("");

  // 4. Done recently, folded into one line.
  const done = items.filter(finished).sort(newest);
  const cutoff = now.getTime() - MERGED_DAYS * 86400e3;
  const recent = typeof board.merged === "string" ? board.merged : board.merged.filter((p) => Date.parse(p.mergedAt) >= cutoff);
  const mergedList = typeof recent === "string" ? empty(recent) : recent.length
    ? `<ul class="merged-prs">${recent.map((p) => `<li><a href="${esc(p.url)}"><span class="num">#${p.number}</span><span class="t">${esc(p.title)}</span><time>${ago(p.mergedAt, now)}</time></a></li>`).join("")}</ul>`
    : "";
  const doneCount = joinDots([done.length ? plural(done.length, "item") : "", Array.isArray(recent) ? `${plural(recent.length, "PR")} merged in ${MERGED_DAYS} days` : ""]);
  const doneBody = `${done.length ? `<ul class="rows">${done.map((i) => itemRow(i, ctx)).join("")}</ul>` : ""}${mergedList}`;

  // Footer: builds, the alpha and this laptop, one line each.
  const builds = typeof board.runs === "string"
    ? `<span><i class="dot queued"></i>Engine build unknown: ${esc(board.runs)}</span>`
    : board.runs.map((r) => {
      const st = runState(r);
      return `<a href="${esc(r.url)}" title="${esc(`${r.title} on ${r.branch}`)}"><i class="dot ${st.tone}"></i>${esc(r.workflow)} <span class="q">${st.word} ${ago(r.ended ?? r.started, now)}</span></a>`;
    }).join("");
  const alpha = board.alpha;
  const alphaLine = alpha ? `<span><i class="dot ${alpha.installerBytes !== undefined ? "done" : "queued"}"></i>${esc(alpha.name)}${alpha.version ? ` <code>${esc(alpha.version)}</code>` : ""}</span><span class="q">${joinDots([
    alpha.installerBytes !== undefined ? `installer ${bytes(alpha.installerBytes)}, built ${ago(alpha.installerDate, now)}` : esc(alpha.installer ? `installer not found at ${alpha.installer}` : "no installer yet"),
    alpha.installerBytes !== undefined ? `<a href="${esc(pathUrl(dirname(alpha.installer!)))}" title="${esc(alpha.installer)}">Folder</a>` : "",
    alpha.releaseUrl ? `<a href="${esc(alpha.releaseUrl)}">Release</a>` : "",
  ])}</span>` : "";

  const lap = board.laptop;
  const mergedTrees = lap.worktrees.filter((w) => w.merged);
  const treeBytes = lap.worktrees.reduce((s, w) => s + w.bytes, 0);
  const problems = [
    lap.freeRam / lap.totalRam < LOW_SHARE ? `${bytes(lap.freeRam)} of ${bytes(lap.totalRam)} memory free` : "",
    lap.freeDisk / lap.totalDisk < LOW_SHARE ? `${bytes(lap.freeDisk)} free on ${esc(lap.drive)}` : "",
    mergedTrees.length ? `${plural(mergedTrees.length, "merged worktree")} to remove` : "",
  ].filter(Boolean);
  const health = problems.length
    ? `<span class="warn"><i class="dot blocked"></i>${joinDots(problems)}</span>`
    : `<span class="q">${joinDots([`${bytes(lap.freeRam)} memory free`, `${bytes(lap.freeDisk)} free on ${esc(lap.drive)}`])}</span>`;
  const trees = [...lap.worktrees].sort((a, b) => Number(b.merged) - Number(a.merged) || b.bytes - a.bytes);
  const treeList = trees.length
    ? `<ul class="trees">${trees.map((w) => `<li title="${esc(join(WORKTREES, w.name))}"><span class="t">${esc(w.branch)}</span>${w.merged ? `<span class="tag">merged</span>` : ""}<span class="size">${bytes(w.bytes)}</span></li>`).join("")}</ul>`
    : empty(`No worktrees in ${WORKTREES}.`);

  const stamp = now.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });

  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="refresh" content="${REFRESH_SECONDS}">
<meta name="color-scheme" content="light dark">
<title>${needs.length ? `${needs.length} need you · ` : ""}${trouble.length ? `${trouble.length} blocked · ` : ""}jaal work</title>
<style>${CSS}</style>
</head>
<body>
<main class="page">
  <header class="top"><span class="mark" aria-hidden="true"></span><span>jaal work</span><span class="grow"></span><span title="Refreshes every ${REFRESH_SECONDS} seconds">Updated ${stamp}</span></header>
  ${section("needs", "Needs you", needs.length, needs.length ? `<ul class="needs">${needs.join("")}</ul>` : empty("Nothing needs you right now."))}
  ${section("trouble", "Blocked or failing", trouble.length, trouble.length ? `<ul class="rows">${trouble.join("")}</ul>` : empty("Nothing is blocked or failing."))}
  ${section("moving", "Moving now", moving.length, `${moving.length ? `<ul class="rows">${moving.map((i) => itemRow(i, ctx)).join("")}</ul>` : empty("Nothing is moving.")}${later}`)}
  <section class="done-sec" id="done">${disclosure("done-list", `Done recently<span class="count">${doneCount}</span>`, doneBody)}</section>
  <footer class="foot">
    <div class="fl"><span class="k">Builds</span><span class="v">${builds}</span></div>
    ${alpha ? `<div class="fl"><span class="k">Alpha</span><span class="v">${alphaLine}</span></div>` : ""}
    <div class="fl laptop" id="laptop">${disclosure("worktrees", `<span class="k">Laptop</span><span class="v">${health}</span><span class="grow"></span><span class="q">${plural(lap.worktrees.length, "worktree")}${treeBytes ? `, ${bytes(treeBytes)}` : ""}</span>`, treeList)}</div>
  </footer>
</main>
<script>
// The page reloads every minute; keep each disclosure the way the developer left it.
for (const d of document.querySelectorAll("details[id]")) {
  try { if (localStorage.getItem("board:" + d.id) === "open") d.open = true; } catch {}
  d.addEventListener("toggle", () => { try { localStorage.setItem("board:" + d.id, d.open ? "open" : "closed"); } catch {} });
}
</script>
</body>
</html>
`;
}

function need(kind: Needs["kind"], ask: string, context: string): string {
  return `<li class="need"><span class="kind">${NEED_WORD[kind]}</span><span class="main"><span class="ask">${esc(ask)}</span><span class="d">${context}</span></span></li>`;
}

function pathUrl(path: string): string {
  return "file:///" + path.replace(/\\/g, "/").split("/").map(encodeURIComponent).join("/").replace(/^([A-Za-z])%3A/, "$1:");
}

// Three type sizes: 20px section heads, 14px rows, 12px for everything quiet.
const CSS = `
/* jaal's tokens, from docs/design/jaal.html: --h tints the chrome, --ha colors the accent. */
:root {
  --h: 75; --ha: 42;
  --chrome-top: oklch(0.932 0.014 var(--h)); --chrome-bottom: oklch(0.9 0.02 var(--h));
  --ink: oklch(0.27 0.012 var(--h)); --ink-2: oklch(0.52 0.018 var(--h)); --ink-3: oklch(0.62 0.022 var(--h));
  --fill-hover: oklch(0.35 0.04 var(--h) / .05); --line: oklch(0.35 0.04 var(--h) / .1); --line-strong: oklch(0.35 0.04 var(--h) / .3);
  --accent: oklch(0.58 0.15 var(--ha)); --accent-ink: oklch(0.47 0.14 var(--ha)); --accent-fill: oklch(0.58 0.15 var(--ha) / .14); --accent-wash: oklch(0.58 0.15 var(--ha) / .055);
  --danger: oklch(0.55 0.19 27);
  --review: oklch(0.62 0.13 85); --done: oklch(0.58 0.11 150); --merged: oklch(0.52 0.12 320);
  --page: oklch(0.992 0.003 var(--h));
  --page-shadow: 0 0 0 .5px oklch(0.3 0.04 var(--h) / .16), 0 2px 10px oklch(0.3 0.04 var(--h) / .12);
}
@media (prefers-color-scheme: dark) {
  :root {
    --chrome-top: oklch(0.255 0.016 var(--h)); --chrome-bottom: oklch(0.215 0.018 var(--h));
    --ink: oklch(0.94 0.006 var(--h)); --ink-2: oklch(0.74 0.012 var(--h)); --ink-3: oklch(0.6 0.014 var(--h));
    --fill-hover: oklch(1 0 0 / .045); --line: oklch(1 0 0 / .08); --line-strong: oklch(1 0 0 / .24);
    --accent: oklch(0.76 0.13 var(--ha)); --accent-ink: oklch(0.83 0.11 var(--ha)); --accent-fill: oklch(0.76 0.13 var(--ha) / .2); --accent-wash: oklch(0.76 0.13 var(--ha) / .07);
    --danger: oklch(0.74 0.15 27);
    --review: oklch(0.8 0.12 88); --done: oklch(0.76 0.12 150); --merged: oklch(0.74 0.1 320);
    --page: oklch(0.235 0.012 var(--h));
    --page-shadow: 0 0 0 .5px oklch(1 0 0 / .1), 0 2px 10px oklch(0 0 0 / .35);
  }
}
* { box-sizing: border-box; }
html { background: var(--chrome-bottom); }
body { margin: 0; min-height: 100vh; padding: 24px 16px; background: linear-gradient(180deg, var(--chrome-top), var(--chrome-bottom)) fixed; color: var(--ink); font: 14px/22px "Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, sans-serif; -webkit-font-smoothing: antialiased; font-variant-numeric: tabular-nums; }
a { color: inherit; text-decoration: none; }
a:hover { color: var(--accent-ink); }
a:focus-visible, summary:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 6px; }
ul { list-style: none; margin: 0; padding: 0; }
h2 { margin: 0; font: inherit; }
code { font: 12px ui-monospace, "Cascadia Mono", Consolas, monospace; color: var(--ink-3); }
.grow { flex: 1; }
.sep, .q { color: var(--ink-3); }

/* One page, one column, like a jaal tab on the chrome gradient. */
.page { max-width: 820px; margin: 0 auto; padding: 22px 44px 32px; background: var(--page); border-radius: 14px; box-shadow: var(--page-shadow); }
.top { display: flex; align-items: center; gap: 8px; font-size: 12px; color: var(--ink-3); }
.mark { width: 12px; height: 12px; border-radius: 4px; background: linear-gradient(135deg, var(--accent), oklch(0.66 0.13 calc(var(--ha) + 30))); }

.sec { margin-top: 36px; }
.sec h2 { display: flex; align-items: baseline; gap: 10px; margin: 0 0 10px; font-size: 20px; line-height: 28px; font-weight: 600; letter-spacing: -.012em; }
.count { font-size: 12px; font-weight: 400; letter-spacing: 0; color: var(--ink-3); }
.empty { margin: 0; color: var(--ink-3); }

/* Needs you: the only tinted block. The ask leads; the item it belongs to follows, quietly. */
.needs { border-radius: 12px; background: var(--accent-wash); }
.need { display: grid; grid-template-columns: 72px minmax(0, 1fr); gap: 14px; padding: 12px 16px; }
.need + .need { border-top: 1px solid var(--line); }
.kind { justify-self: start; align-self: start; height: 20px; margin-top: 1px; padding: 0 8px; border-radius: 6px; background: var(--accent-fill); color: var(--accent-ink); font-size: 12px; line-height: 20px; font-weight: 600; }
.need .ask { display: block; font-weight: 600; }

/* Work rows: dot, what, who, PR state. Columns line up across every section. */
.row { display: grid; grid-template-columns: 8px minmax(0, 1fr) 40px 120px; align-items: baseline; gap: 14px; padding: 7px 0; }
.row + .row { border-top: 1px solid var(--line); }
.row .dot { align-self: start; margin-top: 7px; }
.main { min-width: 0; }
.main .t { display: block; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.main .d { display: block; font-size: 12px; line-height: 18px; color: var(--ink-3); }
.need .main .d .t { display: inline; font-weight: 400; color: var(--ink-2); }
.who { font-size: 12px; color: var(--ink-3); }
.state { font-size: 12px; color: var(--ink-3); text-align: right; white-space: nowrap; }
.pr .num { color: var(--ink-2); }
.pr.bad, .pr.bad .num { color: var(--danger); }
.pr.good { color: var(--done); }
.pr.merged { color: var(--merged); }
.need .pr { font-size: 12px; }

.dot { display: inline-block; width: 8px; height: 8px; border-radius: 50%; flex: none; background: var(--ink-3); }
.dot.working { background: var(--accent); box-shadow: 0 0 0 3px var(--accent-fill); }
.dot.blocked { background: var(--danger); }
.dot.in-review { background: var(--review); }
.dot.queued { background: transparent; box-shadow: inset 0 0 0 1.5px var(--line-strong); }
.dot.done { background: var(--done); }
.dot.merged { background: var(--merged); }

/* Disclosures fold the long lists into one quiet line each. */
details > summary { display: flex; align-items: center; gap: 6px; padding: 5px 0; list-style: none; cursor: pointer; font-size: 12px; color: var(--ink-3); }
details > summary::-webkit-details-marker { display: none; }
details > summary:hover { color: var(--ink); }
.chev { width: 12px; height: 12px; flex: none; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; transition: transform .15s ease; }
details[open] > summary .chev { transform: rotate(90deg); }
#moving .rows + details, #moving details + details { margin-top: 6px; }
details[open] > .rows { margin-bottom: 8px; }

.done-sec { margin-top: 36px; padding-top: 14px; border-top: 1px solid var(--line); }
.done-sec > details > summary { font-size: 14px; font-weight: 600; color: var(--ink); }
.done-sec .count { margin-left: 6px; }
.merged-prs { columns: 2; column-gap: 28px; margin-top: 8px; }
.merged-prs li { break-inside: avoid; }
.merged-prs a { display: flex; gap: 8px; font-size: 12px; line-height: 26px; }
.merged-prs .num { min-width: 30px; color: var(--ink-3); }
.merged-prs .t { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--ink-2); }
.merged-prs time { color: var(--ink-3); }

/* Footer: builds, alpha and laptop as three quiet lines with one label column. */
.foot { margin-top: 14px; padding-top: 14px; border-top: 1px solid var(--line); font-size: 12px; color: var(--ink-2); }
.fl { display: flex; align-items: center; gap: 14px; min-height: 28px; }
.fl > details { flex: 1; min-width: 0; }
.fl summary { gap: 14px; padding: 3px 0; color: var(--ink-2); }
.fl summary .chev { order: 9; }
.fl summary > .q { white-space: nowrap; }
.k { width: 52px; flex: none; color: var(--ink-3); }
.v { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 18px; min-width: 0; }
.v .dot { width: 6px; height: 6px; margin-right: 7px; vertical-align: 1px; }
.warn { color: var(--danger); }
.trees { columns: 2; column-gap: 28px; padding: 6px 0 4px 66px; }
.trees li { display: flex; gap: 8px; line-height: 24px; break-inside: avoid; }
.trees .t { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.trees .tag { color: var(--danger); }
.trees .size { min-width: 48px; text-align: right; color: var(--ink-3); }

@media (max-width: 720px) {
  body { padding: 8px; }
  .page { padding: 16px 18px 24px; }
  .row { grid-template-columns: 8px minmax(0, 1fr) auto; }
  .row .who { display: none; }
  .merged-prs, .trees { columns: 1; padding-left: 0; }
}
`;

async function writeBoard(): Promise<void> {
  const html = render(await gather());
  mkdirSync(dirname(OUT_FILE), { recursive: true });
  // Write beside the page and rename, so a reload never catches half a file.
  const temp = `${OUT_FILE}.tmp`;
  writeFileSync(temp, html);
  renameSync(temp, OUT_FILE);
}

if (import.meta.main) {
  const watch = process.argv.includes("--watch");
  const once = async () => {
    const started = performance.now();
    try {
      await writeBoard();
      console.log(`${new Date().toLocaleTimeString()} wrote ${OUT_FILE} in ${((performance.now() - started) / 1000).toFixed(1)}s`);
    } catch (error) {
      console.error(error instanceof Error ? error.message : error);
      if (!watch) process.exit(1);
    }
  };
  await once();
  if (watch) {
    console.log(`Rewriting every ${REFRESH_SECONDS} seconds. Open ${OUT_FILE}`);
    // Wait for one pass to finish before timing the next, so slow passes never overlap.
    while (true) {
      await Bun.sleep(REFRESH_SECONDS * 1000);
      await once();
    }
  }
}
