import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { REPO, ownFiles, patchedFiles, run, series } from "./lib";

export const compileStamp = join(REPO, "target", "jaal-compile-check.sha");
const compileEdge = /^build (\S+\.(?:obj|o)): (?:cc|cxx|objc|objcxx) (\S+)/gm;

export function cleanHead(): string | undefined {
  if (run(["git", "status", "--porcelain"], REPO).out) return;
  return run(["git", "rev-parse", "HEAD"], REPO).out.trim();
}

export function generateHeaderChecks(src: string, platform: NodeJS.Platform = process.platform): number {
  const headers = ownFiles(src).filter(({ to }) => to.endsWith(".h") && onPlatform(relative(src, to), platform));
  for (const { to } of headers) {
    const header = relative(join(src, "jaal"), to).replaceAll("\\", "/");
    const path = join(src, "jaal", "compile_check", `${header}.cc`);
    const contents = `#include "jaal/${header}"\n`;
    mkdirSync(dirname(path), { recursive: true });
    if (Bun.file(path).size === contents.length && readFileSync(path, "utf8") === contents) continue;
    writeFileSync(path, contents);
  }
  return headers.length;
}

export function jaalObjects(src: string, out: string, headerCount: number, platform: NodeJS.Platform = process.platform): string[] {
  // A source set's phony target also builds dependent libraries. Request its
  // individual objects so Ninja only follows prerequisites for compilation.
  const objects = (target: string) =>
    [...readFileSync(join(out, "obj", "jaal", `${target}.ninja`), "utf8")
      .matchAll(compileEdge)];
  const production = objects("jaal");
  const headers = objects("compile_check_headers");
  const inputs = new Set(production.map((match) => match[2]));
  const missing = ownFiles(src)
    .filter(({ to }) => nativeSource.test(to) && onPlatform(relative(src, to), platform))
    .map(({ to }) => relative(out, to).replaceAll("\\", "/"))
    .filter((path) => !inputs.has(path));
  if (!production.length || missing.length || headers.length !== headerCount) {
    throw new Error(`Missing jaal source objects: ${missing.join(", ") || "none"}. Expected ${headerCount} header checks, found ${headers.length}.`);
  }
  console.log(`Compiling ${production.length} jaal sources and ${headers.length} standalone headers.`);
  return [...production, ...headers].map((match) => match[1]);
}

const nativeSource = /\.(c|cc|cpp|cxx|m|mm)$/;
// Chromium's names for sources that only some platforms compile. A patch can
// touch one that this platform's build never lists, such as Helium's
// chrome_paths_linux.cc.
const platformOnly: [RegExp, NodeJS.Platform[]][] = [
  [/(?:\/win\/|_win\.[^.]+$)/, ["win32"]],
  [/(?:\/mac\/|_mac\.[^.]+$)/, ["darwin"]],
  [/(?:\/linux\/|_linux\.[^.]+$)/, ["linux"]],
  [/_posix\.[^.]+$/, ["darwin", "linux"]],
  [/(?:\/(?:android|chromeos|ios|fuchsia)\/|_(?:android|chromeos|ios|fuchsia)\.[^.]+$)/, []],
];

function onPlatform(path: string, platform: NodeJS.Platform) {
  if (platform !== "darwin" && /\.mm?$/.test(path)) return false;
  const normalized = path.replaceAll("\\", "/");
  return !platformOnly.some(([name, platforms]) => name.test(normalized) && !platforms.includes(platform));
}

// A reused output folder keeps the .ninja files of targets a patch has dropped,
// and Ninja rejects an object named only there. toolchain.ninja lists the live
// ones.
function liveNinjaFiles(out: string): string[] {
  const toolchain = readFileSync(join(out, "toolchain.ninja"), "utf8");
  return [...toolchain.matchAll(/^subninja (obj\/\S+\.ninja)\r?$/gm)].map((match) => join(out, match[1]));
}

