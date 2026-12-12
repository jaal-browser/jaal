// Installs the uBlock Origin release pinned in engine/ublock.lock into a build
// folder's extensions/ublock, where the engine loads it as a component.
//
//   bun engine/scripts/ublock.ts --out <build folder>
//   bun engine/scripts/ublock.ts --latest
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { ENGINE, REPO, run } from "./lib";

type UblockLock = { version: string; url: string; sha256: string; key: string };

const MARKER = ".jaal-ublock";
// uBO turns off Chrome's network prediction on first run, which also stops
// the composer preloading its top hit. jaal keeps preloading on (decision 4
// in docs/engine-helium.md); users can still turn it off in uBO's settings.
const PREFETCH_DEFAULT = "prefetchingDisabled: true,";

export function ublockLock(text = readFileSync(join(ENGINE, "ublock.lock"), "utf8")): UblockLock {
  const value = (key: string) => {
    const match = text.match(new RegExp(`^${key} = "([^"]+)"$`, "m"));
    if (!match) throw new Error(`ublock.lock has no ${key}`);
    return match[1];
  };
  return { version: value("version"), url: value("url"), sha256: value("sha256"), key: value("key") };
}

// Names jaal's edits as well as the release, so a build folder unpacked before
// either changed is unpacked again.
export function markerText(lock: UblockLock, adapt = adaptRelease.toString()): string {
  const edits = createHash("sha256").update(lock.key).update(adapt).digest("hex").slice(0, 16);
  return `${lock.version} ${lock.sha256} ${edits}\n`;
}

// Throws unless the zip's bytes are the pinned release.
export function checkZip(zip: Buffer, lock: UblockLock) {
  const sha256 = createHash("sha256").update(zip).digest("hex");
  if (sha256 !== lock.sha256) {
    throw new Error(`uBlock Origin ${lock.version} has SHA-256 ${sha256}, ublock.lock pins ${lock.sha256}`);
  }
}

// Applies jaal's two changes to an unpacked release: the manifest key that
// gives the extension jaal's id, and preloading left on.
export function adaptRelease(dir: string, lock: UblockLock) {
  const manifestPath = join(dir, "manifest.json");
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8")) as Record<string, unknown>;
  manifest.key = lock.key;
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
  const backgroundPath = join(dir, "js", "background.js");
  const background = readFileSync(backgroundPath, "utf8");
  const count = background.split(PREFETCH_DEFAULT).length - 1;
  if (count !== 1) {
    throw new Error(`js/background.js has "${PREFETCH_DEFAULT}" ${count} times, expected once`);
  }
  writeFileSync(backgroundPath, background.replace(PREFETCH_DEFAULT, "prefetchingDisabled: false,"));
}

function unzip(zip: string, dest: string) {
  // Windows' own tar reads zip files; Git's GNU tar doesn't.
  if (process.platform === "win32") run([join(process.env.SystemRoot ?? String.raw`C:\Windows`, "System32", "tar.exe"), "-xf", zip, "-C", dest], REPO);
  else run(["unzip", "-q", zip, "-d", dest], REPO);
}

export async function installUblock(out: string, lock = ublockLock()): Promise<string> {
  const target = join(out, "extensions", "ublock");
  // Older builds staged here, and packaging copies extensions/ whole.
  rmSync(join(out, "extensions", "ublock.staging"), { recursive: true, force: true });
  if (existsSync(join(target, MARKER)) && readFileSync(join(target, MARKER), "utf8") === markerText(lock)) {
    return target;
  }
  const cache = join(REPO, "target", "ublock");
  mkdirSync(cache, { recursive: true });
  const zipPath = join(cache, `uBlock0_${lock.version}.chromium.zip`);
  if (!existsSync(zipPath)) {
    const response = await fetch(lock.url);
    if (!response.ok) throw new Error(`${lock.url}: HTTP ${response.status}`);
    const bytes = Buffer.from(await response.arrayBuffer());
    checkZip(bytes, lock);
    writeFileSync(zipPath, bytes);
  }
  checkZip(readFileSync(zipPath), lock);
  // Outside extensions/, which packaging copies whole, so a failed unpack
  // never ships beside the real folder.
  const staging = join(out, "ublock.staging");
  rmSync(staging, { recursive: true, force: true });
  mkdirSync(staging, { recursive: true });
  try {
    unzip(zipPath, staging);
    const unpacked = join(staging, "uBlock0.chromium");
    adaptRelease(unpacked, lock);
    writeFileSync(join(unpacked, MARKER), markerText(lock));
    rmSync(target, { recursive: true, force: true });
    mkdirSync(join(out, "extensions"), { recursive: true });
    renameSync(unpacked, target);
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
  return target;
}

// Package checks: the folder holds the release ublock.lock pins.
export function installedMatchesLock(out: string, lock = ublockLock()): boolean {
  const marker = join(out, "extensions", "ublock", MARKER);
  return existsSync(marker) && readFileSync(marker, "utf8") === markerText(lock);
}

async function latest() {
  const response = await fetch("https://api.github.com/repos/gorhill/uBlock/releases/latest");
  if (!response.ok) throw new Error(`GitHub API: HTTP ${response.status}`);
  const release = (await response.json()) as { tag_name: string; assets: { name: string; browser_download_url: string }[] };
  const asset = release.assets.find((a) => a.name.endsWith(".chromium.zip"));
  if (!asset) throw new Error(`${release.tag_name} has no chromium zip`);
  const zip = await fetch(asset.browser_download_url);
  const sha256 = createHash("sha256").update(Buffer.from(await zip.arrayBuffer())).digest("hex");
  console.log(`version = "${release.tag_name}"\nurl = "${asset.browser_download_url}"\nsha256 = "${sha256}"`);
}

if (import.meta.main) {
  const { values } = parseArgs({ options: { out: { type: "string" }, latest: { type: "boolean" } } });
  if (values.latest) await latest();
  else if (values.out) console.log(`uBlock Origin ${ublockLock().version} in ${await installUblock(values.out)}`);
  else throw new Error("Pass --out <build folder> or --latest.");
}
