import { mkdirSync, realpathSync } from "node:fs";
import { homedir } from "node:os";
import { isAbsolute, join, normalize, resolve } from "node:path";
import { REPO, chromiumSrc, run } from "./lib";

const windows = process.platform === "win32";
const samePath = (a: string, b: string) => windows
  ? normalize(a).toLowerCase() === normalize(b).toLowerCase()
  : normalize(a) === normalize(b);
const git = (args: string[], cwd = REPO) => run(["git", ...args], cwd).out.trim();

function create(branch: string) {
  git(["check-ref-format", "--branch", branch]);
  const parent = join(homedir(), ".t3", "worktrees", "jaal");
  mkdirSync(parent, { recursive: true });
  const path = join(parent, branch.replace(/[\\/:*?"<>|]/g, "-"));
  git(["fetch", "--no-write-fetch-head", "origin"]);
  git(["worktree", "add", "-b", branch, "--", path, "origin/main"]);

  if (windows) {
    const quote = (value: string) => `'${value.replaceAll("'", "''")}'`;
    console.log(`Set-Location -LiteralPath ${quote(path)}`);
    console.log(`$env:JAAL_CHROMIUM_SRC = ${quote(chromiumSrc())}`);
  } else {
    console.log(`cd '${path.replaceAll("'", "'\\''")}'`);
  }
  console.log("Cargo reads the shared sccache settings from .cargo/config.toml. This checkout builds into its own target directory.");
}

function done(requested?: string) {
  const target = realpathSync(requested ? resolve(requested) : REPO);
  const worktrees = git(["worktree", "list", "--porcelain", "-z"]).split("\0")
    .filter((field) => field.startsWith("worktree "))
    .map((field) => field.slice("worktree ".length));
  const [main] = worktrees;
  if (!main || !isAbsolute(main)) throw new Error("Cannot locate the primary checkout.");
  const primary = realpathSync(main);
  if (samePath(target, primary) || !worktrees.slice(1).some((path) => samePath(path, target))) {
    throw new Error(`Refusing to remove ${target}. Select a linked jaal worktree.`);
  }

  const branchRef = git(["symbolic-ref", "HEAD"], target);
  const branch = branchRef.slice("refs/heads/".length);
  const head = git(["rev-parse", "HEAD"], target);
  if (git(["status", "--porcelain", "--untracked-files=all", "--ignore-submodules=none"], target)) {
    throw new Error(`Refusing to remove ${target}. Commit or move the worktree's changes first.`);
  }

  // Read live refs so a stale remote-tracking branch can't authorize deletion.
  // Main also covers branches GitHub deleted after a merge.
  const refs = [branchRef, "refs/heads/main"];
  const remoteHeads = git(["ls-remote", "--heads", "origin", ...refs], target)
    .split(/\r?\n/).filter(Boolean).map((line) => line.split("\t")[0]);
  const onRemote = () => remoteHeads.some((tip) => tip === head ||
    run(["git", "merge-base", "--is-ancestor", head, tip], target, { allowFail: true }).ok);
  if (!onRemote()) {
    git(["fetch", "--no-write-fetch-head", "origin"], target);
    if (!onRemote()) throw new Error(`Refusing to remove ${target}. Push ${branch} to origin first.`);
  }

  if (git(["rev-parse", "HEAD"], target) !== head || git(["symbolic-ref", "HEAD"], target) !== branchRef) {
    throw new Error(`The branch in ${target} changed. Run done again.`);
  }
  process.chdir(primary);
  git(["worktree", "remove", "--", target], primary);
  if (git(["rev-parse", branchRef], primary) !== head) {
    throw new Error(`Removed ${target}. Kept ${branch} because it moved during cleanup.`);
  }
  git(["branch", "-D", "--", branch], primary);
  console.log(`Removed ${target} and local branch ${branch}.`);
}

const [action, argument, ...extra] = process.argv.slice(2);
try {
  if (action === "new" && argument && extra.length === 0) create(argument);
  else if (action === "done" && extra.length === 0) done(argument);
  else throw new Error("Usage: bun engine/scripts/worktree.ts new <branch> | done [<path>]");
} catch (error) {
  console.error(error instanceof Error ? error.message : error);
  process.exitCode = 1;
}
