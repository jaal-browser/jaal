// The UI-only Windows release (docs/depot.md › UI-only releases) ships this
// commit's jaal-ui, launcher and jaal-ai on an engine an earlier build made, so
// it skips the Chromium checkout and build. ui-dispatch.ts checks the engine's
// source before the dispatch. The release workflow runs
// `bun engine/scripts/ui-release.ts <engine folder> <dest>` to check and
// extract the engine it downloaded, and refuses unless it matches HEAD.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { versionOrder } from "../../scripts/version";
import { engineChanges } from "./compiled-in";
import { ENGINE, REPO, lock, readEngineAbi, run } from "./lib";
import { type EngineManifest, type ManifestFile, listFiles } from "./package";

// build.ts picks the targets and writes args.gn. --compiled-in leaves it out
// because its local stamp never ran the workflow's build.ts, but an engine
// that ships again has to come from the same one. The archive's file lists
// live in lib.ts, which compiled-in.ts already counts.
export const SHIP_SCRIPTS = ["engine/scripts/build.ts", "engine/scripts/ublock.ts"];

export type Artifact = { name: string; expired: boolean; expires_at: string };
export type Release = { isDraft: boolean; tagName: string; assets: { name: string }[] };

export function engineArchivePattern(chromium: string): RegExp {
  return new RegExp(`^jaal-engine-${chromium.replaceAll(".", "\\.")}-[A-Za-z0-9_.]+-windows-x64$`);
}

const engineHint = "Name a published release that carries the engine with --engine-release, or start a full build.";

// Why the artifact named `name` in run `runId` cannot be downloaded, or
// undefined. `hint` says what to do instead when it expired.
export function artifactProblem(artifacts: Artifact[], name: RegExp | string, runId: string, hint = engineHint): string | undefined {
  const found = artifacts.find((artifact) => (typeof name === "string" ? artifact.name === name : name.test(artifact.name)));
  if (!found) return `Run ${runId} has no ${typeof name === "string" ? name : "Windows engine"} artifact.`;
  if (found.expired) return `Run ${runId}'s ${found.name} artifact expired on ${found.expires_at.slice(0, 10)}. ${hint}`;
}

// The engine archive a published release carries for `chromium`, with the
// SHA-256, manifest and symbols that ship beside it, or why it has none.
export function releaseEngine(release: Release, chromium: string): { artifact: string } | { problem: string } {
  const tag = release.tagName;
  // The workflow's token can't see drafts, and a draft can still change.
  if (release.isDraft) return { problem: `Release ${tag} is a draft. Publish it, or name its run with --engine-run.` };
  const pattern = engineArchivePattern(chromium);
  const names = release.assets.map((asset) => asset.name);
  const artifact = names.map((name) => name.replace(/\.tar\.gz$/, "")).find((name) => pattern.test(name));
  if (!artifact) return { problem: `Release ${tag} has no Windows engine for Chromium ${chromium}.` };
  const wanted = [`${artifact}.tar.gz`, `${artifact}.tar.gz.sha256`, `${artifact}.manifest.json`, `${artifact}-symbols.tar.gz`];
  const absent = wanted.filter((name) => !names.includes(name));
  if (absent.length) return { problem: `Release ${tag} has no ${absent.join(", ")}.` };
  return { artifact };
}

// version:next starts a notes file with only its heading.
export function hasNotes(text: string): boolean {
  return /^\s*(?:[-*+]|\d+\.)\s+\S/m.test(text);
}

// Why the release for `version` cannot start, or undefined. `deltaVersion` is
// the version whose update feed seeds the delta.
export function releaseProblem(release: { version: string; notes: boolean; released: boolean; deltaVersion?: string }): string | undefined {
  const { version } = release;
  if (!release.notes) return `Write what changed in docs/releases/${version}.md first. bun run version:next starts it.`;
  if (release.released) return `A GitHub release for ${version} already exists. Bump VERSION with bun run version:next.`;
  // Velopack offers a delta only to clients on its base, so the base has to
  // come before the version that ships.
  if (release.deltaVersion && versionOrder(release.deltaVersion, version) >= 0) {
    return `The delta source shipped ${release.deltaVersion}, which is not older than ${version}. ` +
      "Bump VERSION with bun run version:next, or name an earlier release with --delta-from-release.";
  }
}

function firstDifference(want: ManifestFile[], have: ManifestFile[]): string | undefined {
  const key = (file: ManifestFile) => JSON.stringify(file);
  const listed = new Map(want.map((file) => [file.path, key(file)]));
  const found = new Map(have.map((file) => [file.path, key(file)]));
  for (const [path, file] of listed) if (found.get(path) !== file) return path;
  for (const path of found.keys()) if (!listed.has(path)) return path;
}

export type Here = {
  head: string;
  chromium: { version: string; commit: string };
  abi: { major: number; minor: number };
  changes: (base: string) => string[];
};

export function here(head: string, fetch: (sha: string) => boolean): Here {
  return {
    head,
    chromium: lock(),
    abi: readEngineAbi(join(ENGINE, "public", "jaal_engine.h")),
    changes: (base) => {
      if (!fetch(base)) return [`the engine's commit ${base}, which could not be fetched`];
      return engineChanges(base, head, REPO, SHIP_SCRIPTS);
    },
  };
}

// Why the engine in `manifest` cannot ship with HEAD's UI, or undefined. With
// `files`, the extracted engine must also match the manifest's hashes.
export function engineProblem(manifest: EngineManifest, at: Here, files?: ManifestFile[]): string | undefined {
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
  const differs = files && firstDifference(manifest.files, files.filter((file) => file.path !== "manifest.json"));
  if (differs) return `The engine file ${differs} does not match the engine's manifest.`;
}

export function fetchCommit(sha: string): boolean {
  const known = () => run(["git", "cat-file", "-e", `${sha}^{commit}`], REPO, { allowFail: true }).ok;
  if (!known()) run(["git", "fetch", "--quiet", "origin", sha], REPO, { allowFail: true });
  return known();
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
  if (!from || !dest) throw new Error("usage: bun engine/scripts/ui-release.ts <engine folder> <dest>");
  const archives = readdirSync(from).filter((file) => file.endsWith(".tar.gz"));
  if (archives.length !== 1) refuse(`Expected one engine archive in ${from}, found ${archives.join(", ") || "none"}.`);
  const archive = join(from, archives[0]);
  if (!existsSync(`${archive}.sha256`)) refuse(`${archives[0]} has no .sha256 file beside it.`);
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
  const problem = engineProblem(manifest, here(head, fetchCommit), listFiles(folder));
  if (problem) refuse(problem);
  console.log(`${manifest.name} (Chromium ${manifest.chromium.version}, ABI ${manifest.abi.major}.${manifest.abi.minor}, ` +
    `built from ${manifest.jaal.commit.slice(0, 12)}) matches ${head.slice(0, 12)}: ${folder}`);
}
