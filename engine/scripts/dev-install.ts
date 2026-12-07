import { cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, rmdirSync } from "node:fs";
import { isAbsolute, join, resolve } from "node:path";
import { ENGINE_ABI_FILE, REPO, hashFile, readEngineAbi, run } from "./lib";
import { copyWindowsEngine } from "./package";

type EngineManifest = {
  abi?: { major: number; minor: number };
  chromeSha256?: string;
  files?: Array<{ path: string; sha256?: string }>;
  jaal?: { commit: string };
};

const repo = "jaal-browser/jaal";
const target = join(REPO, "target");
const usage = "bun engine/scripts/dev-install.ts (--engine <dir> | --run <Depot run ID>)";

function powershell(script: string, app: string, profile?: string): string {
  const command = Buffer.from(`
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    ${script}
  `, "utf16le").toString("base64");
  const result = Bun.spawnSync([
    "powershell.exe", "-NoProfile", "-NonInteractive", "-EncodedCommand", command,
  ], { env: { ...process.env, JAAL_DEV_APP: app, JAAL_DEV_PROFILE: profile }, stdout: "pipe", stderr: "pipe" });
  if (result.exitCode !== 0) throw new Error(result.stderr.toString().trim() || "PowerShell failed");
  return result.stdout.toString().trim();
}

function assertClosed(app: string) {
  const pids = powershell(`
    $prefix = $env:JAAL_DEV_APP + '\\'
    Get-Process | Where-Object {
      $_.ProcessName -in 'chrome', 'jaal-ai' -and
      $_.Path -and $_.Path.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)
    } | Select-Object -ExpandProperty Id
  `, app);
  if (pids) throw new Error(`Close jaal Dev before installing (PID ${pids.split(/\s+/).join(", ")}).`);
}

function shortcuts(app: string, profile: string) {
  const paths = powershell(`
    $shell = New-Object -ComObject WScript.Shell
    $exe = Join-Path $env:JAAL_DEV_APP 'chrome.exe'
    $folders = [Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('DesktopDirectory')
    foreach ($folder in $folders) {
      $path = Join-Path $folder 'jaal Dev.lnk'
      $link = $shell.CreateShortcut($path)
      $link.TargetPath = $exe
      $link.Arguments = '--user-data-dir="' + $env:JAAL_DEV_PROFILE + '" --no-default-browser-check'
      $link.WorkingDirectory = $env:JAAL_DEV_APP
      $link.IconLocation = "$exe,0"
      $link.Description = 'jaal Dev'
      $link.Save()
      Write-Output $path
    }
  `, app, profile);
  console.log(paths);
}

async function downloadEngine(id: string, folder: string): Promise<string> {
  const names = run([
    "gh", "api", `repos/${repo}/actions/runs/${id}/artifacts`, "--paginate",
    "--jq", ".artifacts[] | select(.expired == false) | .name",
  ], REPO).out.trim().split(/\r?\n/).filter((name) => /^jaal-\d[\w.-]*-windows-x64$/.test(name));
  if (names.length !== 1) throw new Error(`Run ${id} must have one unexpired jaal Windows x64 app artifact.`);
  const [name] = names;
  run(["gh", "run", "download", id, "--repo", repo, "-n", name, "-D", folder], REPO);
  const archive = join(folder, `${name}.zip`);
  const checksum = readFileSync(`${archive}.sha256`, "utf8").trim().split(/\s+/)[0];
  if (await hashFile(archive) !== checksum.toLowerCase()) throw new Error(`SHA-256 mismatch for ${archive}`);
  run(["tar.exe", "-xf", archive], folder);
  return join(folder, name);
}

function engineManifest(engine: string): EngineManifest {
  const local = join(engine, ENGINE_ABI_FILE);
  const manifest = existsSync(local) ? local : join(engine, "manifest.json");
  if (!existsSync(manifest)) {
    throw new Error(`No engine ABI metadata in ${engine}. Build the out folder with build.ts or use a packaged engine.`);
  }
  return JSON.parse(readFileSync(manifest, "utf8"));
}

async function build(command: string[]) {
  const result = Bun.spawn(command, { cwd: REPO, stdout: "inherit", stderr: "inherit" });
  if (await result.exited !== 0) throw new Error(`${command.join(" ")} failed`);
}

