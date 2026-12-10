import { existsSync } from "node:fs";
import { join, resolve } from "node:path";
import { run } from "./lib";

const chromeFiles = "S-1-15-3-1024-3424233489-972189580-2057154623-747635277-1604371224-316187997-3786583170-1043257646";
const lpacFiles = "S-1-15-3-1024-2302894289-466761758-1166120688-1039016420-2430351297-4240214049-4028510897-3317428798";

export function grantSandboxAccess(directory: string, runCommand: typeof run = run) {
  // Match the Chrome and LPAC file capabilities in install-app.ps1.
  const icacls = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "icacls.exe");
  runCommand([icacls, directory, "/grant:r", `*${chromeFiles}:(OI)(CI)(RX)`, `*${lpacFiles}:(OI)(CI)(RX)`, "/Q"], directory);
}

export function requireSandboxAccess(directory: string) {
  if (process.platform !== "win32") return;
  // Inspect the executable itself. A hard link keeps the original file's ACL.
  const query = `
    $ErrorActionPreference = 'Stop'
    $rights = [Security.AccessControl.FileSystemRights]::ReadAndExecute
    (Get-Acl -LiteralPath $env:JAAL_SANDBOX_EXE).GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]) |
      Where-Object { $_.AccessControlType -eq 'Allow' -and ($_.FileSystemRights -band $rights) -eq $rights } |
      ForEach-Object { $_.IdentityReference.Value }
  `;
  // Started from PowerShell 7 (the CI shell), Windows PowerShell inherits a
  // PSModulePath listing PowerShell 7's modules and fails to load Get-Acl.
  // Without the variable it uses its own default module path.
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => name.toLowerCase() !== "psmodulepath"));
  const acl = Bun.spawnSync(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", query], {
    env: { ...env, JAAL_SANDBOX_EXE: join(directory, "chrome.exe") },
    stdout: "pipe", stderr: "pipe",
  });
  if (acl.exitCode !== 0) {
    throw new Error(`Could not read Chromium sandbox permissions in ${directory}. ${acl.stderr.toString().trim()}`);
  }
  const grants = new Set(acl.stdout.toString().trim().split(/\s+/));
  // Local Chromium builds and their saved mirrors can inherit this group grant.
  if (grants.has("S-1-15-2-2") || (grants.has(chromeFiles) && grants.has(lpacFiles))) return;
  throw new Error(`Chromium sandbox permissions are missing in ${directory}. Run bun engine/scripts/windows-sandbox.ts "${directory}". For hard links, repair the source folder and mirror again.`);
}

if (import.meta.main) {
  try {
    const [folder, extra] = process.argv.slice(2);
    if (!folder || extra || process.platform !== "win32") {
      throw new Error("Usage on Windows: bun engine/scripts/windows-sandbox.ts <engine-folder>");
    }
    const directory = resolve(folder);
    if (!existsSync(join(directory, "chrome.exe"))) throw new Error(`No chrome.exe in ${directory}.`);
    grantSandboxAccess(directory);
    requireSandboxAccess(directory);
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
