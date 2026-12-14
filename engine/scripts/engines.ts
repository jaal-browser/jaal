// Built engines kept by the sources they came from. build.ts saves each
// successful local build under <checkout>/../jaal-engines/<key>, where the key
// hashes everything that goes into the engine: engine/src, engine/public,
// engine/patches, chromium.lock and the args file. mirror-engine.ts looks up
// this worktree's key, so a UI-only branch off main finds main's engine
// without building, even after another branch has rebuilt out/Release.
//
// A snapshot is a copy of the runtime files, about 0.7 GB; the newest four
// are kept. Worktree mirrors hardlink a snapshot, which nothing rewrites.

import { copyFileSync, existsSync, linkSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { ENGINE, REPO, WINDOWS_APP_FILES, chromiumSrc, run } from "./lib";

export const ENGINES = process.env.JAAL_ENGINES ?? join(dirname(chromiumSrc()), "jaal-engines");
export const BUILD_INFO = "jaal-engine-build.json";
const KEEP = 4;

export type BuildInfo = { key: string; args: string; branch: string; commit: string; builtAt: string };

export function engineKey(args = "windows-x64-dev", engine = ENGINE): string {
  const hash = new Bun.CryptoHasher("sha256");
  // The build folder carries uBlock Origin, so its release and jaal's edits to
  // it make a different engine too. Branches from before it have neither file.
  const ublock = ["ublock.lock", join("scripts", "ublock.ts")].filter((file) => existsSync(join(engine, file)));
  const files = ["chromium.lock", ...ublock, join("args", `${args}.gn`)];
  for (const folder of ["src", "public", "patches"]) {
    for (const rel of new Bun.Glob("**/*").scanSync({ cwd: join(engine, folder), onlyFiles: true })) {
      files.push(join(folder, rel));
    }
  }
  for (const file of files.map((f) => f.replaceAll("\\", "/")).sort()) {
    // Line endings aside, as check.ts compares: a Windows checkout may
    // have CRLF where another has LF.
    hash.update(`${file}\0`);
    hash.update(readFileSync(join(engine, file)).toString("latin1").replaceAll("\r\n", "\n"));
    hash.update("\0");
  }
  return hash.digest("hex").slice(0, 16);
}

export function buildInfo(folder: string): BuildInfo | undefined {
  const path = join(folder, BUILD_INFO);
  return existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : undefined;
}

export function describe(info: BuildInfo | undefined) {
  return info ? `${info.branch} at ${info.commit.slice(0, 9)}, built ${info.builtAt}` : "an unknown build";
}

/// What the browser needs next to chrome.exe: everything the build writes
/// there except build tools (mksnapshot.exe and the like), symbols, build
/// bookkeeping and hand-made backups. Keep small files such as "First Run":
/// without it Chromium runs its first-run flow and a check never starts.
const FOLDERS = ["locales", "MEIPreload", "resources", "angledata", "extensions"];
const runtimeFile = (name: string) =>
  !/^(\.|siso)|\.(old|bak)|before-|\.tmp/i.test(name) &&
  !/\.(pdb|info|lib|exp|ilk|runtime_deps|ninja|ninja\.d|stamp|rsp|txt|gn)$/i.test(name) &&
  (!/\.exe$/i.test(name) || WINDOWS_APP_FILES.includes(name));

function copyTree(from: string, to: string) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    const src = join(from, entry.name);
    if (entry.isDirectory()) copyTree(src, join(to, entry.name));
    else copyFileSync(src, join(to, entry.name));
  }
}

/// Copies the runtime files of a build folder. Copies, not hardlinks: the
/// build rewrites chrome.exe, resources.pak and the V8 snapshot in place, so
/// a hardlink to out/Release changes under a running check when someone
/// rebuilds, and the browser crashes on a snapshot from another build.
function copyEngine(out: string, to: string) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(out, { withFileTypes: true })) {
    const src = join(out, entry.name);
    if (entry.isDirectory()) {
      if (FOLDERS.includes(entry.name)) copyTree(src, join(to, entry.name));
    } else if (runtimeFile(entry.name) && entry.name !== BUILD_INFO && statSync(src).size > 0) {
      copyFileSync(src, join(to, entry.name));
    }
  }
}

/// Hardlinks a saved engine into `to`, leaving out the names in `skip`
/// (lower case) for the caller to copy. Saved engines are never written
/// again, so the links are safe. Returns the number of files linked.
export function linkEngine(saved: string, to: string, skip = new Set<string>()): number {
  let linked = 0;
  const walk = (from: string, dest: string) => {
    mkdirSync(dest, { recursive: true });
    for (const entry of readdirSync(from, { withFileTypes: true })) {
      if (entry.isDirectory()) walk(join(from, entry.name), join(dest, entry.name));
      else if (!skip.has(entry.name.toLowerCase())) {
        linkSync(join(from, entry.name), join(dest, entry.name));
        linked++;
      }
    }
  };
  walk(saved, to);
  return linked;
}

function git(...args: string[]) {
  const result = run(["git", ...args], REPO, { allowFail: true });
  return result.ok ? result.out.trim() : "?";
}

/// Chromium's sandboxed processes run in an AppContainer and can read only
/// files that grant ALL RESTRICTED APPLICATION PACKAGES access, as files
/// under out/ inherit. A copy without it dies at startup in sandbox_win.cc.
function grantSandboxRead(folder: string) {
  mkdirSync(folder, { recursive: true });
  if (process.platform !== "win32") return;
  run(["icacls", folder, "/grant", "*S-1-15-2-2:(OI)(CI)(RX)", "/Q"], folder);
}

/// Records which sources built `out` and saves a copy of it. `info`
/// overrides the recorded fields, for a build of unknown sources.
export function saveEngine(out: string, args: string, info: Partial<BuildInfo> = {}): string {
  const dirty = git("status", "--porcelain", "--", relative(REPO, ENGINE)) !== "" ? "+local" : "";
  const record: BuildInfo = {
    key: engineKey(args), args, branch: git("rev-parse", "--abbrev-ref", "HEAD"), commit: git("rev-parse", "HEAD") + dirty,
    builtAt: new Date().toISOString(), ...info,
  };
  grantSandboxRead(ENGINES);
  const target = join(ENGINES, record.key);
  const staging = `${target}.${process.pid}.tmp`;
  rmSync(staging, { recursive: true, force: true });
  copyEngine(out, staging);
  writeFileSync(join(staging, BUILD_INFO), `${JSON.stringify(record)}\n`);
  rmSync(target, { recursive: true, force: true });
  renameSync(staging, target);
  pruneEngines();
  return target;
}

function pruneEngines() {
  const saved = readdirSync(ENGINES, { withFileTypes: true })
    .filter((e) => e.isDirectory() && /^[0-9a-f]{16}$/.test(e.name))
    .map((e) => ({ path: join(ENGINES, e.name), at: statSync(join(ENGINES, e.name, BUILD_INFO), { throwIfNoEntry: false })?.mtimeMs ?? 0 }))
    .sort((a, b) => b.at - a.at);
  for (const { path } of saved.slice(KEEP)) rmSync(path, { recursive: true, force: true });
}

export function findEngine(key: string): string | undefined {
  const folder = join(ENGINES, key);
  return existsSync(join(folder, "chrome.exe")) && existsSync(join(folder, BUILD_INFO)) ? folder : undefined;
}
