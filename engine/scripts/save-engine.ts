import {
  copyFileSync, cpSync, lstatSync, mkdirSync, mkdtempSync, readFileSync,
  realpathSync, renameSync, rmSync,
} from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { ENGINE_ABI_FILE, chromiumSrc, hashFile, lock, run } from "./lib";
import { grantSandboxAccess } from "./windows-sandbox";

// The standalone runtime captured in engine-abi17.
const files = [
  "chrome.dll",
  "chrome.exe",
  "chrome_100_percent.pak",
  "chrome_200_percent.pak",
  "chrome_elf.dll",
  "chrome_proxy.exe",
  "chrome_pwa_launcher.exe",
  "chrome_wer.dll",
  "d3dcompiler_47.dll",
  "dxcompiler.dll",
  "eventlog_provider.dll",
  "icudtl.dat",
  ENGINE_ABI_FILE,
  "jaal_ui.dll",
  "libEGL.dll",
  "libGLESv2.dll",
  "notification_helper.exe",
  "resources.pak",
  "snapshot_blob.bin",
  "v8_context_snapshot.bin",
  "vk_swiftshader.dll",
  "vk_swiftshader_icd.json",
  "vulkan-1.dll",
];
// extensions holds the built-in uBlock Origin, which the engine loads from
// beside chrome.exe.
const folders = ["angledata", "extensions", "locales", "MEIPreload", "resources"];
const usage = "bun engine/scripts/save-engine.ts <out dir>";

export async function saveEngine(source: string, destination: string, runCommand: typeof run = run) {
  const output = resolve(destination);
  if (lstatSync(output, { throwIfNoEntry: false })) throw new Error(`Destination already exists: ${output}`);
  const stamp = join(source, ENGINE_ABI_FILE);
  const metadata = readFileSync(stamp, "utf8");
  const { chromeSha256 } = JSON.parse(metadata);

  mkdirSync(dirname(output), { recursive: true });
  const parent = realpathSync(dirname(output));
  const target = join(parent, basename(output));
  const stage = mkdtempSync(join(parent, ".save-engine-"));
  try {
    for (const name of [`${lock().version}.manifest`, ...files]) {
      copyFileSync(join(source, name), join(stage, name));
    }
    for (const name of folders) {
      cpSync(join(source, name), join(stage, name), { recursive: true });
    }
    const sha256 = await hashFile(join(stage, "chrome.dll"));
    // Publish the copy only when its DLL and ABI stamp still agree.
    if (sha256 !== chromeSha256 || readFileSync(stamp, "utf8") !== metadata ||
        readFileSync(join(stage, ENGINE_ABI_FILE), "utf8") !== metadata) {
      throw new Error("The copied chrome.dll does not match the engine ABI stamp.");
    }
    grantSandboxAccess(stage, runCommand);
    if (lstatSync(target, { throwIfNoEntry: false })) throw new Error(`Destination already exists: ${target}`);
    if (realpathSync(stage) !== stage) throw new Error(`Unexpected staging path: ${stage}`);
    renameSync(stage, target);
    return sha256;
  } finally {
    if (lstatSync(stage, { throwIfNoEntry: false }) && realpathSync(stage) === stage) {
      rmSync(stage, { recursive: true });
    }
  }
}

if (import.meta.main) {
  const [output, extra] = process.argv.slice(2);
  try {
    if (output === "--help" && !extra) {
      console.log(usage);
    } else {
      if (!output || extra) throw new Error(usage);
      if (process.platform !== "win32") throw new Error("Saving a Windows engine requires Windows.");
      console.log(await saveEngine(join(chromiumSrc(), "out", "Release"), output));
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exitCode = 1;
  }
}
