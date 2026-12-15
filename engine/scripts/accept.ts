// Helpers the engine acceptance scripts share: recording checks, driving the
// window through win-input.ps1, and starting and stopping the engine.

import { createHash, X509Certificate } from "node:crypto";
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { freemem, tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { ENGINE, REPO, chromiumSrc } from "./lib";
import { holdHeavy } from "./slot";
import { requireSandboxAccess } from "./windows-sandbox";

/// The engine build the checks run. JAAL_ENGINE_OUT points them at another
/// folder, such as a hardlinked copy of out/Release with this branch's
/// jaal_ui.dll, while someone else rebuilds the checkout's own.
export const OUT = process.env.JAAL_ENGINE_OUT || join(chromiumSrc(), "out", "Release");
export const EXE = join(OUT, "chrome.exe");
/// Where the engine looks for the UI library.
export const UI_LIBRARY = join(OUT, "jaal_ui.dll");
export function checkEngineFiles() {
  try {
    for (const path of [EXE, UI_LIBRARY]) {
      if (!existsSync(path)) throw new Error(`missing ${path}. Build the browser and UI or point JAAL_ENGINE_OUT at a mirror.`);
    }
    requireSandboxAccess(OUT);
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  }
}
const helper = join(ENGINE, "scripts", "win-input.ps1");

const entry = basename(Bun.main);
const isBrowserCheck = /^check-.+\.ts$/.test(entry);
// A check run on its own waits its turn like checks.ts does; under checks.ts
// the suite already holds the slot.
if (isBrowserCheck) {
  checkEngineFiles();
  await holdHeavy(`browser check: ${entry}`);
}
let checkArtifacts: string | undefined;
let inputWorker: { request: string; reply: string; errors: string } | undefined;

const DESKTOP_LOCK = join(tmpdir(), "jaal-checks.lock");

/// Keep the foreground acceptance and benchmark runs out of each other's way.
/// Returns a function that lets go; exiting lets go too.
function holdDesktopLock(lock = DESKTOP_LOCK): () => void {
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
  const release = () => {
    if (existsSync(owner) && readFileSync(owner, "utf8") === String(process.pid)) {
      rmSync(lock, { recursive: true, force: true });
    }
  };
  process.on("exit", release);
  return release;
}

if (/^(acceptance|bench)/.test(entry) || entry === "check-daily.ts") holdDesktopLock();

/// Waits until `bytes` of memory are free, then takes the desktop lock and
/// returns the function that lets it go. The lock waits for the memory, not
/// the other way round: a run waiting on memory while it held the lock kept
/// every other browser check out for an hour.
export async function holdDesktopWhenFree(
  bytes: number,
  options: { lock?: string; free?: () => number; wait?: (ms: number) => Promise<void> } = {},
): Promise<() => void> {
  const free = options.free ?? freemem;
  const wait = options.wait ?? ((ms: number) => Bun.sleep(ms));
  while (free() < bytes) {
    console.log(`waiting for ${(bytes / 1024 ** 3).toFixed(0)} GiB of free memory (${(free() / 1024 ** 3).toFixed(1)} GiB)`);
    await wait(10_000);
  }
  return holdDesktopLock(options.lock);
}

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

// win-input commands that act on the whole screen, the pointer or the
// focused window rather than on one window. A browser check runs on an
// inactive desktop on the laptop, where they fail, and on a CI runner beside
// other checks on one shared desktop, where they would read or steer another
// check's browser. checks.ts runs checks in parallel there because of this.
const screenCommands = new Set(["front", "click", "move", "wheel", "hwheel", "key", "type", "shot", "pixel", "row", "span", "foreground", "wake"]);

export function refuseScreenCommand(script: string, command: string) {
  if (screenCommands.has(command)) {
    throw new Error(`${script} used win-input ${command}, which acts on the whole screen. A browser check posts input to its own windows and captures them with print.`);
  }
}

/// Runs one win-input.ps1 command and returns what it printed.
export function ps(...args: (string | number)[]): string {
  if (isBrowserCheck) refuseScreenCommand(entry, String(args[0]));
  if (isBrowserCheck && checkArtifacts) return workerInput(checkArtifacts, args.map(String));
  const r = Bun.spawnSync(
    ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", helper, ...args.map(String)],
    { stdout: "pipe", stderr: "pipe" },
  );
  if (r.exitCode !== 0) throw new Error(`win-input ${args.join(" ")}: ${r.stderr.toString()}`);
  return r.stdout.toString().trim();
}

function workerInput(artifacts: string, args: string[]): string {
  if (!inputWorker) {
    const directory = join(artifacts, "win-input");
    mkdirSync(directory);
    const errors = join(directory, "errors.log");
    const fd = openSync(errors, "w");
    try {
      const worker = Bun.spawn(
        ["powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", join(ENGINE, "scripts", "win-input-worker.ps1"), directory, String(process.pid)],
        { stdout: "ignore", stderr: fd },
      );
      worker.unref();
      process.on("exit", () => worker.kill());
    } finally {
      closeSync(fd);
    }
    inputWorker = { request: join(directory, "request.json"), reply: join(directory, "reply.json"), errors };
  }
  const { request, reply, errors } = inputWorker;
  writeFileSync(`${request}.pending`, JSON.stringify(args));
  renameSync(`${request}.pending`, request);
  const deadline = performance.now() + 15_000;
  while (!existsSync(reply)) {
    if (performance.now() >= deadline) throw new Error(`win-input timed out: ${args[0]}. ${readLog(errors).trim()}`);
    Bun.sleepSync(10);
  }
  const result = JSON.parse(readFileSync(reply, "utf8")) as { output?: string; error?: string };
  rmSync(reply);
  if (result.error !== undefined) throw new Error(`win-input ${args[0]}: ${result.error}`);
  return result.output!.trim();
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
  const root = join(REPO, "target", "profiles", group);
  if (!isBrowserCheck) return freshDir(join(root, name));
  // Log files, screenshots and fixtures next to the profile belong to this
  // attempt too. A restart inside a check keeps using the same profile.
  mkdirSync(root, { recursive: true });
  const run = mkdtempSync(join(root, "run-"));
  checkArtifacts ??= run;
  console.log(`artifacts: ${run}`);
  const profile = join(run, name);
  mkdirSync(profile);
  return profile;
}

/// Chromium binds its own DevTools socket and writes the port to its profile.
/// Clear the file on every launch so a restarted browser cannot use a stale port.
export function devToolsFlag(profile: string): string {
  rmSync(join(profile, "DevToolsActivePort"), { force: true });
  return "--remote-debugging-port=0";
}

export function readDevToolsPortFile(profile: string): string {
  try {
    return readFileSync(join(profile, "DevToolsActivePort"), "utf8");
  } catch (error) {
    const { code } = error as NodeJS.ErrnoException;
    // Chromium can create the file before Windows lets other processes read it.
    if (code === "ENOENT" || code === "EBUSY") return "";
    throw error;
  }
}

export function devToolsPort(profile: string): number | undefined {
  const port = Number(readDevToolsPortFile(profile).split(/\r?\n/, 1)[0]);
  return Number.isInteger(port) && port > 0 && port <= 65_535 ? port : undefined;
}

export function devToolsHttp(profile: string, path: string, method = "GET"): string {
  const port = devToolsPort(profile);
  if (port === undefined) return "";
  return Bun.spawnSync(["curl", "-fsS", "--max-time", "2", "-X", method, `http://127.0.0.1:${port}${path}`], {
    stdout: "pipe",
    stderr: "ignore",
  }).stdout.toString();
}

/// DevTools keeps Chrome alive after the last window closes. Drop its
/// keep-alive by asking Chrome to shut down and flush the profile normally.
export async function closeDevToolsBrowser(profile: string) {
  const version = devToolsHttp(profile, "/json/version");
  if (!version) return;
  try {
    const socket = new WebSocket(JSON.parse(version).webSocketDebuggerUrl);
    const connected = await Promise.race([
      new Promise<boolean>((resolve) => {
        socket.onopen = () => resolve(true);
        socket.onerror = () => resolve(false);
      }),
      sleep(2000).then(() => false),
    ]);
    if (connected) socket.send(JSON.stringify({ id: 1, method: "Browser.close" }));
    else socket.close();
  } catch {
    // The browser can exit while we connect.
  }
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
/// JAAL_CHECK_WINDOW_SIZE=780,532 opens the window at the Depot runner's
/// size (a 764x524 client), which hides rows a laptop window shows.
export function inBackground(...disabled: string[]): string[] {
  const size = process.env.JAAL_CHECK_WINDOW_SIZE;
  return [
    "--jaal-background",
    SKIP_SETUP,
    "--mute-audio",
    `--disable-features=${["CalculateNativeWinOcclusion", ...disabled].join(",")}`,
    ...(size ? [`--window-size=${size}`] : []),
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

export const sharedOverlayRequested = () => process.env.JAAL_UI_OVERLAYS === "gpui";

/// The shared GPUI child occupies the Views host's client area.
export function sharedOverlay(hwnd: string): ChildWindow | undefined {
  const client = rectOf(ps("client", hwnd));
  return children(hwnd).find((window) =>
    window.className === "Zed::Window" && window.visible && sameRect(window.rect, client, 2),
  );
}

/// A named body from GPUI's last completed layout. Points posted to the
/// shared HWND are relative to its client area instead of to this body.
export function sharedRegion(hwnd: string, logPath: string, name: string, host?: ChildWindow) {
  const layouts = readLog(logPath).match(/^ui: overlay geometry (\[.*\])\r?$/gm);
  const last = layouts?.at(-1)?.slice("ui: overlay geometry ".length);
  if (!last) return undefined;
  const layout = JSON.parse(last) as [string, [number, number, number, number]][];
  const region = layout.find(([id]) => id === name)?.[1];
  if (!region) return undefined;
  const overlay = host ?? sharedOverlay(hwnd);
  if (!overlay) return undefined;
  const [left, top, right, bottom] = region;
  return {
    ...overlay, x: left, y: top,
    rect: {
      left: overlay.rect.left + left, top: overlay.rect.top + top,
      right: overlay.rect.left + right, bottom: overlay.rect.top + bottom,
    },
  };
}

/// The Library peek (crates/jaal-ui/src/library_peek.rs): 600 DIPs wide,
/// in its own window with 24 DIPs of shadow room on each side, or a region
/// of the shared overlay. Its panel's edges are in that window's client
/// pixels.
export function libraryPeek(main: string, logPath: string, scale: number, shared: boolean) {
  if (shared) {
    const region = sharedRegion(main, logPath, "library-peek");
    return region && { hwnd: region.hwnd, left: region.x, top: region.y, bottom: region.y + region.rect.bottom - region.rect.top };
  }
  const width = Math.round((600 + 2 * 24) * scale);
  const view = children(main).find(
    (child) => child.visible && child.className === "Zed::Window" && Math.abs(child.rect.right - child.rect.left - width) <= 2,
  );
  return view && {
    hwnd: view.hwnd,
    left: Math.round(24 * scale),
    top: Math.round(24 * scale),
    bottom: view.rect.bottom - view.rect.top - Math.round(24 * scale),
  };
}

/// The Library button opens the peek; "Open Library", the last item of its
/// rail, grows it into the full Library.
export async function openLibraryFromPeek(main: string, logPath: string, scale: number, shared: boolean) {
  const peek = await waitFor("the Library peek", 5_000, () => libraryPeek(main, logPath, scale, shared));
  ps("postclick", peek.hwnd, peek.left + Math.round(48 * scale), peek.bottom - Math.round(24 * scale));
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

/// Esc in the command bar clears what was typed before it closes the bar,
/// so a second Esc follows once the log says the first one only cleared.
export async function escapeBar(hwnd: string, log: string) {
  const mark = readLog(log).length;
  ps("postkey", hwnd, "esc");
  const answer = await waitFor("the bar to clear or close", 3_000, () => {
    const lines = readLog(log).slice(mark);
    if (lines.includes("ui: bar cleared")) return "cleared";
    return lines.includes("ui: command bar closed") ? "closed" : undefined;
  }).catch(() => "timeout");
  if (answer === "cleared") ps("postkey", hwnd, "esc");
}

/// The last command bar the log saw open: its width and its shadow's margin
/// on each side, in DIPs. The margin shrinks to keep the bar's window off
/// the sidebar, so a narrower page gets a narrower window.
export function barFit(log: string): { width: number; margin: number } | undefined {
  const opened = [...readLog(log).matchAll(/ui: command bar opened \(\w+\), (\d+) wide, margin (\d+)/g)].at(-1);
  return opened && { width: Number(opened[1]), margin: Number(opened[2]) };
}

/// The command bar's window width in pixels: the bar and both margins.
export function barWindowWidth(log: string, scale: number): number {
  const fit = barFit(log);
  return fit ? (fit.width + 2 * fit.margin) * scale : Number.NaN;
}

/** A one-day certificate for loopback HTTPS fixtures, with the SPKI hash
 * Chromium's --ignore-certificate-errors-spki-list takes. */
export function fixtureCert(dir: string, name: string, hosts: string[]) {
  const git = Bun.spawnSync(["git", "--exec-path"], { stdout: "pipe" });
  const openssl = [
    Bun.which("openssl"),
    resolve(git.stdout.toString().trim(), "..", "..", "..", "usr", "bin", "openssl.exe"),
  ].find((path) => path && existsSync(path));
  if (!openssl) throw new Error("OpenSSL is needed for a loopback HTTPS fixture");
  const certPath = join(dir, `${name}-cert.pem`);
  const keyPath = join(dir, `${name}-key.pem`);
  const made = Bun.spawnSync([
    openssl, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
    "-subj", `/CN=jaal ${name}`,
    "-addext", `subjectAltName=${hosts.map((host) => `DNS:${host}`).join(",")}`,
    "-keyout", keyPath, "-out", certPath,
  ], { stdout: "ignore", stderr: "pipe" });
  if (made.exitCode !== 0) throw new Error(made.stderr.toString());
  const cert = readFileSync(certPath);
  const spki = new X509Certificate(cert).publicKey.export({ type: "spki", format: "der" });
  return { cert, key: readFileSync(keyPath), fingerprint: createHash("sha256").update(spki).digest("base64") };
}

// Switch before typing so a prompt never goes to a browser suggestion provider.
export async function typeAsk(hwnd: string, log: string, prompt: string) {
  const from = readLog(log).length;
  ps("postkey", hwnd, "tab");
  await waitFor("Tab to switch into Ask", 6_000, () =>
    readLog(log).slice(from).includes("ui: composer Ask, bytes=0, attached=false"));
  ps("postchars", hwnd, prompt);
  await waitFor("the complete Ask prompt", 10_000, () =>
    readLog(log).slice(from).includes('ui: composer Ask, bytes=' + Buffer.byteLength(prompt) + ', attached=false'));
}