function grantSandboxAccess(stage: string) {
  // Match the AppContainer capability grants in install-app.ps1.
  powershell(`
    $chromeFiles = '*S-1-15-3-1024-3424233489-972189580-2057154623-747635277-1604371224-316187997-3786583170-1043257646:(OI)(CI)(RX)'
    $lpacChromeFiles = '*S-1-15-3-1024-2302894289-466761758-1166120688-1039016420-2430351297-4240214049-4028510897-3317428798:(OI)(CI)(RX)'
    & "$env:SystemRoot/System32/icacls.exe" $env:JAAL_DEV_APP /grant:r $chromeFiles $lpacChromeFiles /Q
    if ($LASTEXITCODE -ne 0) { throw "Could not grant Chromium sandbox access to $env:JAAL_DEV_APP" }
  `, stage);
}

function install(app: string, stage: string, previous: string, profile: string) {
  const lock = join(app, "..", "install.lock");
  try {
    mkdirSync(lock);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "EEXIST") throw new Error(`Another jaal Dev install holds ${lock}.`);
    throw error;
  }
  try {
    assertClosed(app);
    if (existsSync(app)) renameSync(app, previous);
    try {
      renameSync(stage, app);
      shortcuts(app, profile);
    } catch (error) {
      if (existsSync(app)) renameSync(app, stage);
      if (existsSync(previous)) renameSync(previous, app);
      throw error;
    }
  } finally {
    rmdirSync(lock);
  }
}

async function main() {
  const [flag, value, ...extra] = process.argv.slice(2);
  if (flag === "--help" && !value) return console.log(usage);
  if (process.platform !== "win32") throw new Error("jaal Dev installs on Windows.");
  if (!value || extra.length || (flag !== "--engine" && !(flag === "--run" && /^\d+$/.test(value)))) {
    throw new Error(usage);
  }
  const localAppData = process.env.LOCALAPPDATA;
  if (!localAppData || !isAbsolute(localAppData)) throw new Error("LOCALAPPDATA must be an absolute path.");
  const root = join(localAppData, "jaal-dev");
  const app = join(root, "Application");
  const profile = join(root, "User Data");
  for (const path of [root, app, profile]) {
    if (lstatSync(path, { throwIfNoEntry: false })?.isSymbolicLink()) throw new Error(`${path} is a link.`);
  }
  assertClosed(app);

  const downloads = join(target, "dev-install");
  mkdirSync(downloads, { recursive: true });
  const download = flag === "--run" ? mkdtempSync(join(downloads, "run-")) : undefined;
  try {
    const engine = download ? await downloadEngine(value, download) : resolve(value);
    const manifest = engineManifest(engine);
    const need = readEngineAbi(join(REPO, "crates", "jaal-engine-sys", "src", "bindings.rs"));
    const abi = manifest.abi;
    if (abi?.major !== need.major || !Number.isSafeInteger(abi.minor) || abi.minor < need.minor) {
      throw new Error(`Engine ABI ${abi ? `${abi.major}.${abi.minor}` : "unknown"} cannot run UI ABI ${need.major}.${need.minor}.`);
    }
    const sha256 = manifest.chromeSha256 ?? manifest.files?.find((file) => file.path === "chrome.dll")?.sha256;
    if (!sha256 || await hashFile(join(engine, "chrome.dll")) !== sha256) {
      throw new Error(`chrome.dll does not match the ABI metadata in ${engine}.`);
    }
    console.log(`Engine ABI ${abi.major}.${abi.minor}${manifest.jaal ? ` (${manifest.jaal.commit})` : ""}`);

    // In the heavy-job queue, at Idle priority (scripts/heavy.ts).
    await build([process.execPath, join(REPO, "scripts", "heavy.ts"), "cargo", "build", "--locked", "--release", "-p", "jaal-ui", "--target-dir", target]);
    mkdirSync(profile, { recursive: true });
    const work = mkdtempSync(join(root, "install-"));
    const stage = join(work, "Application");
    const previous = join(work, "previous");
    let installed = false;
    try {
      mkdirSync(stage);
      copyWindowsEngine(engine, stage);
      // A local Chromium build can change during the UI build or file copy.
      if (await hashFile(join(stage, "chrome.dll")) !== sha256) throw new Error("The engine changed during staging.");
      cpSync(join(target, "release", "jaal_ui.dll"), join(stage, "jaal_ui.dll"));
      await build([process.execPath, "run", "build:ai", join(stage, "jaal-ai.exe")]);
      grantSandboxAccess(stage);
      install(app, stage, previous, profile);
      installed = true;
      console.log(`Installed jaal Dev in ${app}`);
    } finally {
      if (installed || !existsSync(previous)) rmSync(work, { recursive: true, force: true });
      else console.error(`Previous jaal Dev files are available in ${previous}.`);
    }
  } finally {
    if (download) rmSync(download, { recursive: true, force: true });
  }
}

if (import.meta.main) {
  try {
    await main();
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
