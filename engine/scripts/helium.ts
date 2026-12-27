// `bun engine/scripts/helium.ts --check`: the vendored Helium patches match
// engine/patches/helium/decisions.tsv, the series block and NOTICE. Needs no
// Chromium checkout.
//
// `bun engine/scripts/helium.ts refresh --helium <dir> --windows <dir> --macos <dir>`
// rewrites engine/patches/helium/patches and the series block from Helium's
// three checkouts at helium.lock's commits. docs/engine-helium.md › Vendoring
// has the rules.

import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { parseArgs } from "node:util";
import { ENGINE, chromiumSrc, filesAtCommit, lock, run } from "./lib";

const REPOS = ["helium", "helium-windows", "helium-macos"] as const;
type Repo = (typeof REPOS)[number];
// take and adapt rows are vendored; a rewrite row is replaced by the jaal
// patch its reason names, so it has no vendored copy.
const DECISIONS = ["take", "adapt", "skip", "rewrite"] as const;
type Decision = (typeof DECISIONS)[number];
type Row = { repo: Repo; patch: string; decision: Decision; reason: string; drop: string[] };

const BEGIN = "# helium:begin";
const END = "# helium:end";

function readDecisions(engine: string): Row[] {
  const lines = readFileSync(join(engine, "patches", "helium", "decisions.tsv"), "utf8").split("\n").filter(Boolean);
  return lines.slice(1).map((line, i) => {
    const [repo, patch, decision, reason, drop = ""] = line.split("\t");
    if (!REPOS.includes(repo as Repo)) throw new Error(`decisions.tsv row ${i + 2}: unknown repo ${repo}`);
    if (!DECISIONS.includes(decision as Decision)) throw new Error(`decisions.tsv row ${i + 2}: unknown decision ${decision}`);
    return { repo: repo as Repo, patch, decision: decision as Decision, reason, drop: drop.split(",").filter(Boolean) };
  });
}

const vendored = (rows: Row[]) => rows.filter((row) => row.decision === "take" || row.decision === "adapt");
const seriesEntry = (row: Row) => `helium/patches/${row.repo}/${row.patch}`;

