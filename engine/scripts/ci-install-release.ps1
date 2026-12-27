# Installs the Velopack Setup.exe a Windows workflow just packed into a test
# folder and points the browser checks at it through JAAL_ENGINE_OUT.
$ErrorActionPreference = 'Stop'

$channel = if ($env:VERSION.Contains('-')) { 'alpha' } else { 'stable' }
$setup = "$env:RUNNER_TEMP\updates\jaal-browser-$channel-Setup.exe"
$testInstall = "$env:RUNNER_TEMP\release-install"
$evidence = New-Item -ItemType Directory -Force "$env:GITHUB_WORKSPACE\target\profiles"
$log = Join-Path $evidence.FullName 'jaal-setup.log'
$process = Start-Process -FilePath $setup -Wait -PassThru -ArgumentList @(
  '--silent', '--installto', "`"$testInstall`"", '--log', "`"$log`""
)
if ($process.ExitCode -ne 0) { throw "Setup.exe failed with exit code $($process.ExitCode)" }
$installed = [xml](Get-Content "$testInstall\current\sq.version" -Raw)
if ($installed.package.metadata.version -ne $env:VERSION) {
  throw "Expected $env:VERSION in sq.version, found $($installed.package.metadata.version)"
}
foreach ($file in 'jaal.exe', 'Update.exe', 'current\chrome.exe', 'current\jaal_ui.dll', 'current\jaal-cli.exe', 'current\extensions\ublock\manifest.json') {
  if (-not (Test-Path -LiteralPath "$testInstall\$file" -PathType Leaf)) {
    throw "Setup.exe did not install $file"
  }
}
# The install hook copies the jaal command next to the profile, outside the
# Velopack root.
if (-not (Test-Path -LiteralPath "$env:LOCALAPPDATA\jaal\bin\jaal.exe" -PathType Leaf)) {
  throw "The install hook did not place $env:LOCALAPPDATA\jaal\bin\jaal.exe"
}
"JAAL_ENGINE_OUT=$testInstall\current" >> $env:GITHUB_ENV
