// `bun engine/scripts/depot.ts --ui-only (--engine-run <run ID> | --engine-release <tag>)`:
// checks that the engine can ship with this commit's UI and dispatches
// release-windows.yml. docs/depot.md › UI-only releases has the rules.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { cleanHead } from "./compile-check";
import { compiledInProblem, readRun } from "./compiled-in";
import { REPO, jaalVersion, lock, run } from "./lib";
import type { EngineManifest } from "./package";
import {
  type Artifact, type Release, artifactProblem, engineArchivePattern, engineProblem, fetchCommit, hasNotes, here, releaseEngine,
  releaseProblem,
} from "./ui-release";

// GitHub's hosted runner is free for a public repository. The Depot runner is
// the paid fallback while the plan lasts.
const runners = ["windows-2025", "depot-windows-2025-8"];
const updates = "jaal-updates-windows-x64";

type Source = { problem: string } | { artifact: string; version?: string };

function gh(args: string[]) {
  return run(["gh", ...args], REPO, { allowFail: true });
}

function versionAt(sha: string): string | undefined {
  const file = run(["git", "show", `${sha}:VERSION`], REPO, { allowFail: true });
  return file.ok ? file.out.trim() : undefined;
}

function artifactsOf(runId: string, repository: string): Artifact[] | string {
  const listed = gh(["api", `repos/${repository}/actions/runs/${runId}/artifacts?per_page=100`]);
  if (!listed.ok) return `Could not list the artifacts of run ${runId}: ${listed.err.trim()}`;
  return (JSON.parse(listed.out) as { artifacts: Artifact[] }).artifacts;
}

function releaseOf(tag: string, repository: string): Release | string {
  const view = gh(["release", "view", tag, "--repo", repository, "--json", "isDraft,tagName,assets"]);
  if (!view.ok) return `Could not read release ${tag}: ${view.err.trim()}`;
  return JSON.parse(view.out) as Release;
}

// An Engine (Windows) run passed its compile steps with `args` from the same
// engine inputs as HEAD: the comparison --compiled-in uses, plus build.ts.
function fromRun(runId: string, repository: string, head: string, args: string): Source {
  const view = readRun(runId, repository);
  if (typeof view === "string") return { problem: view };
  const at = here(head, fetchCommit);
  const problem = compiledInProblem(view, head, args, at.changes);
  if (problem) return { problem: `Run ${runId} cannot supply the engine for ${head}. ${problem}` };
  const artifacts = artifactsOf(runId, repository);
  if (typeof artifacts === "string") return { problem: artifacts };
  const pattern = engineArchivePattern(lock().version);
  const missing = artifactProblem(artifacts, pattern, runId);
  if (missing) return { problem: missing };
  const artifact = artifacts.find((a) => pattern.test(a.name))?.name ?? "";
  const symbols = artifactProblem(artifacts, `${artifact}-symbols`, runId);
  if (symbols) return { problem: symbols };
  return { artifact, version: versionAt(view.headSha) };
}

// A published release carries the engine archive, its SHA-256, manifest and
// symbols. Only the manifest is downloaded here.
function fromRelease(tag: string, repository: string, head: string): Source {
  const release = releaseOf(tag, repository);
  if (typeof release === "string") return { problem: release };
  const engine = releaseEngine(release, lock().version);
  if ("problem" in engine) return engine;
  const { artifact } = engine;
  const manifest = gh(["release", "download", tag, "--repo", repository, "--pattern", `${artifact}.manifest.json`, "--output", "-"]);
  if (!manifest.ok) return { problem: `Could not download ${artifact}.manifest.json: ${manifest.err.trim()}` };
  const problem = engineProblem(JSON.parse(manifest.out) as EngineManifest, here(head, fetchCommit));
  if (problem) return { problem: `Release ${tag} cannot supply the engine for ${head}. ${problem}` };
  return { artifact, version: release.tagName };
}

// The newest published release named for a version, skipping tags such as private-alpha-1.
function latestRelease(repository: string): string | undefined {
  const list = gh(["release", "list", "--repo", repository, "--exclude-drafts", "--limit", "20", "--json", "tagName"]);
  if (!list.ok) return undefined;
  return (JSON.parse(list.out) as { tagName: string }[]).map((release) => release.tagName)
    .find((tag) => /^\d+\.\d+\.\d+(?:-(?:alpha|beta)\.\d+)?$/.test(tag));
}

function deltaFromRun(runId: string, repository: string): { version?: string } | string {
  const view = readRun(runId, repository);
  if (typeof view === "string") return view;
  const artifacts = artifactsOf(runId, repository);
  if (typeof artifacts === "string") return artifacts;
  const hint = "Name a published release with --delta-from-release.";
  return artifactProblem(artifacts, updates, runId, hint) ?? { version: versionAt(view.headSha) };
}

function deltaFromRelease(tag: string, repository: string): { version?: string } | string {
  const release = releaseOf(tag, repository);
  if (typeof release === "string") return release;
  if (release.isDraft) return `Release ${tag} is a draft. Publish it, or name its run with --delta-from-run.`;
  const names = release.assets.map((asset) => asset.name);
  if (!names.some((name) => name.endsWith("-full.nupkg")) || !names.some((name) => /^releases\.\w+\.json$/.test(name))) {
    return `Release ${tag} has no full package and feed to seed a delta.`;
  }
  return { version: release.tagName };
}

