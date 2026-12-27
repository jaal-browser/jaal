import { expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { lock } from "./lib";
import { saveEngine } from "./save-engine";

test("saves the standalone runtime and grants both AppContainer capabilities", async () => {
  const root = mkdtempSync(join(realpathSync(tmpdir()), "jaal-save-engine-test-"));
  const source = join(root, "Release");
  const output = join(root, "engine-abi20");
  const files = [
    `${lock().version}.manifest`,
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
    "jaal-engine-abi.json",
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
  const resourceFiles = {
    angledata: "shaders.bin",
    extensions: "ublock/manifest.json",
    locales: "en-US.pak",
    MEIPreload: "manifest.json",
    resources: "nested/module.js",
  };
  const sha256 = createHash("sha256").update("chrome.dll").digest("hex");
  const metadata = JSON.stringify({ abi: { major: 1, minor: 20 }, chromeSha256: sha256 });

  try {
    mkdirSync(source);
    for (const name of files) writeFileSync(join(source, name), name);
    writeFileSync(join(source, "jaal-engine-abi.json"), metadata);
    writeFileSync(join(source, "chrome.dll.pdb"), "debug symbols");
    for (const [folder, name] of Object.entries(resourceFiles)) {
      const path = join(source, folder, name);
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, name);
    }

    const calls: string[][] = [];
    const savedHash = await saveEngine(source, output, (cmd, cwd) => {
      expect(readFileSync(join(cwd, "chrome.dll"), "utf8")).toBe("chrome.dll");
      expect(cmd[1]).toBe(cwd);
      calls.push([basename(cmd[0]!), ...cmd.slice(2)]);
      return { ok: true, out: "", err: "" };
    });

    expect(savedHash).toBe(sha256);
    expect(readdirSync(output).sort()).toEqual([...files, ...Object.keys(resourceFiles)].sort());
    expect(readFileSync(join(output, "jaal-engine-abi.json"), "utf8")).toBe(metadata);
    for (const [folder, name] of Object.entries(resourceFiles)) {
      expect(readFileSync(join(output, folder, name), "utf8")).toBe(name);
    }
    expect(calls).toEqual([[
      "icacls.exe",
      "/grant:r",
      "*S-1-15-3-1024-3424233489-972189580-2057154623-747635277-1604371224-316187997-3786583170-1043257646:(OI)(CI)(RX)",
      "*S-1-15-3-1024-2302894289-466761758-1166120688-1039016420-2430351297-4240214049-4028510897-3317428798:(OI)(CI)(RX)",
      "/Q",
    ]]);
  } finally {
    if (realpathSync(root) === root) rmSync(root, { recursive: true });
  }
});
