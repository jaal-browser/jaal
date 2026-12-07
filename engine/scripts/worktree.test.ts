import { expect, test } from "bun:test";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { run } from "./lib";

test("new starts at origin/main and done protects unpublished work", () => {
  const temporary = mkdtempSync(join(tmpdir(), "jaal-worktree-test-"));
  const origin = join(temporary, "origin.git");
  const primary = join(temporary, "primary");
  const scripts = join(primary, "engine", "scripts");
  const branch = "work/testing";
  const worktree = join(temporary, ".t3", "worktrees", "jaal", "work-testing");
  const git = (args: string[], cwd = primary) => run(["git", ...args], cwd).out.trim();
  const command = (...args: string[]) => Bun.spawnSync([process.execPath, join(scripts, "worktree.ts"), ...args], {
    cwd: primary,
    env: { ...process.env, HOME: temporary, USERPROFILE: temporary },
  });

  try {
    mkdirSync(scripts, { recursive: true });
    git(["init", "--bare", "-b", "main", origin]);
    git(["init", "-b", "main"]);
    git(["config", "user.name", "Worktree Test"]);
    git(["config", "user.email", "worktree@example.test"]);
    writeFileSync(join(primary, ".gitignore"), "target/\nlocal-notes.txt\n");
    for (const name of ["worktree.ts", "lib.ts"]) copyFileSync(join(import.meta.dir, name), join(scripts, name));
    git(["add", "."]);
    git(["commit", "-m", "Initial commit"]);
    git(["remote", "add", "origin", origin]);
    git(["push", "origin", "main"]);
    git(["commit", "--allow-empty", "-m", "Local only"]);

    const created = command("new", branch);
    expect(created.stderr.toString()).toBe("");
    expect(created.exitCode).toBe(0);
    expect(git(["rev-parse", "HEAD"], worktree)).toBe(git(["rev-parse", "origin/main"]));
    expect(existsSync(join(worktree, "target"))).toBe(false);
    expect(command("done", primary).stderr.toString()).toContain("Select a linked jaal worktree");

    const notes = join(worktree, "local-notes.txt");
    writeFileSync(notes, "keep my ignored notes");
    expect(command("done", worktree).stderr.toString()).toContain("Commit or move the worktree's changes first");
    expect(existsSync(notes)).toBe(true);
    rmSync(notes);

    const untracked = join(worktree, "keep.txt");
    writeFileSync(untracked, "keep my work");
    expect(command("done", worktree).stderr.toString()).toContain("Commit or move the worktree's changes first");
    expect(existsSync(untracked)).toBe(true);
    git(["add", "keep.txt"], worktree);
    git(["commit", "-m", "Unpublished change"], worktree);
    expect(command("done", worktree).stderr.toString()).toContain(`Push ${branch} to origin first`);
    expect(existsSync(untracked)).toBe(true);

    const published = "refs/heads/published/testing";
    git(["push", "origin", `HEAD:${published}`], worktree);
    mkdirSync(join(worktree, "target"));
    writeFileSync(join(worktree, "target", "compiler-output"), "generated");
    const removed = command("done", worktree);
    expect(removed.stderr.toString()).toBe("");
    expect(removed.exitCode).toBe(0);
    expect(existsSync(worktree)).toBe(false);
    expect(git(["branch", "--list", branch])).toBe("");
    expect(git(["ls-remote", "origin", published])).toContain(published);
  } finally {
    rmSync(temporary, { recursive: true, force: true });
  }
}, 30_000);
