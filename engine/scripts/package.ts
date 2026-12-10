// `bun engine/scripts/package.ts --out <dir> --os windows|macos --arch x64|arm64 --n <n> --dest <folder>`:
// pack a finished engine build as the archive docs/engine.md › Build and ship
// describes, `jaal-engine-<chromium>-<n>-<os>-<arch>`:
//
//   <name>/                  the exe, engine library, helpers and resources
//   <name>/include/jaal_engine.h
//   <name>/manifest.json     versions, GN args, the UI library's slot, and a
//                            SHA-256 for every file
//   <name>.tar.gz            the folder above; tar keeps the Mac bundle's
//                            symlinks and exec bits, which a zip loses
//   <name>.tar.gz.sha256
//   <name>-symbols.tar.gz    Windows: the PDBs, kept out of the engine archive
//
// The engine archive leaves a slot for the UI library. With --ui <file>,
// also package the Windows installer ZIP or the signed macOS app bundle.
//
// --out is the build folder under the checkout's out/ (as build.ts --out).
// The Depot workflows run this.

import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, readlinkSync, rmSync, writeFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import {
  ENGINE,
  REPO,
  WINDOWS_APP_FILES,
  WINDOWS_APP_FOLDERS,
  chromiumSrc,
  displayVersion,
  jaalVersion,
  lock,
  readEngineAbi,
  run,
} from "./lib";
import { installedMatchesLock } from "./ublock";

export type ManifestFile = { path: string; size: number; sha256: string } | { path: string; symlink: string };

// Every file under dir, sorted, with forward slashes. A symlink is recorded
// with its target, not followed: the Mac framework's Versions/Current is one.
export function listFiles(dir: string): ManifestFile[] {
  const files: ManifestFile[] = [];
  function walk(at: string) {
    for (const entry of readdirSync(at, { withFileTypes: true })) {
      const full = join(at, entry.name);
      const path = relative(dir, full).split(sep).join("/");
      if (entry.isSymbolicLink()) files.push({ path, symlink: readlinkSync(full) });
      else if (entry.isDirectory()) walk(full);
      else {
        const data = readFileSync(full);
        files.push({ path, size: data.length, sha256: createHash("sha256").update(data).digest("hex") });
      }
    }
  }
  walk(dir);
  return files.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
}

export function appName(jaal: string, os: string, arch: string): string {
  return `jaal-${jaal}-${os}-${arch}`;
}

export function archiveName(version: string, n: string, os: string, arch: string): string {
  return `jaal-engine-${version}-${n}-${os}-${arch}`;
}

export function copyWindowsEngine(out: string, folder: string): string[] {
  for (const required of ["chrome.exe", "chrome.dll", "chrome_elf.dll"]) {
    if (!existsSync(join(out, required))) throw new Error(`${out} has no ${required}; did the build finish?`);
  }
  const missing: string[] = [];
  for (const file of WINDOWS_APP_FILES) {
    if (existsSync(join(out, file))) cpSync(join(out, file), join(folder, file));
    else if (!file.endsWith(".sig")) missing.push(file);
  }
  // The version's assembly manifest, such as 156.0.8078.88.manifest.
  for (const file of readdirSync(out).filter((f) => /^\d+\.\d+\.\d+\.\d+\.manifest$/.test(f))) {
    cpSync(join(out, file), join(folder, file));
  }
  for (const dir of WINDOWS_APP_FOLDERS) {
    if (existsSync(join(out, dir))) cpSync(join(out, dir), join(folder, dir), { recursive: true });
    else missing.push(`${dir}/`);
  }
  return missing;
}

