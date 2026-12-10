// Packs the Windows Setup.exe and update feed with Velopack. Reuse a feed
// folder with the previous full package when producing a delta.
import { parseArgs } from "node:util";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { REPO, jaalVersion, run } from "./lib";
import { copyWindowsEngine } from "./package";

type WindowsUpdate = {
  engine: string;
  ui: string;
  launcher: string;
  ai?: string;
  // The `jaal` command. The launcher copies it onto the PATH on install.
  cli?: string;
  dest: string;
  test?: { appId: string; version: string };
};

export function packWindowsUpdate({ engine, ui, launcher, ai, cli, dest, test }: WindowsUpdate) {
  if (process.platform !== "win32") throw new Error("pack-update.ts requires Windows");
  if (test && !/^jaal-update-test-[a-f0-9]+$/.test(test.appId)) throw new Error("invalid test app ID");
  const id = test?.appId ?? "jaal-browser";
  const version = test?.version ?? jaalVersion();
  const channel = version.includes("-") ? "alpha" : "stable";
  const app = "jaal-launcher.exe";
  const output = resolve(dest);
  mkdirSync(output, { recursive: true });
  const stage = mkdtempSync(join(output, "pack-"));
  try {
    copyWindowsEngine(engine, stage);
    copyFileSync(ui, join(stage, "jaal_ui.dll"));
    copyFileSync(launcher, join(stage, app));
    if (ai) copyFileSync(ai, join(stage, "jaal-ai.exe"));
    if (cli) copyFileSync(cli, join(stage, "jaal-cli.exe"));
    const { out } = run([
      process.env.JAAL_VPK || "vpk", "pack",
      "--packId", id, "--packTitle", test ? id : "jaal",
      "--packVersion", version, "--channel", channel,
      "--runtime", "win-x64", "--mainExe", app,
      "--packDir", stage, "--outputDir", output,
      "--icon", join(REPO, "docs", "brand", "icon", "jaal.ico"),
      "--shortcuts", "Desktop,StartMenuRoot",
    ], REPO);
    console.log(out.trim());
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
  return { id, version, channel, output };
}

if (import.meta.main) {
  const { values } = parseArgs({
    args: Bun.argv.slice(2),
    options: {
      engine: { type: "string" }, ui: { type: "string" }, launcher: { type: "string" }, dest: { type: "string" },
      ai: { type: "string" }, cli: { type: "string" },
    },
  });
  const { engine, ui, launcher, ai, cli, dest } = values;
  if (!engine || !ui || !launcher || !dest) {
    throw new Error("usage: bun engine/scripts/pack-update.ts --engine <dir> --ui <dll> --launcher <exe> [--ai <exe>] [--cli <exe>] --dest <dir>");
  }
  packWindowsUpdate({ engine, ui, launcher, ai, cli, dest });
}
