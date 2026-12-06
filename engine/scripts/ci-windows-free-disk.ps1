# Deletes preinstalled software the engine build never uses, so the Chromium
# checkout and build fit next to the runner image. It runs before every setup
# step and leaves Visual Studio, Rust and Git alone, which the build uses.
$ErrorActionPreference = 'Continue'

$before = (Get-PSDrive C).Free
$unused = @(
  'C:\Android',
  'C:\Program Files (x86)\Android',
  'C:\hostedtoolcache',
  'C:\ghcup',
  'C:\Strawberry',
  'C:\msys64',
  'C:\Miniconda',
  'C:\SeleniumWebDrivers',
  'C:\tools\php',
  'C:\Program Files\PostgreSQL',
  'C:\Program Files\MongoDB',
  'C:\Program Files\MySQL',
  'C:\Program Files\R',
  'C:\Program Files\Microsoft SQL Server'
)
foreach ($path in $unused) {
  if (Test-Path -LiteralPath $path) {
    Write-Output "removing $path"
    Remove-Item -LiteralPath $path -Recurse -Force -ErrorAction SilentlyContinue
  }
}
if (Get-Command docker -ErrorAction SilentlyContinue) {
  docker system prune --all --force | Out-Null
  if ($LASTEXITCODE -ne 0) {
    Write-Warning "Docker cleanup exited with code $LASTEXITCODE."
  }
}
$after = (Get-PSDrive C).Free
Write-Output ("freed {0:N1} GiB on C: ({1:N1} GiB free now)" -f (($after - $before) / 1GB), ($after / 1GB))
# This step is best-effort. Let the next step report the available build disk.
exit 0
