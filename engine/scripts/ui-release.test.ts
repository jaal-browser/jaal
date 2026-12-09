import { expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ENGINE, REPO, lock, readEngineAbi, run } from "./lib";
import { type EngineManifest, listFiles } from "./package";
import { engineChanges } from "./compiled-in";
import {
  SHIP_SCRIPTS, artifactProblem, engineArchivePattern, engineProblem, hasNotes, releaseEngine, releaseProblem,
} from "./ui-release";

const head = "b".repeat(40);
const built = "a".repeat(40);
const chromium = { version: "156.0.8078.88", commit: "c".repeat(40) };
const abi = { major: 3, minor: 2 };
const files = [{ path: "chrome.exe", size: 1, sha256: "d".repeat(64) }];
const manifest: EngineManifest = {
  name: "jaal-engine-156.0.8078.88-46-windows-x64", os: "windows", arch: "x64", build: "46", chromium,
  jaal: { version: "0.1.0-alpha.3", commit: built }, abi, gn_args: "", ui_library: { file: "jaal_ui.dll", dir: "." },
  missing: [], files,
};
const same = { head, chromium, abi, changes: () => [] };

test("an engine ships only with the inputs, Chromium and ABI it was built from", () => {
  expect(engineProblem(manifest, same, files)).toBeUndefined();
  expect(engineProblem(manifest, { ...same, changes: (base) => (base === built ? ["engine/patches/series"] : []) }))
    .toBe("Engine inputs changed since aaaaaaaaaaaa, which built the engine: engine/patches/series.");
  expect(engineProblem(manifest, { ...same, abi: { major: 3, minor: 3 } }))
    .toBe("The engine has ABI 3.2; the UI at HEAD is built for 3.3.");
  expect(engineProblem(manifest, { ...same, abi: { major: 4, minor: 2 } }))
    .toBe("The engine has ABI 3.2; the UI at HEAD is built for 4.2.");
  expect(engineProblem(manifest, { ...same, chromium: { version: "157.0.1.1", commit: "e".repeat(40) } }))
    .toBe("The engine is Chromium 156.0.8078.88; chromium.lock pins 157.0.1.1.");
  expect(engineProblem({ ...manifest, os: "macos", arch: "arm64" }, same, files))
    .toBe("The engine is for macos-arm64, not windows-x64.");
});

test("an engine whose files differ from its manifest is refused", () => {
  const changed = [{ ...files[0], sha256: "f".repeat(64) }];
  expect(engineProblem(manifest, same, changed)).toBe("The engine file chrome.exe does not match the engine's manifest.");
  expect(engineProblem(manifest, same, [])).toBe("The engine file chrome.exe does not match the engine's manifest.");
  const extra = [...files, { path: "evil.dll", size: 1, sha256: "0".repeat(64) }];
  expect(engineProblem(manifest, same, extra)).toBe("The engine file evil.dll does not match the engine's manifest.");
  expect(engineProblem(manifest, same, [...files, { path: "manifest.json", size: 1, sha256: "1".repeat(64) }])).toBeUndefined();
});

test("the engine artifact must exist for this Chromium and not have expired", () => {
  const artifact = (name: string, expired = false) => ({ name, expired, expires_at: "2027-03-08T11:59:35Z" });
  const listed = [
    artifact("jaal-engine-156.0.8078.88-46-windows-x64-symbols"),
    artifact("jaal-ui-46-windows-x64"),
    artifact("jaal-engine-156.0.8078.88-46-windows-x64"),
  ];
  const engine = engineArchivePattern("156.0.8078.88");
  expect(artifactProblem(listed, engine, "1")).toBeUndefined();
  expect(artifactProblem(listed.slice(0, 2), engine, "1")).toBe("Run 1 has no Windows engine artifact.");
  expect(artifactProblem(listed, engineArchivePattern("157.0.1.1"), "1")).toBe("Run 1 has no Windows engine artifact.");
  expect(artifactProblem(listed, "jaal-updates-windows-x64", "1")).toBe("Run 1 has no jaal-updates-windows-x64 artifact.");
  expect(artifactProblem([artifact("jaal-updates-windows-x64", true)], "jaal-updates-windows-x64", "1", "Name a published release with --delta-from-release."))
    .toBe("Run 1's jaal-updates-windows-x64 artifact expired on 2027-03-08. Name a published release with --delta-from-release.");
  expect(artifactProblem([artifact("jaal-engine-156.0.8078.88-46-windows-x64", true)], engine, "1"))
    .toBe("Run 1's jaal-engine-156.0.8078.88-46-windows-x64 artifact expired on 2027-03-08. " +
      "Name a published release that carries the engine with --engine-release, or start a full build.");
  expect(engine.test("jaal-engine-156.0.8078.88-46b-windows-x64")).toBe(true);
  expect(engine.test("jaal-engine-156.0.8078.88-46-windows-x64-symbols")).toBe(false);
});

