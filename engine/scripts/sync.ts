// `bun engine/scripts/sync.ts`: make a Chromium checkout at chromium.lock's
// commit, with Chrome's PGO profiles, in the folder chromiumSrc() names. The
// Depot workflows run it on a fresh runner (docs/depot.md); it never resets or
// rewrites an existing src, so it is safe on a checkout that has jaal applied.
//
// 1. Writes <checkout>/../.gclient: src unmanaged (we pick its commit, gclient
//    only syncs its DEPS), and checkout_pgo_profiles on, so the DEPS hooks
//    fetch the browser's PGO profiles for this OS.
// 2. Without src/.git, fetches only the locked tag, one commit deep.
// 3. `gclient sync --no-history` for the DEPS at that commit, then the hooks.
// 4. V8's builtins PGO profiles, which no DEPS hook fetches.
//
// Needs depot_tools on PATH or in DEPOT_TOOLS.

import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { cpus, homedir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { heavyJob } from "./heavy";
import { checkTreeCommit, chromiumSrc, lock } from "./lib";

const windows = process.platform === "win32";
const src = chromiumSrc();
const root = dirname(src);
const { version, commit } = lock();
const limit = await heavyJob("engine");
const depotTools =
  process.env.DEPOT_TOOLS ?? (windows ? "C:\\src\\depot_tools" : join(homedir(), "depot_tools"));
const env: Record<string, string | undefined> = {
  ...process.env,
  PATH: `${depotTools}${delimiter}${process.env.PATH}`,
  DEPOT_TOOLS_WIN_TOOLCHAIN: "0",
};

function step(cmd: string[], cwd: string) {
  console.log(`$ ${cmd.join(" ")}`);
  const started = Date.now();
  // depot_tools' gclient is a .bat file on Windows, which only cmd runs.
  const full = windows && (cmd[0] === "gclient" || cmd[0] === "python3") ? ["cmd", "/c", ...cmd] : cmd;
  const r = Bun.spawnSync(full, { cwd, env, stdout: "inherit", stderr: "inherit" });
  console.log(`  exit ${r.exitCode} after ${((Date.now() - started) / 60000).toFixed(1)} min`);
  if (r.exitCode !== 0) process.exit(r.exitCode ?? 1);
}

mkdirSync(root, { recursive: true });
writeFileSync(
  join(root, ".gclient"),
  `solutions = [{
  "name": "src",
  "url": "https://chromium.googlesource.com/chromium/src.git",
  "managed": False,
  "custom_deps": {},
  "custom_vars": {"checkout_pgo_profiles": True},
}]
`,
);

if (!existsSync(join(src, ".git"))) {
  mkdirSync(src, { recursive: true });
  step(["git", "init", "-q"], src);
  step(["git", "remote", "add", "origin", "https://chromium.googlesource.com/chromium/src.git"], src);
  step(["git", "fetch", "--depth", "1", "origin", `refs/tags/${version}:refs/tags/${version}`], src);
  step(["git", "checkout", "-q", commit], src);
}
checkTreeCommit(src);

const jobs = String(limit ?? Math.min(32, cpus().length * 2));
step(["gclient", "sync", "--no-history", "--nohooks", "--jobs", jobs], root);
step(["gclient", "runhooks"], root);
step(
  ["python3", join("v8", "tools", "builtins-pgo", "download_profiles.py"), "download", "--depot-tools", depotTools],
  src,
);
console.log(`ok: ${src} at ${version} (${commit})`);