export function dispatchUiOnly(argv: string[], repository: string): number {
  const { values } = parseArgs({
    args: argv,
    options: {
      "ui-only": { type: "boolean" },
      args: { type: "string", default: "windows-x64-release" },
      runner: { type: "string", default: runners[0] },
      "engine-run": { type: "string" },
      "engine-release": { type: "string" },
      "delta-from-run": { type: "string" },
      "delta-from-release": { type: "string" },
      daily: { type: "boolean" },
      "dry-run": { type: "boolean" },
    },
  });
  const refuse = (message: string) => {
    console.error(`UI-only dispatch refused. ${message}`);
    return 1;
  };
  const engineRun = values["engine-run"];
  const engineRelease = values["engine-release"];
  if (Boolean(engineRun) === Boolean(engineRelease)) return refuse("Name the engine with --engine-run <run ID> or --engine-release <tag>.");
  if (values["delta-from-run"] && values["delta-from-release"]) return refuse("Name one delta source.");
  for (const id of [engineRun, values["delta-from-run"]]) if (id && !/^\d+$/.test(id)) return refuse(`Name runs by ID, not ${id}.`);
  if (!runners.includes(values.runner)) return refuse(`Use ${runners.join(" or ")}.`);

  const head = cleanHead();
  if (!head) return refuse("Commit or remove local changes first.");
  const branch = run(["git", "branch", "--show-current"], REPO).out.trim();
  if (!branch) return refuse("Check out a branch first.");
  const pushed = () => run(["git", "ls-remote", `https://github.com/${repository}.git`, `refs/heads/${branch}`], REPO)
    .out.split("\t")[0] === head && cleanHead() === head;
  if (!pushed()) return refuse(`Push the clean branch ${branch} at ${head} to ${repository} first.`);

  const source = engineRun ? fromRun(engineRun, repository, head, values.args) : fromRelease(engineRelease ?? "", repository, head);
  if ("problem" in source) return refuse(source.problem);

  const version = jaalVersion();
  let deltaRun = values["delta-from-run"];
  let deltaRelease = values["delta-from-release"];
  // Clients update from the newest published release, so its package seeds
  // the delta. Before the first one, the engine's own source does.
  if (!deltaRun && !deltaRelease) deltaRelease = latestRelease(repository);
  if (!deltaRun && !deltaRelease && source.version !== version) {
    if (engineRun) deltaRun = engineRun;
    else deltaRelease = engineRelease;
  }
  let deltaVersion: string | undefined;
  if (deltaRun || deltaRelease) {
    const delta = deltaRun ? deltaFromRun(deltaRun, repository) : deltaFromRelease(deltaRelease ?? "", repository);
    if (typeof delta === "string") return refuse(delta);
    deltaVersion = delta.version;
  }
  const notesFile = join(REPO, "docs", "releases", `${version}.md`);
  const refused = releaseProblem({
    version,
    notes: existsSync(notesFile) && hasNotes(readFileSync(notesFile, "utf8")),
    released: gh(["release", "view", version, "--repo", repository]).ok,
    deltaVersion,
  });
  if (refused) return refuse(refused);

  // The workflow builds these first. Two PRs that merged cleanly but did not
  // compile together once failed a paid run at this step.
  for (const command of [
    [join(REPO, "scripts", "heavy.ts"), "cargo", "build", "--locked", "-p", "jaal-ui", "-p", "jaal-launcher", "-p", "jaal-cli", "--release"],
    [join(import.meta.dir, "bindgen.ts"), "--check"],
    [join(REPO, "ai", "build.ts")],
  ]) {
    const step = Bun.spawnSync([process.execPath, ...command], { cwd: REPO, env: { ...process.env }, stdout: "inherit", stderr: "inherit" });
    if (step.exitCode !== 0) return refuse(`${command.slice(0, 2).join(" ")} failed.`);
  }
  if (!pushed()) return refuse(`Push the clean branch ${branch} at ${head} to ${repository} first.`);

  const dispatch = [
    "gh", "workflow", "run", "release-windows.yml", "--repo", repository, "--ref", branch,
    "-f", `checked_sha=${head}`, "-f", `runner=${values.runner}`, "-f", `engine_artifact=${source.artifact}`,
    "-f", `daily_check=${Boolean(values.daily)}`,
  ];
  if (engineRun) dispatch.push("-f", `engine_run=${engineRun}`);
  if (engineRelease) dispatch.push("-f", `engine_release=${engineRelease}`);
  if (deltaRun) dispatch.push("-f", `delta_from_run=${deltaRun}`);
  if (deltaRelease) dispatch.push("-f", `delta_from_release=${deltaRelease}`);
  const delta = deltaRun ? `run ${deltaRun}` : deltaRelease ? `release ${deltaRelease}` : "nothing";
  console.log(`Shipping ${version} on ${source.artifact} from ${engineRun ? `run ${engineRun}` : `release ${engineRelease}`}, ` +
    `delta from ${delta}, on ${values.runner}.`);
  if (values["dry-run"]) {
    console.log(`Dry run, no workflow dispatched.\n${dispatch.join(" ")}`);
    return 0;
  }
  return Bun.spawnSync(dispatch, { cwd: REPO, stdout: "inherit", stderr: "inherit" }).exitCode ?? 1;
}
