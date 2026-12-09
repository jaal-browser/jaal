# Installs Windows SDK 10.0.28000 with the Debugging Tools when the runner
# image lacks them, as the engine build expects.
$ErrorActionPreference = 'Stop'

$kits = "${env:ProgramFiles(x86)}\Windows Kits\10"
$header = "$kits\Include\10.0.28000.0\um\windows.h"
$dbghelp = "$kits\Debuggers\x64\dbghelp.dll"
if (-not (Test-Path $header) -or -not (Test-Path $dbghelp)) {
  # Windows SDK 10.0.28000.2957, from
  # https://learn.microsoft.com/en-us/windows/apps/windows-sdk/downloads
  Invoke-WebRequest "https://go.microsoft.com/fwlink/?linkid=2382519" -OutFile "$env:RUNNER_TEMP\winsdksetup.exe"
  $p = Start-Process -Wait -PassThru "$env:RUNNER_TEMP\winsdksetup.exe" -ArgumentList @(
    '/features', '+', '/quiet', '/norestart', '/ceip', 'off', '/log', "$env:RUNNER_TEMP\winsdk.log")
  if ($p.ExitCode -ne 0 -and $p.ExitCode -ne 3010) { throw "Windows SDK install failed with $($p.ExitCode)" }
}
foreach ($file in $header, $dbghelp) { if (-not (Test-Path $file)) { throw "missing $file" } }
(Get-Item $dbghelp).VersionInfo.FileVersion
