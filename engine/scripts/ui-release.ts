// The UI-only Windows release (docs/depot.md › UI-only releases) ships this
// commit's jaal-ui, launcher and jaal-ai on an engine an earlier run built, so
// it skips the Chromium checkout and build. depot.ts --ui-only checks the named
// run before the paid dispatch. The release workflow runs
// `bun engine/scripts/ui-release.ts <engine artifact folder> <dest>` to check
// and extract the engine it downloaded, and refuses unless it matches HEAD.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { compiledInProblem, engineChanges, readRun, type RunView } from "./compiled-in";
import { ENGINE, REPO, jaalVersion, lock, readEngineAbi, run } from "./lib";
import { type EngineManifest, type ManifestFile, listFiles } from "./package";

const UI_RELEASE_WORKFLOW = "Release (Windows, UI only)";
export const UI_RELEASE_RUNNER = "depot-windows-2025-8";

export type Artifact = { name: string; expired: boolean; expires_at: string };

// A UI-only run uploads its own copy of the engine and names the Engine
// (Windows) run that built it in its title, so the next release can start from
// the newer copy and still be traced to the build.
export function engineRunOf(view: Pick<RunView, "workflowName" | "displayTitle">): string | undefined {
  if (view.workflowName !== UI_RELEASE_WORKFLOW) return undefined;
  return /\bengine run (\d+)\b/.exec(view.displayTitle ?? "")?.[1];
}

export function pickEngineArtifact(artifacts: Artifact[], chromium: string, runId: string): Artifact | string {
  const pattern = new RegExp(`^jaal-engine-${chromium.replaceAll(".", "\\.")}-\\d+-windows-x64$`);
  const engine = artifacts.find((artifact) => pattern.test(artifact.name));
  if (!engine) return `Run ${runId} has no Windows engine artifact for Chromium ${chromium}.`;
  if (engine.expired) {
    return `Run ${runId}'s engine artifact expired on ${engine.expires_at.slice(0, 10)}. ` +
      "Start a full build with bun engine/scripts/depot.ts, or name a newer run that holds the same engine.";
  }
  return engine;
}

// version:next starts a notes file with only its heading.
export function hasNotes(text: string): boolean {
  return /^- \S/m.test(text);
}

// Why the release for `version` cannot start, or undefined. `deltaVersion` is
// VERSION in the run whose update feed seeds the delta.
export function releaseProblem(release: { version: string; notes: boolean; released: boolean; deltaVersion?: string }): string | undefined {
  const { version } = release;
  if (!release.notes) return `Write what changed in docs/releases/${version}.md first. bun run version:next starts it.`;
  if (release.released) return `A GitHub release for ${version} already exists. Bump VERSION with bun run version:next.`;
  if (release.deltaVersion === version) {
    return `The delta run already packaged ${version}. Bump VERSION, or name an earlier release's run with --delta-from-run.`;
  }
}

function firstDifference(want: ManifestFile[], have: ManifestFile[]): string | undefined {
  const key = (file: ManifestFile) => JSON.stringify(file);
  const listed = new Map(want.map((file) => [file.path, key(file)]));
  const found = new Map(have.map((file) => [file.path, key(file)]));
  for (const [path, file] of listed) if (found.get(path) !== file) return path;
  for (const path of found.keys()) if (!listed.has(path)) return path;
}

// Why the engine in `manifest`, extracted with `files`, cannot ship with HEAD's
// UI, or undefined. `changes(base)` lists the compile inputs that differ
// between base and HEAD, as compiled-in.ts's engineChanges does.
export function engineProblem(
  manifest: EngineManifest,
  files: ManifestFile[],
  at: { head: string; chromium: { version: string; commit: string }; abi: { major: number; minor: number }; changes: (base: string) => string[] },
): string | undefined {
  if (manifest.os !== "windows" || manifest.arch !== "x64") return `The engine is for ${manifest.os}-${manifest.arch}, not windows-x64.`;
  if (manifest.chromium.version !== at.chromium.version || manifest.chromium.commit !== at.chromium.commit) {
    return `The engine is Chromium ${manifest.chromium.version}; chromium.lock pins ${at.chromium.version}.`;
  }
  if (manifest.abi.major !== at.abi.major || manifest.abi.minor !== at.abi.minor) {
    return `The engine has ABI ${manifest.abi.major}.${manifest.abi.minor}; the UI at HEAD is built for ${at.abi.major}.${at.abi.minor}.`;
  }
  const built = manifest.jaal.commit;
  const changed = built === at.head ? [] : at.changes(built);
  if (changed.length) return `Engine inputs changed since ${built.slice(0, 12)}, which built the engine: ${changed.join(", ")}.`;
  const differs = firstDifference(manifest.files, files.filter((file) => file.path !== "manifest.json"));
  if (differs) return `The engine file ${differs} does not match the engine's manifest.`;
}

function versionAt(sha: string): string | undefined {
  const file = run(["git", "show", `${sha}:VERSION`], REPO, { allowFail: true });
  return file.ok ? file.out.trim() : undefined;
}

