# Installs jaal from the folder this script sits in: the unpacked
# jaal-<version>-windows-x64 archive package.ts --ui makes.
#
# Right-click > Run with PowerShell, or:
#   powershell -ExecutionPolicy Bypass -File install.ps1
#
# Copies the app to %LOCALAPPDATA%\jaal\Application and adds "jaal" to the
# Start menu and the desktop. The shortcuts pass jaal's own profile folder,
# %LOCALAPPDATA%\jaal\User Data: without one, the browser would open the
# profile of any Chromium installed here. Installing again replaces the app
# and keeps the profile.
#
# -Destination and -NoShortcuts are for testing the script without touching
# a real install.

param(
  [string]$Destination = (Join-Path $env:LOCALAPPDATA "jaal"),
  [switch]$NoShortcuts
)

$ErrorActionPreference = "Stop"
$source = $PSScriptRoot
$app = Join-Path $Destination "Application"
$profileDir = Join-Path $Destination "User Data"
$exe = Join-Path $app "chrome.exe"

foreach ($required in @("chrome.exe", "chrome.dll", "jaal_ui.dll")) {
  if (-not (Test-Path (Join-Path $source $required))) {
    throw "$required is missing from $source. Unpack the whole archive first."
  }
}

# Windows keeps a running app's files, so the copy would fail half-way.
$running = Get-Process chrome -ErrorAction SilentlyContinue |
  Where-Object { $_.Path -and $_.Path.StartsWith($app, [StringComparison]::OrdinalIgnoreCase) }
if ($running) {
  throw "jaal is running from $app. Quit it, then run this again."
}

if (Test-Path $app) {
  Remove-Item $app -Recurse -Force
}
New-Item -ItemType Directory -Force $app | Out-Null
New-Item -ItemType Directory -Force $profileDir | Out-Null
Get-ChildItem $source -Force |
  Where-Object { $_.Name -notin @("install.ps1", "manifest.json", "include") } |
  ForEach-Object { Copy-Item $_.FullName -Destination $app -Recurse -Force }
Write-Output "jaal is in $app"

if (-not $NoShortcuts) {
  $shell = New-Object -ComObject WScript.Shell
  $folders = @(
    [Environment]::GetFolderPath("Programs"),
    [Environment]::GetFolderPath("Desktop")
  )
  foreach ($folder in $folders) {
    $link = $shell.CreateShortcut((Join-Path $folder "jaal.lnk"))
    $link.TargetPath = $exe
    $link.Arguments = "--user-data-dir=`"$profileDir`""
    $link.WorkingDirectory = $app
    $link.IconLocation = "$exe,0"
    $link.Description = "jaal"
    $link.Save()
    Write-Output "shortcut: $(Join-Path $folder 'jaal.lnk')"
  }
}