test("a release supplies an engine only when published with its archive, checksum, manifest and symbols", () => {
  const engine = "jaal-engine-156.0.8078.88-47-windows-x64";
  const shipped = [`${engine}.tar.gz`, `${engine}.tar.gz.sha256`, `${engine}.manifest.json`, `${engine}-symbols.tar.gz`];
  const release = (names: string[], isDraft = false) => ({ isDraft, tagName: "0.1.0-alpha.3", assets: names.map((name) => ({ name })) });
  const others = ["jaal-browser-alpha-Setup.exe", "releases.alpha.json"];
  expect(releaseEngine(release([...others, ...shipped]), "156.0.8078.88")).toEqual({ artifact: engine });
  expect(releaseEngine(release(shipped, true), "156.0.8078.88"))
    .toEqual({ problem: "Release 0.1.0-alpha.3 is a draft. Publish it, or name its run with --engine-run." });
  expect(releaseEngine(release(others), "156.0.8078.88"))
    .toEqual({ problem: "Release 0.1.0-alpha.3 has no Windows engine for Chromium 156.0.8078.88." });
  expect(releaseEngine(release(shipped), "157.0.1.1"))
    .toEqual({ problem: "Release 0.1.0-alpha.3 has no Windows engine for Chromium 157.0.1.1." });
  expect(releaseEngine(release(shipped.filter((name) => !name.endsWith(".manifest.json") && !name.includes("-symbols"))), "156.0.8078.88"))
    .toEqual({ problem: `Release 0.1.0-alpha.3 has no ${engine}.manifest.json, ${engine}-symbols.tar.gz.` });
});

test("a change to build.ts stops an engine from shipping again but not a compile stand-in", () => {
  const repo = mkdtempSync(join(tmpdir(), "jaal-ship-scripts-"));
  const git = (...args: string[]) => run(["git", "-c", "user.name=t", "-c", "user.email=t@t", ...args], repo).out.trim();
  try {
    git("init", "-q");
    mkdirSync(join(repo, "engine", "scripts"), { recursive: true });
    writeFileSync(join(repo, "engine", "scripts", "build.ts"), "1\n");
    git("add", "-A");
    git("commit", "-qm", "a");
    const base = git("rev-parse", "HEAD");
    writeFileSync(join(repo, "engine", "scripts", "build.ts"), "2\n");
    git("commit", "-qam", "b");
    const changed = git("rev-parse", "HEAD");
    expect(engineChanges(base, changed, repo)).toEqual([]);
    expect(engineChanges(base, changed, repo, SHIP_SCRIPTS)).toEqual(["engine/scripts/build.ts"]);
  } finally {
    rmSync(repo, { recursive: true, force: true });
  }
});

