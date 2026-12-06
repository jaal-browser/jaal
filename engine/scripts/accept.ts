// Helpers the engine acceptance scripts share: recording checks, driving the
// window through win-input.ps1, and starting and stopping the engine.

import { existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { ENGINE, REPO, chromiumSrc } from "./lib";

/// The engine build the checks run. JAAL_ENGINE_OUT points them at another
/// folder, such as a hardlinked copy of out/Release with this branch's
/// jaal_ui.dll, while someone else rebuilds the checkout's own.
export const OUT = process.env.JAAL_ENGINE_OUT || join(chromiumSrc(), "out", "Release");
export const EXE = join(OUT, "chrome.exe");
/// Where the engine looks for the UI library.
export const UI_LIBRARY = join(OUT, "jaal_ui.dll");
const helper = join(ENGINE, "scripts", "win-input.ps1");

/// One check at a time on this machine, across every worktree: the checks
/// use fixed DevTools and page ports, and two agents running checks at once
/// had them answer each other's browsers and time out. Taken when a check
/// script loads this file, before it opens a port; let go when it exits.
function holdChecksLock() {
  const lock = join(tmpdir(), "jaal-checks.lock");
  const owner = join(lock, "pid");
  const alive = (pid: number) => {
    try {
      process.kill(pid, 0);
      return true;
    } catch {
      return false;
    }
  };
  let told = false;
  for (;;) {
    try {
      mkdirSync(lock);
      writeFileSync(owner, String(process.pid));
      break;
    } catch {
      const pid = Number(existsSync(owner) ? readFileSync(owner, "utf8") : NaN);
      // A holder that died without letting go, or one that hasn't written
      // its pid yet (then the next try sees it).
      const orphaned = !existsSync(owner) && existsSync(lock) && Date.now() - statSync(lock).mtimeMs > 10_000;
      if ((Number.isFinite(pid) && pid > 0 && !alive(pid)) || orphaned) {
        rmSync(lock, { recursive: true, force: true });
        continue;
      }
      if (!told) {
        console.log(`waiting for another check to finish (${Number.isFinite(pid) ? `pid ${pid}` : "starting"}, ${lock})`);
        told = true;
      }
      Bun.sleepSync(1000);
    }
  }
  process.on("exit", () => {
    if (existsSync(owner) && readFileSync(owner, "utf8") === String(process.pid)) {
      rmSync(lock, { recursive: true, force: true });
    }
  });
}

if (/^(check-|acceptance|bench)/.test(basename(Bun.main))) holdChecksLock();

export type Rect = { left: number; top: number; right: number; bottom: number };

const report: [string, boolean, string][] = [];

export function record(name: string, ok: boolean, detail: string) {
  report.push([name, ok, detail]);
  console.log(`${ok ? "PASS" : "FAIL"} ${name}: ${detail}`);
}

/// Prints the tally and returns the process exit code.
export function finish(): number {
  const failed = report.filter(([, ok]) => !ok).length;
  console.log(failed ? `${failed} of ${report.length} checks failed` : `all ${report.length} checks passed`);
  return failed ? 1 : 0;
}

/// Runs one win-input.ps1 command and returns what it printed.
export function ps(...args: (string | number)[]): string {
  const r = Bun.spawnSync(
    ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", helper, ...args.map(String)],
    { stdout: "pipe", stderr: "pipe" },
  );
  if (r.exitCode !== 0) throw new Error(`win-input ${args.join(" ")}: ${r.stderr.toString()}`);
  return r.stdout.toString().trim();
}

export function psCommand(command: string): string {
  return Bun.spawnSync(["powershell", "-NoProfile", "-Command", command], { stdout: "pipe" }).stdout.toString().trim();
}

export const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function waitFor<T>(what: string, timeoutMs: number, probe: () => T | undefined | false | null): Promise<T> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const value = probe();
    if (value) return value;
    await sleep(200);
  }
  throw new Error(`timed out after ${timeoutMs} ms waiting for ${what}`);
}

export function freshDir(dir: string): string {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  return dir;
}

export function profileDir(group: string, name: string): string {
  return freshDir(join(REPO, "target", "profiles", group, name));
}

/// A fresh profile opens the browser window directly instead of jaal's
/// setup window. check-onboarding takes it out of inBackground()'s flags.
export const SKIP_SETUP = "--jaal-skip-setup";

/// Flags for a check that runs while someone is using the machine: jaal's
/// windows open behind theirs and never take focus (--jaal-background), it
/// plays no sound (--mute-audio, and the UI's own sounds stay off under
/// --jaal-background), and Chrome keeps drawing pages that other windows
/// cover, which it otherwise treats as hidden. Chrome reads only the last
/// --disable-features, so other features a check turns off go in `disabled`.
export function inBackground(...disabled: string[]): string[] {
  return [
    "--jaal-background",
    SKIP_SETUP,
    "--mute-audio",
    `--disable-features=${["CalculateNativeWinOcclusion", ...disabled].join(",")}`,
  ];
}