// The build files GN read, relative to src. A target nothing depends on any
// more leaves its BUILD.gn unread, as Helium's disable-rlz.patch does to //rlz.
function loadedBuildFiles(src: string, out: string): Set<string> {
  const prefix = `${relative(out, src).replaceAll("\\", "/")}/`;
  const inputs = readFileSync(join(out, "build.ninja.d"), "utf8").split(/\s+/);
  return new Set(inputs.filter((path) => path.startsWith(prefix)).map((path) => path.slice(prefix.length)));
}

// A patch can drop a source from the build as well as edit it, as Helium's
// disable-ai.patch does with permissions_ai_ui_selector.cc. True when build
// files sit above `path` and none that GN read names it any more.
function droppedFromBuild(src: string, path: string, loaded: Set<string>): boolean {
  const parts = path.split("/");
  let buildFiles = 0;
  for (let depth = parts.length - 1; depth >= 0; depth--) {
    const dir = join(src, ...parts.slice(0, depth));
    if (!existsSync(dir)) continue;
    const name = parts.slice(depth).join("/");
    for (const file of readdirSync(dir).filter((entry) => entry === "BUILD.gn" || entry.endsWith(".gni"))) {
      buildFiles++;
      if (!loaded.has([...parts.slice(0, depth), file].join("/"))) continue;
      const text = readFileSync(join(dir, file), "utf8");
      if (text.includes(`"${name}"`) || text.includes(`"//${path}"`)) return false;
    }
  }
  return buildFiles > 0;
}

export function patchedChromiumObjects(
  src: string,
  out: string,
  paths = series().flatMap((patch) => patchedFiles(patch).map(({ path }) => path)),
  platform: NodeJS.Platform = process.platform,
): string[] {
  const sources = new Map<string, string>();
  for (const path of paths) {
    if (!nativeSource.test(path) || !existsSync(join(src, path))) continue;
    if (!onPlatform(path, platform)) continue;
    sources.set(relative(out, join(src, path)).replaceAll("\\", "/"), path);
  }
  if (!sources.size) return [];

  const matched = new Set<string>();
  const objects = new Set<string>();
  // The default toolchain's obj tree lists one build edge per compiled source
  // and output. GN labels do not reliably match the source's directory.
  for (const path of liveNinjaFiles(out)) {
    const ninja = readFileSync(path, "utf8");
    const edges = ninja.matchAll(compileEdge);
    for (const [, output, input] of edges) {
      if (!sources.has(input)) continue;
      matched.add(input);
      objects.add(output);
    }
  }
  const unbuilt = [...sources].filter(([input]) => !matched.has(input)).map(([, path]) => path);
  const loaded = loadedBuildFiles(src, out);
  const dropped = unbuilt.filter((path) => droppedFromBuild(src, path, loaded));
  if (dropped.length) console.log(`Skipping patched sources that the build no longer compiles: ${dropped.join(", ")}`);
  const missing = unbuilt.filter((path) => !dropped.includes(path));
  if (missing.length) {
    throw new Error(`No Chromium compile target for patched sources: ${missing.join(", ")}`);
  }
  console.log(`Compiling ${objects.size} object targets for ${sources.size} patched Chromium sources.`);
  return [...objects].sort();
}

// cmd.exe refuses a command line over 8,191 characters, and Helium's series
// patches about 190 Chromium sources. The compile check asks Ninja for its
// objects in batches whose arguments stay under `limit` characters.
export function targetBatches(targets: string[], limit: number): string[][] {
  const batches: string[][] = [];
  let batch: string[] = [];
  let length = 0;
  for (const target of targets) {
    if (batch.length && length + target.length + 1 > limit) {
      batches.push(batch);
      batch = [];
      length = 0;
    }
    batch.push(target);
    length += target.length + 1;
  }
  if (batch.length) batches.push(batch);
  return batches;
}
