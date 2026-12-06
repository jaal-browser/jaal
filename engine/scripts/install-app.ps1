# Installs jaal from the folder this script sits in: the unpacked
# jaal-<version>-windows-x64 archive package.ts --ui makes.
#
# Right-click > Run with PowerShell, or:
#   powershell -ExecutionPolicy Bypass -File install.ps1
#
# Copies the app to %LOCALAPPDATA%\jaal\Application and adds "jaal" to the
# Start menu, the desktop and Windows Default Apps. The shortcuts and
# file/URL handlers pass jaal's own profile folder, %LOCALAPPDATA%\jaal\User Data.
# Installing again replaces the app and keeps the profile.
#
# Use -Uninstall with the same script to remove the app, shortcuts and
# registration. It keeps the profile.
#
# -Destination, -NoShortcuts and -RegistryRoot isolate tests from a real install.

param(
  [string]$Destination = (Join-Path $env:LOCALAPPDATA "jaal"),
  [switch]$NoShortcuts,
  [ValidatePattern('^HKCU:\\Software(?:\\[^\\]+)*$')]
  [string]$RegistryRoot = 'HKCU:\Software',
  [switch]$Uninstall
)

$ErrorActionPreference = "Stop"
$source = $PSScriptRoot
$Destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
$app = Join-Path $Destination "Application"
$profileDir = Join-Path $Destination "User Data"
$exe = Join-Path $app "chrome.exe"
$appName = "jaal"
$registryPath = $RegistryRoot.Substring('HKCU:\'.Length)
$browserClient = "Clients\StartMenuInternet\$appName"
$capabilities = "$browserClient\Capabilities"
$progId = "jaalHTML"
$progIdKey = "Classes\$progId"
$profileArgument = '--user-data-dir="{0}"' -f $profileDir
$launchCommand = '"{0}" {1}' -f $exe, $profileArgument
$icon = "$exe,0"

function Set-RegistryValues([string]$Key, [hashtable]$Values) {
  $registryKey = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("$registryPath\$Key")
  try {
    foreach ($name in $Values.Keys) {
      $registryKey.SetValue($name, $Values[$name], [Microsoft.Win32.RegistryValueKind]::String)
    }
  } finally {
    $registryKey.Dispose()
  }
}

function Register-Browser {
  $applicationInfo = @{
    ApplicationName = $appName
    ApplicationDescription = "jaal web browser"
    ApplicationIcon = $icon
  }
  Set-RegistryValues $progIdKey @{ "" = "jaal document" }
  Set-RegistryValues "$progIdKey\DefaultIcon" @{ "" = $icon }
  Set-RegistryValues "$progIdKey\shell\open\command" @{ "" = $launchCommand + ' -- "%1"' }
  Set-RegistryValues "$progIdKey\Application" $applicationInfo

  Set-RegistryValues $browserClient @{ "" = $appName }
  Set-RegistryValues "$browserClient\DefaultIcon" @{ "" = $icon }
  Set-RegistryValues "$browserClient\shell\open\command" @{ "" = $launchCommand }
  Set-RegistryValues $capabilities $applicationInfo
  Set-RegistryValues "$capabilities\StartMenu" @{ StartMenuInternet = $appName }
  Set-RegistryValues "$capabilities\URLAssociations" @{ http = $progId; https = $progId }
  Set-RegistryValues "$capabilities\FileAssociations" @{
    ".htm" = $progId
    ".html" = $progId
    ".pdf" = $progId
    ".svg" = $progId
    ".webp" = $progId
  }
  Set-RegistryValues "RegisteredApplications" @{ $appName = "$registryPath\$capabilities" }
}

function Unregister-Browser {
  $currentUser = [Microsoft.Win32.Registry]::CurrentUser
  $registeredApps = $currentUser.OpenSubKey("$registryPath\RegisteredApplications", $true)
  if ($registeredApps) {
    try {
      $registeredApps.DeleteValue($appName, $false)
    } finally {
      $registeredApps.Dispose()
    }
  }
  $currentUser.DeleteSubKeyTree("$registryPath\$browserClient", $false)
  $currentUser.DeleteSubKeyTree("$registryPath\$progIdKey", $false)
}

# Windows keeps a running app's files, so the copy would fail half-way.
$running = Get-Process chrome -ErrorAction SilentlyContinue |
  Where-Object { [string]::Equals($_.Path, $exe, [StringComparison]::OrdinalIgnoreCase) }
if ($running) {
  throw "jaal is running from $app. Quit it, then run this again."
}

if (-not $Uninstall) {
  foreach ($required in @("chrome.exe", "chrome.dll", "jaal_ui.dll")) {
    if (-not (Test-Path -LiteralPath (Join-Path $source $required))) {
      throw "$required is missing from $source. Unpack the whole archive first."
    }
  }
}

if (Test-Path -LiteralPath $app) {
  Remove-Item -LiteralPath $app -Recurse -Force
}

if ($Uninstall) {
  Unregister-Browser
} else {
  New-Item -ItemType Directory -Force $app | Out-Null
  New-Item -ItemType Directory -Force $profileDir | Out-Null
  Get-ChildItem -LiteralPath $source -Force |
    Where-Object { $_.Name -notin @("install.ps1", "manifest.json", "include") } |
    ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $app -Recurse -Force }
  # Chromium's regular and low-privilege AppContainers need read and execute
  # access to the installed binaries. These are Chromium's install-file capability SIDs.
  $chromeFiles = '*S-1-15-3-1024-3424233489-972189580-2057154623-747635277-1604371224-316187997-3786583170-1043257646:(OI)(CI)(RX)'
  $lpacChromeFiles = '*S-1-15-3-1024-2302894289-466761758-1166120688-1039016420-2430351297-4240214049-4028510897-3317428798:(OI)(CI)(RX)'
  & "$env:SystemRoot\System32\icacls.exe" $app /grant:r $chromeFiles $lpacChromeFiles /Q
  if ($LASTEXITCODE -ne 0) { throw "Could not grant Chromium sandbox access to $app" }
  Register-Browser
  Write-Output "jaal is in $app and registered in Windows Default Apps"
}

if (-not $NoShortcuts) {
  if (-not $Uninstall) {
    $shell = New-Object -ComObject WScript.Shell
  }
  $folders = @(
    [Environment]::GetFolderPath("Programs"),
    [Environment]::GetFolderPath("Desktop")
  )
  foreach ($folder in $folders) {
    $linkPath = Join-Path $folder "jaal.lnk"
    if ($Uninstall) {
      if (Test-Path -LiteralPath $linkPath) {
        Remove-Item -LiteralPath $linkPath
      }
      continue
    }
    $link = $shell.CreateShortcut($linkPath)
    $link.TargetPath = $exe
    $link.Arguments = $profileArgument
    $link.WorkingDirectory = $app
    $link.IconLocation = $icon
    $link.Description = "jaal"
    $link.Save()
    Write-Output "shortcut: $linkPath"
  }
}

if ($Uninstall) {
  Write-Output "jaal was uninstalled. Its profile stays in $profileDir"
}