/// Watches whether the browser `pid` ever has the foreground window, for
/// as long as it runs. Call the returned function to record the check; a
/// check started inBackground() must never take the developer's foreground.
export function watchForeground(pid: number, name: string, recordWatch = record): () => void {
  const file = join(REPO, "target", `foreground-${pid}.txt`);
  rmSync(file, { force: true });
  Bun.spawn(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", helper, "watchforeground", String(pid), file], {
    stdout: "ignore",
    stderr: "ignore",
  });
  return () => {
    const samples = existsSync(file) ? readFileSync(file, "utf8").split(/\r?\n/).filter(Boolean) : [];
    // A sample where the person at the machine had just used the keyboard
    // or mouse is them bringing the window forward, not the browser: a
    // window that comes forward on its own does so while they are idle.
    const idle = (sample: string) => Number(sample.match(/idle (\d+)$/)?.[1] ?? Infinity);
    const stolen = samples.filter((sample) => idle(sample) > 1500);
    recordWatch(
      `${name}: the browser never took the foreground`,
      stolen.length === 0,
      stolen.length
        ? `in front at ${stolen[0]} (${stolen.length} samples with no input from the person at the machine)`
        : samples.length
          ? `in front only right after the person at the machine used it (${samples.length} samples, first ${samples[0]})`
          : "never in front",
    );
  };
}

export function launch(profile: string, env: Record<string, string>) {
  return Bun.spawn([EXE, `--user-data-dir=${profile}`, SKIP_SETUP], {
    env: { ...process.env, ...env },
    stdout: "ignore",
    stderr: "ignore",
  });
}

/// Stops a process tree we started, by its PID.
export function stopTree(pid: number) {
  Bun.spawnSync(["taskkill", "/T", "/F", "/PID", String(pid)], { stdout: "ignore", stderr: "ignore" });
}

export function rectOf(text: string): Rect {
  const [left, top, right, bottom] = text.trim().split(/\s+/).map(Number);
  return { left, top, right, bottom };
}

export const width = (r: Rect) => r.right - r.left;
export const height = (r: Rect) => r.bottom - r.top;
export const sameRect = (a: Rect, b: Rect, slack = 1) =>
  Math.abs(a.left - b.left) <= slack &&
  Math.abs(a.top - b.top) <= slack &&
  Math.abs(a.right - b.right) <= slack &&
  Math.abs(a.bottom - b.bottom) <= slack;
export const show = (r: Rect) => `${r.left},${r.top} ${width(r)}x${height(r)}`;

export type ChildWindow = { hwnd: string; className: string; visible: boolean; rect: Rect };

/// The direct child windows of `hwnd`.
export function children(hwnd: string): ChildWindow[] {
  return ps("children", hwnd)
    .split(/\r?\n/)
    .filter(Boolean)
    .map((line) => {
      const [child, className, visible, ...rect] = line.trim().split(/\s+/);
      return { hwnd: child, className, visible: visible === "1", rect: rectOf(rect.join(" ")) };
    });
}

export type TopLevelWindow = { hwnd: string; className: string; owner: string; taskbar: boolean; rect: Rect };

/// The visible windows `hwnd` owns, in any process.
export function owned(hwnd: string): TopLevelWindow[] {
  return parseTopLevel(ps("owned", hwnd));
}

/// The visible top-level windows of a process.
export function topLevel(pid: number): TopLevelWindow[] {
  return parseTopLevel(ps("toplevel", pid));
}

function parseTopLevel(text: string): TopLevelWindow[] {
  return text
    .split(/\r?\n/)
    .filter(Boolean)
    .map((line) => {
      const [hwnd, className, owner, taskbar, ...rect] = line.trim().split(/\s+/);
      return { hwnd, className, owner, taskbar: taskbar === "1", rect: rectOf(rect.join(" ")) };
    });
}

/// One screen row: the largest change between neighbouring pixels, and the
/// darkest and lightest pixel.
export function row(x1: number, x2: number, y: number): { step: number; min: number; max: number } {
  const [step, min, max] = ps("row", Math.round(x1), Math.round(x2), Math.round(y)).split(" ").map(Number);
  return { step, min, max };
}

export function pixel(x: number, y: number): [number, number, number] {
  return ps("pixel", Math.round(x), Math.round(y)).split(" ").map(Number) as [number, number, number];
}

export function readLog(path: string): string {
  return existsSync(path) ? readFileSync(path, "utf8") : "";
}