function readHeliumLock(engine: string): Record<string, string> {
  const text = readFileSync(join(engine, "patches", "helium", "helium.lock"), "utf8");
  return Object.fromEntries([...text.matchAll(/^(\S+) = "([^"]+)"$/gm)].map((m) => [m[1], m[2]]));
}

function seriesBlock(engine: string): { lines: string[]; start: number; end: number } {
  const lines = readFileSync(join(engine, "patches", "series"), "utf8").split("\n");
  const start = lines.indexOf(BEGIN);
  const end = lines.indexOf(END);
  return { lines, start, end };
}

// Every reason the vendored patches disagree with decisions.tsv, the series
// block or NOTICE.
export function checkVendored(engine: string): string[] {
  const problems: string[] = [];
  const rows = readDecisions(engine);
  const seen = new Set<string>();
  for (const row of rows) {
    const key = `${row.repo}/${row.patch}`;
    if (seen.has(key)) problems.push(`decisions.tsv lists ${key} twice`);
    seen.add(key);
  }
  const dir = join(engine, "patches", "helium", "patches");
  const want = vendored(rows).map((row) => `${row.repo}/${row.patch}`);
  const have = existsSync(dir)
    ? [...new Bun.Glob("**/*.patch").scanSync({ cwd: dir, onlyFiles: true })].map((path) => path.replaceAll("\\", "/"))
    : [];
  for (const path of want) if (!have.includes(path)) problems.push(`${path} is take or adapt but has no file under patches/helium/patches`);
  for (const path of have) if (!want.includes(path)) problems.push(`patches/helium/patches/${path} has no take or adapt row`);

  const { lines, start, end } = seriesBlock(engine);
  if (start < 0 || end < start) {
    problems.push(`engine/patches/series has no ${BEGIN} … ${END} block`);
  } else {
    const block = lines.slice(start + 1, end).map((line) => line.trim()).filter((line) => line && !line.startsWith("#"));
    const expected = vendored(rows).map(seriesEntry);
    if (block.join("\n") !== expected.join("\n")) problems.push("the series block differs from decisions.tsv's take and adapt rows in order; run helium.ts refresh");
  }
  const entries = lines.map((line) => line.trim());
  for (const row of rows.filter((r) => r.decision === "rewrite")) {
    const named = /jaal\/[\w-]+\.patch/.exec(row.reason)?.[0];
    if (!named) problems.push(`${row.repo}/${row.patch} is rewrite but its reason names no jaal patch`);
    else if (existsSync(join(engine, "patches", named)) && !entries.includes(named)) problems.push(`${named} replaces ${row.patch} but isn't in the series`);
  }

  const notice = readFileSync(join(engine, "patches", "helium", "NOTICE"), "utf8");
  const heliumLock = readHeliumLock(engine);
  for (const repo of REPOS) {
    const commit = heliumLock[`${repo}.commit`];
    if (!commit) problems.push(`helium.lock has no ${repo}.commit`);
    else if (!notice.includes(commit)) problems.push(`NOTICE doesn't name ${repo} at ${commit}`);
  }
  return problems;
}

type Section = { path: string; text: string };

// Splits a unified diff into one section per file. Hunk lengths decide where a
// hunk ends, so a removed line that starts with "-- " can't start a file.
export function splitPatch(text: string): Section[] {
  const lines = text.split("\n");
  const sections: Section[] = [];
  let current: string[] = [];
  let path = "";
  const flush = () => {
    if (path) sections.push({ path, text: `${current.join("\n")}\n` });
    current = [];
    path = "";
  };
  const strip = (name: string) => name.replace(/\t.*$/, "").replace(/^[ab]\//, "").trim();
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (line.startsWith("diff ")) {
      flush();
      current.push(line);
    } else if (line.startsWith("--- ") && lines[i + 1]?.startsWith("+++ ")) {
      if (current.some((l) => l.startsWith("@@"))) flush();
      const from = strip(line.slice(4));
      const to = strip(lines[i + 1].slice(4));
      path = to === "/dev/null" ? from : to;
      current.push(line, lines[i + 1]);
      i++;
    } else if (line.startsWith("@@")) {
      const counts = /^@@ -\d+(?:,(\d+))? \+\d+(?:,(\d+))? @@/.exec(line);
      if (!counts) throw new Error(`bad hunk header: ${line}`);
      let old = Number(counts[1] ?? 1);
      let add = Number(counts[2] ?? 1);
      current.push(line);
      while ((old > 0 || add > 0) && i + 1 < lines.length) {
        const body = lines[++i];
        current.push(body);
        if (body.startsWith("\\")) continue;
        if (body.startsWith("-")) old--;
        else if (body.startsWith("+")) add--;
        else { old--; add--; }
      }
      if (lines[i + 1]?.startsWith("\\")) current.push(lines[++i]);
    } else if (path || current.length) {
      current.push(line);
    }
  }
  flush();
  return sections;
}

function gnuPatch(): string {
  const git = "C:\\Program Files\\Git\\usr\\bin\\patch.exe";
  return process.platform === "win32" && existsSync(git) ? git : "patch";
}

function nestedRepo(src: string, path: string): string | undefined {
  let dir = dirname(path);
  while (dir && dir !== ".") {
    if (existsSync(join(src, dir, ".git"))) return dir;
    dir = dirname(dir);
  }
  return undefined;
}

// The exact diff from `before` to `after` for `paths`, with a/ and b/ paths
// relative to the Chromium root.
function exactDiff(work: string, paths: string[]): string {
  const r = Bun.spawnSync([
    "git", "-c", "core.autocrlf=false", "-c", "core.quotepath=false", "diff", "--no-index", "--no-renames",
    "--no-color", "--full-index", "before", "after",
  ], { cwd: work, stdout: "pipe", stderr: "pipe" });
  if (r.exitCode !== 0 && r.exitCode !== 1) throw new Error(`git diff failed: ${r.stderr.toString()}`);
  const text = r.stdout.toString()
    .replace(/^(diff --git a\/)(?:before|after)\/(\S+) b\/(?:before|after)\//gm, "$1$2 b/")
    .replace(/^(--- a\/|\+\+\+ b\/)(?:before|after)\//gm, "$1");
  const touched = new Set(splitPatch(text).map((s) => s.path));
  for (const path of paths) if (!touched.has(path)) throw new Error(`${path} didn't change`);
  return text;
}

function copyInto(from: string, to: string, paths: string[]) {
  rmSync(to, { recursive: true, force: true });
  mkdirSync(to, { recursive: true });
  for (const path of paths) {
    if (!existsSync(join(from, path))) continue;
    mkdirSync(dirname(join(to, path)), { recursive: true });
    writeFileSync(join(to, path), readFileSync(join(from, path)));
  }
}

function refresh(dirs: Record<Repo, string>) {
  const heliumLock = readHeliumLock(ENGINE);
  for (const repo of REPOS) {
    const head = run(["git", "rev-parse", "HEAD"], dirs[repo]).out.trim();
    if (head !== heliumLock[`${repo}.commit`]) throw new Error(`${dirs[repo]} is at ${head}, helium.lock wants ${heliumLock[`${repo}.commit`]}`);
    if (run(["git", "status", "--porcelain"], dirs[repo]).out.trim()) throw new Error(`${dirs[repo]} has local changes`);
  }
  const rows = readDecisions(ENGINE);
  for (const repo of REPOS) {
    const listed = readFileSync(join(dirs[repo], "patches", "series"), "utf8").split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
    const known = rows.filter((row) => row.repo === repo).map((row) => row.patch);
    const unknown = listed.filter((patch) => !known.includes(patch));
    const gone = known.filter((patch) => !listed.includes(patch));
    if (unknown.length) throw new Error(`${repo} patches with no decisions.tsv row:\n  ${unknown.join("\n  ")}`);
    if (gone.length) throw new Error(`decisions.tsv rows for patches ${repo} no longer has:\n  ${gone.join("\n  ")}`);
    if (listed.join("\n") !== known.join("\n")) throw new Error(`decisions.tsv's ${repo} rows aren't in series order`);
  }

  const src = chromiumSrc();
  const taken = vendored(rows).map((row) => {
    const sections = splitPatch(readFileSync(join(dirs[row.repo], "patches", row.patch), "utf8"));
    for (const drop of row.drop) if (!sections.some((s) => s.path === drop)) throw new Error(`${row.patch} doesn't touch ${drop}, which decisions.tsv drops`);
    return { row, sections: sections.filter((s) => !row.drop.includes(s.path)) };
  });
  const paths = [...new Set(taken.flatMap(({ sections }) => sections.map((s) => s.path)))];
  const nested = paths.flatMap((path) => { const repo = nestedRepo(src, path); return repo ? [`${path} (in ${repo})`] : []; });
  if (nested.length) throw new Error(`taken patches touch nested repos, which apply.ts can't restore:\n  ${nested.join("\n  ")}`);

  const work = mkdtempSync(join(tmpdir(), "jaal-helium-"));
  const tree = join(work, "tree");
  const out = join(ENGINE, "patches", "helium", "patches");
  const fuzzed: string[] = [];
  try {
    for (const [path, data] of filesAtCommit(src, lock().commit, paths)) {
      mkdirSync(dirname(join(tree, path)), { recursive: true });
      writeFileSync(join(tree, path), data);
    }
    rmSync(out, { recursive: true, force: true });
    for (const { row, sections } of taken) {
      const files = sections.map((s) => s.path);
      copyInto(tree, join(work, "before"), files);
      const r = Bun.spawnSync([gnuPatch(), "-p1", "-N", "-F3", "--binary", "--no-backup-if-mismatch", "-r", "-"], {
        cwd: tree, stdin: Buffer.from(sections.map((s) => s.text).join("")), stdout: "pipe", stderr: "pipe",
      });
      const said = r.stdout.toString() + r.stderr.toString();
      if (r.exitCode !== 0) throw new Error(`${row.repo}/${row.patch} doesn't apply:\n${said}`);
      if (/with fuzz/.test(said)) fuzzed.push(`${row.repo}/${row.patch}`);
      copyInto(tree, join(work, "after"), files);
      const target = join(out, row.repo, row.patch);
      mkdirSync(dirname(target), { recursive: true });
      writeFileSync(target, exactDiff(work, files));
    }
  } finally {
    rmSync(work, { recursive: true, force: true });
  }

  const { lines, start, end } = seriesBlock(ENGINE);
  const block = [BEGIN, "# Written by engine/scripts/helium.ts refresh from patches/helium/decisions.tsv.", ...vendored(rows).map(seriesEntry), END];
  const next = start >= 0 && end > start ? [...lines.slice(0, start), ...block, ...lines.slice(end + 1)] : [...block, ...lines];
  writeFileSync(join(ENGINE, "patches", "series"), next.join("\n"));
  console.log(`wrote ${taken.length} patches to ${relative(process.cwd(), out)}`);
  console.log(`needed fuzz (${fuzzed.length}):${fuzzed.map((p) => `\n  ${p}`).join("")}`);
}

if (import.meta.main) {
  const { values, positionals } = parseArgs({
    args: process.argv.slice(2), allowPositionals: true,
    options: { check: { type: "boolean" }, helium: { type: "string" }, windows: { type: "string" }, macos: { type: "string" } },
  });
  if (values.check) {
    const problems = checkVendored(ENGINE);
    if (problems.length) {
      console.error(problems.map((p) => `FAIL ${p}`).join("\n"));
      process.exit(1);
    }
    console.log(`ok: ${vendored(readDecisions(ENGINE)).length} Helium patches match decisions.tsv, the series and NOTICE`);
  } else if (positionals[0] === "refresh" && values.helium && values.windows && values.macos) {
    refresh({ helium: values.helium, "helium-windows": values.windows, "helium-macos": values.macos });
  } else {
    console.error("usage: helium.ts --check | refresh --helium <dir> --windows <dir> --macos <dir>");
    process.exit(2);
  }
}
