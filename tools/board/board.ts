/*
 * jaal work board: one HTML page that shows every helper's work, the PRs, the builds,
 * the alpha and this laptop.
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
 *         "updated": "2026-12-07T04:45:00-05:00"                   ISO time of the last change
 *       }
 *     ]
 *   }
 *
 * For a blocked item, "now" says what it waits on. Unknown areas or statuses stop the script
 * with the item's title, so a typo shows up at once instead of as a missing row.
 */

import { existsSync, readFileSync, renameSync, mkdirSync, statSync, statfsSync, writeFileSync, readdirSync } from "node:fs";
import { lstat, readdir } from "node:fs/promises";
import { freemem, homedir, totalmem } from "node:os";
import { basename, dirname, join, parse, resolve } from "node:path";

export const AREAS = ["AI", "engine", "UI", "extensions", "Mac", "build", "perf"] as const;
export const STATUSES = ["queued", "working", "blocked", "in review", "merged", "done"] as const;
export const MODELS = ["Sol", "Opus"] as const;

type Area = (typeof AREAS)[number];
type Status = (typeof STATUSES)[number];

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
const MERGED_SHOWN = 12;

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

async function gh(args: string[]): Promise<any> {
  const proc = Bun.spawn(["gh", ...args, "--repo", REPO], { stdout: "pipe", stderr: "pipe" });
  const [out, err, code] = await Promise.all([new Response(proc.stdout).text(), new Response(proc.stderr).text(), proc.exited]);
  if (code !== 0) throw new Error(err.trim().split("\n")[0] || `gh exited ${code}`);
  return JSON.parse(out);
}

const failed = (e: unknown) => `Couldn't reach GitHub: ${e instanceof Error ? e.message : String(e)}`;

async function openPrs(): Promise<OpenPr[]> {
  const list = await gh(["pr", "list", "--state", "open", "--limit", "60", "--json", "number,title,headRefName,isDraft,updatedAt,url,statusCheckRollup"]);
  return list.map((p: any) => ({
    number: p.number, title: p.title, branch: p.headRefName, draft: p.isDraft, updated: p.updatedAt, url: p.url, checks: checksState(p.statusCheckRollup),
  }));
}

async function mergedPrs(): Promise<MergedPr[]> {
  const list = await gh(["pr", "list", "--state", "merged", "--limit", "100", "--json", "number,title,headRefName,mergedAt,url"]);
  return list
    .map((p: any) => ({ number: p.number, title: p.title, branch: p.headRefName, mergedAt: p.mergedAt, url: p.url }))
    .sort((a: MergedPr, b: MergedPr) => b.mergedAt.localeCompare(a.mergedAt));
}

async function latestRuns(): Promise<Run[]> {
  return Promise.all(WORKFLOWS.map(async ({ name, branch }) => {
    const args = ["run", "list", "--workflow", name, "--limit", "1", "--json", "displayTitle,headBranch,status,conclusion,startedAt,updatedAt,url"];
    if (branch) args.push("--branch", branch);
    const [run] = await gh(args);
    if (!run) return { workflow: name, title: "No runs yet", branch: branch ?? "", status: "none", conclusion: "", started: "", url: `https://github.com/${REPO}/actions` };
    return {
      workflow: name, title: run.displayTitle, branch: run.headBranch, status: run.status, conclusion: run.conclusion,
      started: run.startedAt, ended: run.status === "completed" ? run.updatedAt : undefined, url: run.url,
    };
  }));
}

