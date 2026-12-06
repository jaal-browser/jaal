import { expect, test } from "bun:test";
import { randomUUID } from "node:crypto";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

test.skipIf(process.platform !== "win32")("the archive installer registers and removes jaal as a per-user browser", () => {
  const temp = mkdtempSync(join(tmpdir(), "jaal-installer-"));
  const archive = join(temp, "Unpacked archive");
  const destination = join(temp, "Install destination");
  const script = join(archive, "install.ps1");
  const registryPath = `Software\\jaal-test-${randomUUID()}`;
  const registryRoot = `HKCU:\\${registryPath}`;

  try {
    mkdirSync(archive);
    copyFileSync(join(import.meta.dir, "install-app.ps1"), script);
    for (const file of ["chrome.exe", "chrome.dll", "jaal_ui.dll"]) writeFileSync(join(archive, file), file);

    const app = join(destination, "Application");
    const exe = join(app, "chrome.exe");
    const profile = join(destination, "User Data");
    const icon = `${exe},0`;
    const launch = `"${exe}" --user-data-dir="${profile}"`;
    const browser = "Clients\\StartMenuInternet\\jaal";
    const caps = `${browser}\\Capabilities`;
    const progId = "Classes\\jaalHTML";
    const info = { ApplicationName: "jaal", ApplicationDescription: "jaal web browser", ApplicationIcon: icon };
    const unrelatedRegistration = { "Other browser": "Other capabilities" };
    const expected = {
      RegisteredApplications: { ...unrelatedRegistration, jaal: `${registryPath}\\${caps}` },
      [browser]: { "": "jaal" },
      [`${browser}\\DefaultIcon`]: { "": icon },
      [`${browser}\\shell\\open\\command`]: { "": launch },
      [caps]: info,
      [`${caps}\\StartMenu`]: { StartMenuInternet: "jaal" },
      [`${caps}\\URLAssociations`]: { http: "jaalHTML", https: "jaalHTML" },
      [`${caps}\\FileAssociations`]: {
        ".htm": "jaalHTML",
        ".html": "jaalHTML",
        ".pdf": "jaalHTML",
        ".svg": "jaalHTML",
        ".webp": "jaalHTML",
      },
      [progId]: { "": "jaal document" },
      [`${progId}\\DefaultIcon`]: { "": icon },
      [`${progId}\\Application`]: info,
      [`${progId}\\shell\\open\\command`]: { "": `${launch} -- "%1"` },
    };

    const result = runInstaller(script, destination, registryRoot);
    expect(result.installed).toEqual(expected);
    expect(result.payload).toBe("chrome.exe");
    expect(result.reinstalled).toEqual(expected);
    expect(result.profileAfterReinstall).toBe("existing profile");
    expect(result.uninstalled).toEqual({ RegisteredApplications: unrelatedRegistration });
    expect(result.hasBrowserClient).toBe(false);
    expect(result.hasProgId).toBe(false);
    expect(result.hasApp).toBe(false);
    expect(result.profileAfterUninstall).toBe("existing profile");
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}, 45_000);

function runInstaller(script: string, destination: string, registryRoot: string) {
  const command = String.raw`
$ErrorActionPreference = 'Stop'
$root = $env:JAAL_INSTALL_TEST_ROOT
$options = @{ RegistryRoot = $root; Destination = $env:JAAL_INSTALL_TEST_DESTINATION; NoShortcuts = $true }
$app = Join-Path $options.Destination 'Application'
$preferences = Join-Path $options.Destination 'User Data\Preferences'

function Read-Registry {
  $entries = @{}
  $prefix = (Get-Item -LiteralPath $root).Name + '\'
  foreach ($key in Get-ChildItem -LiteralPath $root -Recurse) {
    try {
      $values = @{}
      foreach ($name in $key.GetValueNames()) {
        if ($key.GetValueKind($name) -ne [Microsoft.Win32.RegistryValueKind]::String) {
          throw "Expected a string at $($key.Name): $name"
        }
        $values[$name] = $key.GetValue($name)
      }
      if ($values.Count) { $entries[$key.Name.Substring($prefix.Length)] = $values }
    } finally {
      $key.Dispose()
    }
  }
  return $entries
}

try {
  $registeredApps = Join-Path $root 'RegisteredApplications'
  New-Item -Path $registeredApps -Force | Out-Null
  New-ItemProperty -LiteralPath $registeredApps -Name 'Other browser' -Value 'Other capabilities' | Out-Null

  & $env:JAAL_INSTALL_TEST_SCRIPT @options | Out-Null
  $installed = Read-Registry
  $payload = [IO.File]::ReadAllText((Join-Path $app 'chrome.exe'))

  [IO.File]::WriteAllText($preferences, 'existing profile')
  & $env:JAAL_INSTALL_TEST_SCRIPT @options | Out-Null
  $reinstalled = Read-Registry
  $profileAfterReinstall = [IO.File]::ReadAllText($preferences)

  & $env:JAAL_INSTALL_TEST_SCRIPT @options -Uninstall | Out-Null
  @{
    installed = $installed
    payload = $payload
    reinstalled = $reinstalled
    profileAfterReinstall = $profileAfterReinstall
    uninstalled = Read-Registry
    hasBrowserClient = Test-Path -LiteralPath (Join-Path $root 'Clients\StartMenuInternet\jaal')
    hasProgId = Test-Path -LiteralPath (Join-Path $root 'Classes\jaalHTML')
    hasApp = Test-Path -LiteralPath $app
    profileAfterUninstall = [IO.File]::ReadAllText($preferences)
  } | ConvertTo-Json -Depth 4 -Compress
} finally {
  if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }
}
`;
  const result = Bun.spawnSync(
    ["powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", Buffer.from(command, "utf16le").toString("base64")],
    {
      env: {
        ...process.env,
        JAAL_INSTALL_TEST_SCRIPT: script,
        JAAL_INSTALL_TEST_DESTINATION: destination,
        JAAL_INSTALL_TEST_ROOT: registryRoot,
      },
      stdout: "pipe",
      stderr: "pipe",
    },
  );
  if (result.exitCode !== 0) throw new Error(result.stdout.toString() + result.stderr.toString());
  return JSON.parse(result.stdout.toString());
}