function sha256File(path: string): string {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

function tar(cwd: string, archive: string, folder: string) {
  run(["tar", "-czf", archive, folder], cwd);
  writeFileSync(join(cwd, `${archive}.sha256`), `${sha256File(join(cwd, archive))}  ${archive}\n`);
}

export type EngineManifest = {
  name: string;
  os: string;
  arch: string;
  build: string;
  chromium: { version: string; commit: string };
  jaal: { version: string; commit: string };
  abi: { major: number; minor: number };
  gn_args: string;
  ui_library: { file: string; dir: string };
  missing: string[];
  files: ManifestFile[];
};

function packEngine(os: string, arch: string, n: string, dest: string, out: string, head: string) {
  const { version, commit } = lock();
  const name = archiveName(version, n, os, arch);
  const folder = join(dest, name);
  rmSync(folder, { recursive: true, force: true });
  mkdirSync(join(folder, "include"), { recursive: true });

  let missing: string[] = [];
  let uiLibrary: { file: string; dir: string };
  if (os === "windows") {
    // The engine loads its built-in uBlock Origin from extensions/ublock.
    if (!installedMatchesLock(out)) throw new Error(`${out} has no uBlock Origin from ublock.lock; run ublock.ts --out`);
    missing = copyWindowsEngine(out, folder);
    uiLibrary = { file: "jaal_ui.dll", dir: "." };
  } else {
    // BRANDING names the bundle: jaal.app since branding-jaal.patch.
    const app = ["jaal.app", "Chromium.app"].find((a) => existsSync(join(out, a)));
    if (!app) throw new Error(`${out} has no jaal.app or Chromium.app; did the build finish?`);
    cpSync(join(out, app), join(folder, app), { recursive: true, verbatimSymlinks: true });
    uiLibrary = { file: "libjaal_ui.dylib", dir: `${app}/Contents/Frameworks` };
  }
  for (const name of ["jaal_engine.h", "jaal_engine_rewind_reply.inc", "jaal_engine_tail.inc"]) {
    cpSync(join(ENGINE, "public", name), join(folder, "include", name));
  }

  const files = listFiles(folder);
  const manifest: EngineManifest = {
    name,
    os,
    arch,
    build: n,
    chromium: { version, commit },
    jaal: { version: jaalVersion(), commit: head },
    abi: readEngineAbi(join(ENGINE, "public", "jaal_engine.h")),
    gn_args: readFileSync(join(out, "args.gn"), "utf8"),
    ui_library: uiLibrary,
    missing,
    files,
  };
  writeFileSync(join(folder, "manifest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  cpSync(join(folder, "manifest.json"), join(dest, `${name}.manifest.json`));
  tar(dest, `${name}.tar.gz`, name);
  console.log(`${name}.tar.gz: ${files.length} files${missing.length ? `, not built: ${missing.join(", ")}` : ""}`);

  if (os === "windows") {
    const symbols = `${name}-symbols`;
    mkdirSync(join(dest, symbols), { recursive: true });
    const pdbs = readdirSync(out).filter((f) => f.endsWith(".pdb") && WINDOWS_APP_FILES.includes(f.slice(0, -4)));
    for (const pdb of pdbs) cpSync(join(out, pdb), join(dest, symbols, pdb));
    tar(dest, `${symbols}.tar.gz`, symbols);
    console.log(`${symbols}.tar.gz: ${pdbs.join(", ") || "no PDBs"}`);
  }

  return { folder, manifest };
}

// The app records this commit as its jaal version and keeps the commit that
// built the engine as engine_jaal.
function prebuiltEngine(folder: string, os: string, arch: string, head: string) {
  const engine = JSON.parse(readFileSync(join(folder, "manifest.json"), "utf8")) as EngineManifest;
  if (engine.os !== os || engine.arch !== arch) throw new Error(`${folder} holds a ${engine.os}-${engine.arch} engine, not ${os}-${arch}`);
  const manifest = { ...engine, jaal: { version: jaalVersion(), commit: head }, engine_jaal: engine.jaal };
  return { folder, manifest };
}

if (import.meta.main) {
  const flag = (name: string) => {
    const at = process.argv.indexOf(name);
    const value = at > 0 ? process.argv[at + 1] : undefined;
    if (!value) {
      console.error(`package.ts needs ${name}`);
      process.exit(1);
    }
    return value;
  };
  const os = flag("--os");
  const arch = flag("--arch");
  const dest = flag("--dest");
  if (os !== "windows" && os !== "macos") throw new Error(`--os is windows or macos, not ${os}`);
  const head = run(["git", "rev-parse", "HEAD"], REPO).out.trim();
  // --engine-dir takes an engine archive an earlier run packed, extracted,
  // so a UI-only release puts this commit's UI on it without building Chromium.
  const prebuilt = process.argv.includes("--engine-dir") ? flag("--engine-dir") : undefined;
  if (prebuilt && os !== "windows") throw new Error("--engine-dir takes a Windows engine");
  const { folder, manifest } = prebuilt
    ? prebuiltEngine(prebuilt, os, arch, head)
    : packEngine(os, arch, flag("--n"), dest, join(chromiumSrc(), "out", flag("--out")), head);
  const uiLibrary = manifest.ui_library;

  const uiAt = process.argv.indexOf("--ui");
  if (uiAt > 0) {
    const ui = process.argv[uiAt + 1];
    if (!ui || !existsSync(ui)) throw new Error(`--ui needs the built ${uiLibrary.file}`);
    const app = appName(jaalVersion(), os, arch);
    const appFolder = join(dest, app);
    rmSync(appFolder, { recursive: true, force: true });
    cpSync(folder, appFolder, { recursive: true, verbatimSymlinks: true });
    rmSync(join(appFolder, "include"), { recursive: true, force: true });
    const uiPath = join(appFolder, uiLibrary.dir, uiLibrary.file);
    cpSync(ui, uiPath);
    if (os === "windows") {
      if (process.argv.includes("--ai")) cpSync(flag("--ai"), join(appFolder, "jaal-ai.exe"));
      if (process.argv.includes("--cli")) cpSync(flag("--cli"), join(appFolder, "jaal-cli.exe"));
      cpSync(join(ENGINE, "scripts", "install-app.ps1"), join(appFolder, "install.ps1"));
    } else {
      const symbols = run(["nm", "-gU", uiPath], REPO).out;
      for (const symbol of ["_jaal_ui_abi_major", "_jaal_ui_main"]) {
        if (!symbols.split(/\s+/).includes(symbol)) throw new Error(`${uiPath} does not export ${symbol}`);
      }
      const bundle = join(appFolder, uiLibrary.dir, "..", "..");
      run(["lipo", uiPath, "-verify_arch", arch], REPO);
      run(["codesign", "--force", "--sign", "-", uiPath], REPO);
      run(["codesign", "--force", "--sign", "-", "--preserve-metadata=entitlements,flags", bundle], REPO);
      run(["codesign", "--verify", "--deep", "--strict", bundle], REPO);
    }
    const appManifest = {
      ...manifest,
      name: app,
      display_version: displayVersion(jaalVersion()),
      engine_archive: manifest.name,
      files: listFiles(appFolder).filter((file) => file.path !== "manifest.json"),
    };
    writeFileSync(join(appFolder, "manifest.json"), `${JSON.stringify(appManifest, null, 2)}
`);
    if (os === "windows") {
      run(["tar", "-a", "-cf", `${app}.zip`, app], dest);
    } else {
      run(["ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", app, `${app}.zip`], dest);
    }
    writeFileSync(join(dest, `${app}.zip.sha256`), `${sha256File(join(dest, `${app}.zip`))}  ${app}.zip
`);
    console.log(`${app}.zip: jaal ${displayVersion(jaalVersion())}`);
  }
}