async function releases(): Promise<Release[]> {
  const list = await gh(["release", "list", "--limit", "8", "--json", "tagName,name,isDraft,isPrerelease,publishedAt,createdAt"]);
  return list.map((r: any) => ({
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
      const release = await gh(["release", "view", alpha.release, "--json", "url,assets"]);
      state.releaseUrl = release.url;
      state.downloadUrl = release.assets.find((a: any) => /Setup\.exe$/i.test(a.name))?.url;
      state.version ??= release.assets.map((a: any) => a.name.match(/\d+\.\d+\.\d+(?:-[\w.]+?)?(?=-windows|-alpha-full|$)/)?.[0]).find(Boolean);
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

export async function gather(): Promise<Board> {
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

const ORDER: Record<Status, number> = { blocked: 0, working: 1, "in review": 2, queued: 3, merged: 4, done: 5 };
const prUrl = (n: number) => `https://github.com/${REPO}/pull/${n}`;

function runState(run: Run): { tone: string; word: string } {
  if (run.status === "none") return { tone: "queued", word: "no runs" };
  if (run.status !== "completed") return { tone: "working", word: run.status === "queued" ? "queued" : "running" };
  if (run.conclusion === "success") return { tone: "done", word: "passed" };
  if (run.conclusion === "cancelled" || run.conclusion === "skipped") return { tone: "queued", word: run.conclusion };
  return { tone: "blocked", word: "failed" };
}

const CHECK_WORD: Record<Check, string> = { passing: "checks pass", failing: "checks fail", running: "checks running", none: "no checks" };
const CHECK_TONE: Record<Check, string> = { passing: "done", failing: "blocked", running: "working", none: "queued" };

const ICON = {
  thread: `<svg class="ic" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 3.5h10v7H7.5L4.5 13v-2.5H3z"/></svg>`,
  pr: `<svg class="ic" viewBox="0 0 16 16" aria-hidden="true"><circle cx="4.5" cy="3.5" r="1.5"/><circle cx="4.5" cy="12.5" r="1.5"/><circle cx="11.5" cy="12.5" r="1.5"/><path d="M4.5 5v6M11.5 11V7.5a2 2 0 0 0-2-2H7m1.5-1.5L7 5.5 8.5 7"/></svg>`,
  out: `<svg class="ic" viewBox="0 0 16 16" aria-hidden="true"><path d="M6.5 3.5h-3v9h9v-3M9.5 2.5h4v4M13.5 2.5 8 8"/></svg>`,
  down: `<svg class="ic" viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10"/></svg>`,
};

function itemRow(item: Item, board: Board, openByNumber: Map<number, OpenPr>, mergedByNumber: Map<number, MergedPr>): string {
  const open = Array.isArray(board.open) ? board.open : [];
  const pr = item.pr ?? (item.branch ? open.find((p) => p.branch === item.branch)?.number : undefined);
  let prChip = "";
  if (pr) {
    const live = openByNumber.get(pr);
    const merged = mergedByNumber.get(pr);
    const tone = live ? CHECK_TONE[live.checks] : merged ? "merged" : "queued";
    const title = live ? `${live.draft ? "Draft, " : ""}${CHECK_WORD[live.checks]}` : merged ? `Merged ${ago(merged.mergedAt, board.generated)}` : "Pull request";
    prChip = `<a class="chip pr" href="${prUrl(pr)}" title="${esc(title)}"><i class="dot ${tone}"></i>#${pr}</a>`;
  }
  const thread = item.thread
    ? `<a class="icon-link" href="${esc(item.thread)}" title="Open the T3 thread" aria-label="Open the T3 thread for ${esc(item.title)}">${ICON.thread}</a>`
    : `<span class="icon-link off" aria-hidden="true"></span>`;
  const quiet = item.status === "done" || item.status === "merged" ? " quiet" : "";
  return `<li class="item${quiet}">
    <i class="dot ${item.status.replace(" ", "-")}" title="${esc(item.status)}"></i>
    <div class="what"><span class="title">${esc(item.title)}</span><span class="now">${esc(item.now)}</span></div>
    <span class="meta">
      <span class="status-word ${item.status.replace(" ", "-")}">${esc(item.status)}</span>
      ${item.model ? `<span class="chip model ${item.model.toLowerCase()}">${item.model}</span>` : `<span class="chip model none"></span>`}
      ${prChip || `<span class="chip pr none"></span>`}
      ${thread}
      <time datetime="${esc(item.updated)}">${ago(item.updated, board.generated)}</time>
    </span>
  </li>`;
}

function section(label: string, body: string, extra = ""): string {
  return `<section class="group"${extra}><h2 class="label">${label}</h2>${body}</section>`;
}

function gone(message: string): string {
  return `<p class="empty">${esc(message)}</p>`;
}

export function render(board: Board): string {
  const now = board.generated;
  const items = board.work.items;
  const count = (s: Status) => items.filter((i) => i.status === s).length;
  const openByNumber = new Map((Array.isArray(board.open) ? board.open : []).map((p) => [p.number, p]));
  const mergedByNumber = new Map((Array.isArray(board.merged) ? board.merged : []).map((p) => [p.number, p]));
  const row = (i: Item) => itemRow(i, board, openByNumber, mergedByNumber);

  const engine = Array.isArray(board.runs) ? board.runs.find((r) => r.workflow === "Engine (Windows)") : undefined;
  const engineState = engine ? runState(engine) : undefined;
  const build = engine && engineState
    ? `<a class="stat build" href="${esc(engine.url)}"><i class="dot ${engineState.tone}"></i><span><b>Engine build ${engineState.word}</b><small>${esc(engine.branch)} · ${ago(engine.ended ?? engine.started, now)}</small></span></a>`
    : `<span class="stat build"><i class="dot queued"></i><span><b>Engine build unknown</b><small>${esc(typeof board.runs === "string" ? board.runs : "No run found")}</small></span></span>`;

  const stats = (["working", "blocked", "in review"] as Status[]).map((s) =>
    s === "blocked" && count(s)
      ? `<a class="stat alarm" href="#blocked"><b class="n">${count(s)}</b><span>${s}</span></a>`
      : `<span class="stat"><b class="n">${count(s)}</b><span>${s}</span></span>`).join("");

  const blocked = items.filter((i) => i.status === "blocked");
  const blockedLane = blocked.length
    ? `<section class="lane" id="blocked" aria-label="Blocked"><h2 class="label"><svg class="ic" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="5.5"/><path d="M4.2 11.8l7.6-7.6"/></svg>Blocked</h2><ul class="rows">${blocked.map(row).join("")}</ul></section>`
    : "";

  const areas = AREAS.map((area) => {
    const inArea = items.filter((i) => i.area === area && i.status !== "blocked").sort((a, b) => ORDER[a.status] - ORDER[b.status] || b.updated.localeCompare(a.updated));
    if (!inArea.length) return "";
    const active = inArea.filter((i) => i.status === "working" || i.status === "in review").length;
    return section(`${esc(area)}<small>${active ? `${active} active` : ""}</small>`, `<ul class="rows">${inArea.map(row).join("")}</ul>`, ` id="area-${area.toLowerCase()}"`);
  }).join("");

  const openList = typeof board.open === "string" ? gone(board.open) : board.open.length
    ? `<ul class="rows compact">${board.open.map((p) => `<li><a class="line" href="${esc(p.url)}"><i class="dot ${CHECK_TONE[p.checks]}" title="${CHECK_WORD[p.checks]}"></i><span class="num">#${p.number}</span><span class="t">${esc(p.title)}</span>${p.draft ? `<span class="chip">draft</span>` : ""}<span class="aside">${CHECK_WORD[p.checks]}</span><time>${ago(p.updated, now)}</time></a></li>`).join("")}</ul>`
    : gone("No open pull requests.");

  const cutoff = now.getTime() - MERGED_DAYS * 86400e3;
  const recent = typeof board.merged === "string" ? board.merged : board.merged.filter((p) => Date.parse(p.mergedAt) >= cutoff);
  const mergedList = typeof recent === "string" ? gone(recent) : recent.length
    ? `<ul class="rows compact">${recent.slice(0, MERGED_SHOWN).map((p) => `<li><a class="line" href="${esc(p.url)}"><i class="dot merged"></i><span class="num">#${p.number}</span><span class="t">${esc(p.title)}</span><time>${ago(p.mergedAt, now)}</time></a></li>`).join("")}</ul>${recent.length > MERGED_SHOWN ? `<a class="more" href="https://github.com/${REPO}/pulls?q=is%3Apr+is%3Amerged">${recent.length - MERGED_SHOWN} more on GitHub</a>` : ""}`
    : gone(`Nothing merged in the last ${MERGED_DAYS} days.`);

  const alpha = board.alpha;
  const alphaCard = alpha ? `<section class="alpha" aria-label="Alpha">
    <div class="alpha-head"><span class="eyebrow">Alpha</span>${alpha.version ? `<span class="ver">${esc(alpha.version)}</span>` : ""}</div>
    <h2>${esc(alpha.name)}</h2>
    ${alpha.installerBytes !== undefined
      ? `<p class="sub">Installer built ${ago(alpha.installerDate, now)} · ${bytes(alpha.installerBytes)}</p><a class="file" href="${esc(pathUrl(dirname(alpha.installer!)))}" title="${esc(alpha.installer)}">${ICON.down}<span class="t">${esc(basename(alpha.installer!))}</span></a>`
      : `<p class="sub">${alpha.installer ? `Installer not found at ${esc(alpha.installer)}` : "No installer yet"}</p>`}
    ${alpha.releaseUrl ? `<div class="alpha-links"><a href="${esc(alpha.releaseUrl)}">Release page ${ICON.out}</a>${alpha.downloadUrl ? `<a href="${esc(alpha.downloadUrl)}">Download ${ICON.out}</a>` : ""}</div>` : ""}
  </section>` : "";

  const runsList = typeof board.runs === "string" ? gone(board.runs) : `<ul class="rows compact">${board.runs.map((r) => {
    const st = runState(r);
    const took = r.started ? duration(((r.ended ? Date.parse(r.ended) : now.getTime()) - Date.parse(r.started)) / 1000) : "";
    return `<li><a class="line two" href="${esc(r.url)}"><i class="dot ${st.tone}"></i><span class="t"><b>${esc(r.workflow)}</b><small>${st.word}${took ? ` in ${took}` : ""}${r.branch ? ` · ${esc(r.branch)}` : ""}</small></span><time>${ago(r.ended ?? r.started, now)}</time></a></li>`;
  }).join("")}</ul>`;

  const releaseList = typeof board.releases === "string" ? gone(board.releases) : board.releases.length
    ? `<ul class="rows compact">${board.releases.map((r) => `<li><a class="line" href="https://github.com/${REPO}/releases"><span class="t">${esc(r.name)}</span><span class="chip${r.draft ? "" : " live"}">${r.draft ? "draft" : r.prerelease ? "pre-release" : "published"}</span><time>${ago(r.date, now)}</time></a></li>`).join("")}</ul>`
    : gone("No releases yet.");

  const lap = board.laptop;
  const meter = (label: string, free: number, total: number) => {
    const used = total ? 1 - free / total : 0;
    const tone = free / total < 0.1 ? " low" : "";
    return `<div class="meter${tone}"><div class="meter-top"><span>${label}</span><span><b>${bytes(free)}</b> free of ${bytes(total)}</span></div><div class="bar"><i style="width:${(used * 100).toFixed(1)}%"></i></div></div>`;
  };
  const worktreeBytes = lap.worktrees.reduce((s, w) => s + w.bytes, 0);
  const worktreeList = lap.worktrees.length
    ? `<ul class="rows compact wt">${lap.worktrees.map((w) => `<li><span class="line" title="${esc(join(WORKTREES, w.name))}"><span class="t">${esc(w.branch)}</span>${w.merged ? `<span class="chip" title="This branch's PR is merged; the worktree can go">merged</span>` : ""}<span class="size">${bytes(w.bytes)}</span><time>${ago(w.created, now).replace(" ago", "")}</time></span></li>`).join("")}</ul>`
    : gone(`No worktrees in ${WORKTREES}.`);

  const stamp = now.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });

  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="refresh" content="${REFRESH_SECONDS}">
<meta name="color-scheme" content="light dark">
<title>${count("blocked") ? `${count("blocked")} blocked · ` : ""}${count("working")} working · jaal</title>
<style>${CSS}</style>
</head>
<body>
<div class="window">
  <aside class="side">
    <header class="brand"><span class="mark" aria-hidden="true"></span><span>jaal <b>work</b></span><span class="grow"></span><span class="stamp" title="Refreshes every ${REFRESH_SECONDS} seconds">${stamp}</span></header>
    ${alphaCard}
    ${section("Builds", runsList)}
    ${section("Releases", releaseList)}
    ${section("This laptop", `${meter("Memory", lap.freeRam, lap.totalRam)}${meter(`Disk ${esc(lap.drive)}`, lap.freeDisk, lap.totalDisk)}`)}
    ${section(`Worktrees<small>${lap.worktrees.length} · ${bytes(worktreeBytes)}</small>`, worktreeList)}
  </aside>
  <main class="page">
    <header class="summary">
      <h1>What's happening</h1>
      <div class="stats">${stats}${build}</div>
    </header>
    ${blockedLane}
    <div class="areas">${areas}</div>
    <div class="prs">
      ${section(`Open pull requests<small>${Array.isArray(board.open) ? board.open.length : ""}</small>`, openList)}
      ${section(`Merged, last ${MERGED_DAYS} days<small>${Array.isArray(recent) ? recent.length : ""}</small>`, mergedList)}
    </div>
  </main>
</div>
</body>
</html>
`;
}

function pathUrl(path: string): string {
  return "file:///" + path.replace(/\\/g, "/").split("/").map(encodeURIComponent).join("/").replace(/^([A-Za-z])%3A/, "$1:");
}

const CSS = `
/* jaal's tokens, from docs/design/jaal.html: --h tints the chrome, --ha colors the accent. */
:root {
  --h: 75; --ha: 42;
  --chrome-top: oklch(0.932 0.014 var(--h)); --chrome-bottom: oklch(0.9 0.02 var(--h));
  --ink: oklch(0.27 0.012 var(--h)); --ink-2: oklch(0.52 0.018 var(--h)); --ink-3: oklch(0.62 0.022 var(--h));
  --fill: oklch(0.35 0.04 var(--h) / .085); --fill-hover: oklch(0.35 0.04 var(--h) / .05); --line: oklch(0.35 0.04 var(--h) / .14); --line-strong: oklch(0.35 0.04 var(--h) / .3);
  --accent: oklch(0.58 0.15 var(--ha)); --accent-ink: oklch(0.47 0.14 var(--ha)); --accent-fill: oklch(0.58 0.15 var(--ha) / .14);
  --danger: oklch(0.55 0.19 27); --danger-fill: oklch(0.55 0.19 27 / .09); --danger-line: oklch(0.55 0.19 27 / .28);
  --review: oklch(0.62 0.13 85); --done: oklch(0.58 0.11 150); --merged: oklch(0.52 0.12 320);
  --raised: #fff; --raised-shadow: 0 0 0 .5px oklch(0.3 0.04 var(--h) / .12), 0 1px 2.5px oklch(0.3 0.04 var(--h) / .16);
  --page-shadow: 0 0 0 .5px oklch(0.3 0.04 var(--h) / .16), 0 2px 10px oklch(0.3 0.04 var(--h) / .12);
  --page: oklch(0.992 0.003 var(--h));
}
@media (prefers-color-scheme: dark) {
  :root {
    --chrome-top: oklch(0.255 0.016 var(--h)); --chrome-bottom: oklch(0.215 0.018 var(--h));
    --ink: oklch(0.94 0.006 var(--h)); --ink-2: oklch(0.74 0.012 var(--h)); --ink-3: oklch(0.6 0.014 var(--h));
    --fill: oklch(1 0 0 / .075); --fill-hover: oklch(1 0 0 / .045); --line: oklch(1 0 0 / .1); --line-strong: oklch(1 0 0 / .24);
    --accent: oklch(0.76 0.13 var(--ha)); --accent-ink: oklch(0.83 0.11 var(--ha)); --accent-fill: oklch(0.76 0.13 var(--ha) / .2);
    --danger: oklch(0.74 0.15 27); --danger-fill: oklch(0.74 0.15 27 / .1); --danger-line: oklch(0.74 0.15 27 / .3);
    --review: oklch(0.8 0.12 88); --done: oklch(0.76 0.12 150); --merged: oklch(0.74 0.1 320);
    --raised: oklch(1 0 0 / .1); --raised-shadow: 0 0 0 .5px oklch(1 0 0 / .07), 0 1px 2px oklch(0 0 0 / .3);
    --page-shadow: 0 0 0 .5px oklch(1 0 0 / .1), 0 2px 10px oklch(0 0 0 / .35);
    --page: oklch(0.235 0.012 var(--h));
  }
}
* { box-sizing: border-box; }
html { background: var(--chrome-bottom); }
body { margin: 0; min-height: 100vh; background: linear-gradient(180deg, var(--chrome-top), var(--chrome-bottom)) fixed; color: var(--ink); font: 13px/1.4 "Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, sans-serif; -webkit-font-smoothing: antialiased; font-variant-numeric: tabular-nums; }
a { color: inherit; text-decoration: none; }
a:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 6px; }
ul { list-style: none; margin: 0; padding: 0; }
h1, h2 { margin: 0; font: inherit; }
.ic { width: 14px; height: 14px; flex: none; fill: none; stroke: currentColor; stroke-width: 1.4; stroke-linecap: round; stroke-linejoin: round; }
.grow { flex: 1; }

/* The board is drawn as a jaal window: the sidebar on the chrome, the work on a raised page. */
.window { display: grid; grid-template-columns: 300px minmax(0, 1fr); gap: 0 8px; max-width: 1480px; margin: 0 auto; padding: 8px 8px 8px 0; min-height: 100vh; }
.side { padding: 0 10px 24px 14px; display: flex; flex-direction: column; gap: 18px; min-width: 0; }
.page { background: var(--page); border-radius: 10px; box-shadow: var(--page-shadow); padding: 26px 32px 40px; min-width: 0; }

.brand { display: flex; align-items: center; gap: 9px; height: 42px; padding: 0 4px; color: var(--ink-2); font-size: 13px; }
.brand b { color: var(--ink); font-weight: 600; }
.mark { width: 16px; height: 16px; border-radius: 5px; background: linear-gradient(135deg, var(--accent), oklch(0.66 0.13 calc(var(--ha) + 30))); box-shadow: inset 0 0 0 .5px oklch(0 0 0 / .15); }
.stamp { font-size: 11.5px; color: var(--ink-3); }

.label { display: flex; align-items: baseline; gap: 8px; height: 24px; padding: 0 9px; font-size: 11.5px; font-weight: 600; color: var(--ink-2); }
.label small { font-weight: 400; color: var(--ink-3); }
.label .ic { align-self: center; color: var(--danger); margin-left: -1px; }
.empty { margin: 2px 9px; color: var(--ink-3); font-size: 12px; }

/* Sidebar rows: the same 30px rows as jaal's tab list. */
.rows.compact li { display: block; }
.line { display: flex; align-items: center; gap: 8px; min-height: 30px; padding: 0 9px; border-radius: 8px; min-width: 0; }
a.line:hover { background: var(--fill-hover); }
.line .t { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.line.two { padding-top: 5px; padding-bottom: 5px; align-items: flex-start; }
.line.two .dot { margin-top: 5px; }
.line.two b { display: block; font-weight: 500; }
.line small, .line time, .line .aside, .line .size { font-size: 11.5px; color: var(--ink-3); }
.line small { display: block; overflow: hidden; text-overflow: ellipsis; }
.line time { flex: none; min-width: 52px; text-align: right; }
.line .num { color: var(--ink-3); flex: none; min-width: 30px; }
.line .size { flex: none; min-width: 48px; text-align: right; color: var(--ink-2); }
.wt .line { min-height: 26px; }
.wt time { min-width: 28px; }

.dot { width: 8px; height: 8px; border-radius: 50%; flex: none; background: var(--ink-3); }
.dot.working { background: var(--accent); box-shadow: 0 0 0 3px var(--accent-fill); }
.dot.blocked { background: var(--danger); }
.dot.in-review { background: var(--review); }
.dot.queued { background: transparent; box-shadow: inset 0 0 0 1.5px var(--line-strong); }
.dot.done { background: var(--done); }
.dot.merged { background: var(--merged); }

.chip { flex: none; display: inline-flex; align-items: center; gap: 5px; height: 20px; padding: 0 7px; border-radius: 6px; background: var(--fill); color: var(--ink-2); font-size: 11px; font-weight: 500; }
.chip.live { background: oklch(from var(--done) l c h / .16); color: var(--ink); }
.chip .dot { width: 6px; height: 6px; box-shadow: none; }

/* Alpha: the one raised card in the sidebar. */
.alpha { background: var(--raised); box-shadow: var(--raised-shadow); border-radius: 10px; padding: 12px 12px 10px; display: flex; flex-direction: column; gap: 4px; }
.alpha-head { display: flex; align-items: center; justify-content: space-between; }
.eyebrow { font-size: 11px; font-weight: 600; color: var(--accent-ink); letter-spacing: .02em; }
.ver { font: 500 11.5px/1 ui-monospace, "Cascadia Mono", Consolas, monospace; color: var(--ink-2); background: var(--fill); padding: 4px 6px; border-radius: 5px; }
.alpha h2 { font-size: 15px; font-weight: 600; letter-spacing: -.01em; }
.alpha .sub { margin: 0; font-size: 11.5px; color: var(--ink-3); }
.file { display: flex; align-items: center; gap: 8px; margin-top: 6px; height: 32px; padding: 0 9px; border-radius: 8px; background: var(--fill); color: var(--ink); font-size: 12.5px; }
.file .ic { color: var(--accent-ink); }
.file .t { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.file:hover { background: var(--line); }
.alpha-links { display: flex; gap: 14px; margin-top: 4px; padding: 0 2px; font-size: 12px; color: var(--ink-2); }
.alpha-links a { display: inline-flex; align-items: center; gap: 4px; height: 24px; }
.alpha-links a:hover { color: var(--accent-ink); }
.alpha-links .ic { width: 12px; height: 12px; }

.meter { padding: 4px 9px 8px; }
.meter-top { display: flex; justify-content: space-between; font-size: 12px; color: var(--ink-2); margin-bottom: 6px; }
.meter-top b { color: var(--ink); font-weight: 600; }
.bar { height: 4px; border-radius: 2px; background: var(--fill); overflow: hidden; }
.bar i { display: block; height: 100%; border-radius: 2px; background: var(--ink-3); }
.meter.low .bar i { background: var(--danger); }
.meter.low .meter-top b { color: var(--danger); }

/* Summary: the first thing on the page answers "what's happening". */
.summary { margin-bottom: 26px; }
.summary h1 { font-size: 12px; font-weight: 600; color: var(--ink-3); margin-bottom: 10px; }
.stats { display: flex; flex-wrap: wrap; align-items: stretch; gap: 8px; }
.stat { display: flex; align-items: baseline; gap: 8px; padding: 10px 16px 10px 14px; border-radius: 10px; background: var(--fill-hover); color: var(--ink-2); font-size: 13px; }
.stat:hover { background: var(--fill); }
.stat .n { font-size: 28px; line-height: 1; font-weight: 600; letter-spacing: -.02em; color: var(--ink); }
.stat.alarm { background: var(--danger-fill); color: var(--danger); }
.stat.alarm .n { color: var(--danger); }
.stat.build { align-items: center; gap: 10px; margin-left: auto; padding-right: 18px; }
.stat.build b { display: block; color: var(--ink); font-weight: 600; }
.stat.build small { display: block; font-size: 11.5px; color: var(--ink-3); }
.stat.build .dot { width: 10px; height: 10px; }

/* Work rows: status, what, then one column of meta so chips line up down the page. */
.rows .item { display: grid; grid-template-columns: 8px minmax(0, 1fr) auto; align-items: center; gap: 12px; padding: 8px 10px; border-radius: 8px; }
.rows .item:hover { background: var(--fill-hover); }
.item .what { min-width: 0; display: flex; flex-direction: column; gap: 1px; }
.item .title { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.item .now { color: var(--ink-3); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.item .meta { display: grid; grid-template-columns: 70px 46px 58px 26px 56px; align-items: center; gap: 6px; justify-items: start; }
.item .meta time { justify-self: end; font-size: 11.5px; color: var(--ink-3); }
.status-word { font-size: 11.5px; color: var(--ink-3); }
.status-word.working { color: var(--accent-ink); }
.status-word.blocked { color: var(--danger); font-weight: 600; }
.status-word.in-review { color: oklch(from var(--review) calc(l - .12) c h); }
.chip.model.opus { background: var(--accent-fill); color: var(--accent-ink); }
.chip.none { visibility: hidden; }
.chip.pr:hover { background: var(--line); color: var(--ink); }
.icon-link { width: 26px; height: 26px; display: grid; place-items: center; border-radius: 7px; color: var(--ink-3); }
.icon-link:hover { background: var(--fill); color: var(--ink); }
.icon-link .ic { width: 15px; height: 15px; }
.item.quiet .title { color: var(--ink-2); font-weight: 400; }
.item.quiet .dot { opacity: .7; }

.areas { display: grid; gap: 22px; }
.areas .group { border-top: 1px solid var(--line); padding-top: 12px; }
.areas .group:first-child { border-top: 0; padding-top: 0; }
.areas .label { margin-bottom: 2px; font-size: 12px; color: var(--ink); }

/* The blocked lane sits above everything else and is the only red block on the page. */
.lane { margin: 0 0 26px; padding: 10px 6px 6px; border-radius: 12px; background: var(--danger-fill); box-shadow: inset 0 0 0 1px var(--danger-line); }
.lane .label { color: var(--danger); font-size: 12px; }
.lane .item:hover { background: var(--danger-fill); }
.lane .item .title { font-weight: 600; }
.lane .item .now { color: var(--ink-2); white-space: normal; }

.more { display: inline-block; margin: 4px 9px 0; font-size: 12px; color: var(--ink-2); }
.more:hover { color: var(--accent-ink); }
.prs { display: grid; grid-template-columns: repeat(auto-fit, minmax(340px, 1fr)); gap: 22px 28px; margin-top: 30px; padding-top: 16px; border-top: 1px solid var(--line); }

@media (prefers-color-scheme: dark) {
  .status-word.in-review { color: var(--review); }
  .mark { box-shadow: inset 0 0 0 .5px oklch(1 0 0 / .2); }
}
@media (max-width: 1100px) {
  .window { grid-template-columns: 260px minmax(0, 1fr); }
  .page { padding: 22px 22px 32px; }
  .item .meta { grid-template-columns: 46px 58px 26px 52px; }
  .item .status-word { display: none; }
}
@media (max-width: 820px) {
  .window { grid-template-columns: 1fr; padding: 8px; }
  .page { order: -1; }
  .side { padding: 8px 4px 24px; }
  .stat.build { margin-left: 0; }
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