export type UiOnlyDispatch = { artifactRun: string; engineRun: string; artifact: string; deltaFromRun?: string };

// The checks depot.ts --ui-only runs before a paid dispatch: the run's engine
// compiled with `args` from the same engine inputs as `head` (the comparison
// --compiled-in uses), its engine artifact is still there, and the version is
// new and has notes.
export function checkUiOnly(
  runId: string, repository: string, head: string, args: string, deltaFromRun?: string,
): UiOnlyDispatch | string {
  for (const id of [runId, deltaFromRun ?? "0"]) if (!/^\d+$/.test(id)) return `Name workflow runs by ID, not ${id}.`;
  const named = readRun(runId, repository);
  if (typeof named === "string") return named;
  let engineRun = runId;
  let built = named;
  if (named.workflowName === UI_RELEASE_WORKFLOW) {
    const from = engineRunOf(named);
    if (!from) return `Run ${runId} does not name the engine run it shipped.`;
    const view = readRun(from, repository);
    if (typeof view === "string") return view;
    engineRun = from;
    built = view;
  }
  const problem = compiledInProblem(built, head, args, (base) => engineChanges(base, head));
  if (problem) return `Run ${engineRun} cannot supply the engine for ${head}. ${problem}`;

  const listed = run(["gh", "api", `repos/${repository}/actions/runs/${runId}/artifacts?per_page=100`], REPO, { allowFail: true });
  if (!listed.ok) return `Could not list the artifacts of run ${runId}: ${listed.err.trim()}`;
  const artifact = pickEngineArtifact((JSON.parse(listed.out) as { artifacts: Artifact[] }).artifacts, lock().version, runId);
  if (typeof artifact === "string") return artifact;

  const version = jaalVersion();
  let delta = deltaFromRun;
  let deltaVersion: string | undefined;
  if (delta) {
    const view = readRun(delta, repository);
    if (typeof view === "string") return view;
    deltaVersion = versionAt(view.headSha);
  } else if (versionAt(named.headSha) !== version) {
    // By default the update feed of the run that supplies the engine seeds the
    // delta, unless it packaged this same version.
    delta = runId;
  }
  const released = run(["gh", "release", "view", version, "--repo", repository], REPO, { allowFail: true }).ok;
  const notesFile = join(REPO, "docs", "releases", `${version}.md`);
  const notes = existsSync(notesFile) && hasNotes(readFileSync(notesFile, "utf8"));
  const refused = releaseProblem({ version, notes, released, deltaVersion });
  if (refused) return refused;
  return { artifactRun: runId, engineRun, artifact: artifact.name, deltaFromRun: delta };
}

function sha256(path: string): string {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

function refuse(message: string): never {
  console.error(`UI-only release refused. ${message}`);
  process.exit(1);
}

if (import.meta.main) {
  const [from, dest] = process.argv.slice(2);
  if (!from || !dest) throw new Error("usage: bun engine/scripts/ui-release.ts <engine artifact folder> <dest>");
  const archives = readdirSync(from).filter((file) => file.endsWith(".tar.gz"));
  if (archives.length !== 1) refuse(`Expected one engine archive in ${from}, found ${archives.join(", ") || "none"}.`);
  const archive = join(from, archives[0]);
  const recorded = readFileSync(`${archive}.sha256`, "utf8").split(/\s+/)[0];
  if (sha256(archive) !== recorded) refuse(`${archives[0]} does not match its SHA-256.`);
  mkdirSync(dest, { recursive: true });
  // On stdin: GNU tar reads C:\... as a remote host and unescapes
  // backslashes in -C, and Windows may put either tar first on PATH.
  const tar = Bun.spawnSync(["tar", "-xzf", "-"], { cwd: dest, stdin: Bun.file(archive), stdout: "inherit", stderr: "inherit" });
  if (tar.exitCode !== 0) refuse(`Could not extract ${archives[0]}.`);
  const folder = join(dest, archives[0].slice(0, -".tar.gz".length));
  const manifest = JSON.parse(readFileSync(join(folder, "manifest.json"), "utf8")) as EngineManifest;
  const head = run(["git", "rev-parse", "HEAD"], REPO).out.trim();
  const problem = engineProblem(manifest, listFiles(folder), {
    head,
    chromium: lock(),
    abi: readEngineAbi(join(ENGINE, "public", "jaal_engine.h")),
    changes: (base) => {
      const known = () => run(["git", "cat-file", "-e", `${base}^{commit}`], REPO, { allowFail: true }).ok;
      if (!known()) run(["git", "fetch", "--quiet", "origin", base], REPO, { allowFail: true });
      if (!known()) refuse(`Could not fetch ${base}, the commit that built the engine.`);
      return engineChanges(base, head);
    },
  });
  if (problem) refuse(problem);
  console.log(`${manifest.name} (Chromium ${manifest.chromium.version}, ABI ${manifest.abi.major}.${manifest.abi.minor}, ` +
    `built from ${manifest.jaal.commit.slice(0, 12)}) matches ${head.slice(0, 12)}: ${folder}`);
}
