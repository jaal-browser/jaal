// `bun engine/scripts/install.ts`: put the day-to-day build on this laptop as
// an app, to use as a browser.
//
// Copies the files Chrome's own installer ships (chrome/installer/
// mini_installer/chrome.release) from out/Daily (build.ts --release), and
// the UI library from target/release (cargo build -p jaal-ui --release), to
// %LOCALAPPDATA%\jaal\Application, and adds "jaal" shortcuts to the Start
// menu and the desktop. The shortcuts name jaal's own profile folder,
// %LOCALAPPDATA%\jaal\User Data: without one, a build named Chromium would
// open the profile of any Chromium installed here.
//
// Windows only. Close jaal first: Windows keeps a running app's files.

import { cpSync, existsSync, mkdirSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { chromiumSrc } from "./lib";

if (process.platform !== "win32") {
  console.error("install.ts installs the Windows build.");
  process.exit(1);
}

const out = join(chromiumSrc(), "out", "Daily");
const ui = join(import.meta.dir, "..", "..", "target", "release", "jaal_ui.dll");
const home = join(process.env.LOCALAPPDATA ?? "", "jaal");
const app = join(home, "Application");
const profile = join(home, "User Data");

for (const [what, path] of [
  ["the day-to-day build (bun engine/scripts/build.ts --release)", join(out, "chrome.exe")],
  ["the UI library (cargo build -p jaal-ui --release)", ui],
]) {
  if (!existsSync(path)) {
    console.error(`missing ${what}: ${path}`);
    process.exit(1);
  }
}

// The files and folders Chrome's installer takes from the build folder.
const files = [
  "chrome.exe",
  "chrome_proxy.exe",
  "chrome.dll",
  "chrome_elf.dll",
  "chrome_wer.dll",
  "chrome_pwa_launcher.exe",
  "notification_helper.exe",
  "eventlog_provider.dll",
  "optimization_guide_internal.dll",
  "libLiteRtWebGpuAccelerator.dll",
  "chrome_100_percent.pak",
  "chrome_200_percent.pak",
  "resources.pak",
  "icudtl.dat",
  "v8_context_snapshot.bin",
  "snapshot_blob.bin",
  "d3dcompiler_47.dll",
  "dxcompiler.dll",
  "dxil.dll",
  "libEGL.dll",
  "libGLESv2.dll",
  "vk_swiftshader.dll",
  "vk_swiftshader_icd.json",
  "vulkan-1.dll",
];
const folders = ["locales", "MEIPreload", "PrivacySandboxAttestationsPreloaded"];

try {
  rmSync(app, { recursive: true, force: true });
} catch (error) {
  console.error(`could not replace ${app}; close jaal and run this again. (${error})`);
  process.exit(1);
}
mkdirSync(app, { recursive: true });
let copied = 0;
for (const name of files) {
  if (existsSync(join(out, name))) {
    cpSync(join(out, name), join(app, name));
    copied++;
  }
}
// The version's assembly manifest, such as 156.0.7690.0.manifest.
for (const name of readdirSync(out).filter((name) => /^\d+\.\d+\.\d+\.\d+\.manifest$/.test(name))) {
  cpSync(join(out, name), join(app, name));
  copied++;
}
for (const name of folders) {
  if (existsSync(join(out, name))) {
    cpSync(join(out, name), join(app, name), { recursive: true });
    copied++;
  }
}
cpSync(ui, join(app, "jaal_ui.dll"));
mkdirSync(profile, { recursive: true });
console.log(`copied ${copied} files and folders and the UI library to ${app}`);

// Shortcuts through Windows Script Host, which PowerShell reaches.
const exe = join(app, "chrome.exe");
const startMenu = join(process.env.APPDATA ?? "", "Microsoft", "Windows", "Start Menu", "Programs");
const desktop = join(process.env.USERPROFILE ?? "", "Desktop");
for (const folder of [startMenu, desktop]) {
  const link = join(folder, "jaal.lnk");
  const script = [
    "$shell = New-Object -ComObject WScript.Shell",
    `$link = $shell.CreateShortcut('${link}')`,
    `$link.TargetPath = '${exe}'`,
    `$link.Arguments = '--user-data-dir="${profile}"'`,
    `$link.WorkingDirectory = '${app}'`,
    `$link.IconLocation = '${exe},0'`,
    "$link.Description = 'jaal'",
    "$link.Save()",
  ].join("; ");
  const r = Bun.spawnSync(["powershell", "-NoProfile", "-Command", script], { stdout: "pipe", stderr: "pipe" });
  console.log(r.exitCode === 0 ? `shortcut: ${link}` : `could not make ${link}: ${r.stderr.toString()}`);
}