test("a release needs written notes, a new version and an older delta base", () => {
  const ok = { version: "0.1.0-alpha.4", notes: true, released: false, deltaVersion: "0.1.0-alpha.3" };
  expect(releaseProblem(ok)).toBeUndefined();
  expect(releaseProblem({ ...ok, deltaVersion: undefined })).toBeUndefined();
  expect(releaseProblem({ ...ok, notes: false }))
    .toBe("Write what changed in docs/releases/0.1.0-alpha.4.md first. bun run version:next starts it.");
  expect(releaseProblem({ ...ok, released: true }))
    .toBe("A GitHub release for 0.1.0-alpha.4 already exists. Bump VERSION with bun run version:next.");
  expect(releaseProblem({ ...ok, deltaVersion: "0.1.0-alpha.4" }))
    .toBe("The delta source shipped 0.1.0-alpha.4, which is not older than 0.1.0-alpha.4. " +
      "Bump VERSION with bun run version:next, or name an earlier release with --delta-from-release.");
  expect(releaseProblem({ ...ok, deltaVersion: "0.1.0-alpha.10" }))
    .toBe("The delta source shipped 0.1.0-alpha.10, which is not older than 0.1.0-alpha.4. " +
      "Bump VERSION with bun run version:next, or name an earlier release with --delta-from-release.");
  expect(releaseProblem({ ...ok, version: "0.1.0-beta.1", deltaVersion: "0.1.0-alpha.10" })).toBeUndefined();
  expect(hasNotes("# jaal 0.1.0-alpha.4\n\n")).toBe(false);
  expect(hasNotes("# jaal 0.1.0-alpha.4\n\n## Tabs\n\n- Pinned tabs close into the Library. (#150)\n")).toBe(true);
});

test("the workflow's engine check passes an intact archive and refuses a changed one", () => {
  const root = mkdtempSync(join(tmpdir(), "jaal-ui-release-"));
  const name = "jaal-engine-test-1-windows-x64";
  const pack = (tamper: (folder: string) => void, abi = readEngineAbi(join(ENGINE, "public", "jaal_engine.h"))) => {
    const work = mkdtempSync(join(root, "work-"));
    const folder = join(work, name);
    mkdirSync(join(folder, "locales"), { recursive: true });
    writeFileSync(join(folder, "chrome.exe"), "engine");
    writeFileSync(join(folder, "locales", "en-US.pak"), "strings");
    const engine: EngineManifest = {
      ...manifest, name, chromium: lock(), abi,
      jaal: { version: "0.1.0-alpha.3", commit: run(["git", "rev-parse", "HEAD"], REPO).out.trim() }, files: listFiles(folder),
    };
    writeFileSync(join(folder, "manifest.json"), JSON.stringify(engine));
    tamper(folder);
    const artifact = join(work, "artifact");
    mkdirSync(artifact);
    run(["tar", "-czf", join("artifact", `${name}.tar.gz`), name], work);
    const archive = join(artifact, `${name}.tar.gz`);
    writeFileSync(`${archive}.sha256`, `${createHash("sha256").update(readFileSync(archive)).digest("hex")}  ${name}.tar.gz\n`);
    return { artifact, dest: join(work, "dest") };
  };
  const check = ({ artifact, dest }: { artifact: string; dest: string }) => Bun.spawnSync(
    [process.execPath, join(import.meta.dir, "ui-release.ts"), artifact, dest], { cwd: REPO, stdout: "pipe", stderr: "pipe" },
  );
  try {
    const intact = check(pack(() => {}));
    expect(intact.stderr.toString()).toBe("");
    expect(intact.exitCode).toBe(0);

    const changed = check(pack((folder) => writeFileSync(join(folder, "locales", "en-US.pak"), "other strings")));
    expect(changed.exitCode).toBe(1);
    expect(changed.stderr.toString()).toContain("The engine file locales/en-US.pak does not match the engine's manifest.");

    const corrupt = pack(() => {});
    writeFileSync(join(corrupt.artifact, `${name}.tar.gz.sha256`), `${"0".repeat(64)}  ${name}.tar.gz\n`);
    const refused = check(corrupt);
    expect(refused.exitCode).toBe(1);
    expect(refused.stderr.toString()).toContain(`${name}.tar.gz does not match its SHA-256.`);

    const unsummed = pack(() => {});
    rmSync(join(unsummed.artifact, `${name}.tar.gz.sha256`));
    const unchecked = check(unsummed);
    expect(unchecked.exitCode).toBe(1);
    expect(unchecked.stderr.toString()).toContain(`${name}.tar.gz has no .sha256 file beside it.`);

    const header = readEngineAbi(join(ENGINE, "public", "jaal_engine.h"));
    const older = check(pack(() => {}, { ...header, minor: header.minor + 1 }));
    expect(older.exitCode).toBe(1);
    expect(older.stderr.toString()).toContain(
      `The engine has ABI ${header.major}.${header.minor + 1}; the UI at HEAD is built for ${header.major}.${header.minor}.`,
    );
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
