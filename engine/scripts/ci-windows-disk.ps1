$ErrorActionPreference = 'Stop'

# Measured on the laptop: the checkout is 26.5 GiB and a release build's out
# folder about 12 GiB; the optimized release build stays well under 80 GiB.
# ThinLTO's official build keeps more room for its link.
$minimum = if ($env:ARGS -eq 'windows-x64-official') { 120GB } else { 80GB }
$drives = Get-PSDrive -PSProvider FileSystem | Where-Object { $null -ne $_.Free }
$drives | Format-Table Name, @{n='FreeGiB';e={[math]::Round($_.Free / 1GB, 1)}}
$workspace = (Get-Item -LiteralPath $env:GITHUB_WORKSPACE).PSDrive
$drive = if ($workspace.Free -ge $minimum) {
  $workspace
} else {
  $drives | Sort-Object Free -Descending | Select-Object -First 1
}
if (!$drive -or $drive.Free -lt $minimum) {
  throw "The Windows Chromium checkout and build need $([math]::Round($minimum / 1GB)) GiB free on one drive."
}

$root = "$($drive.Name):\c"
"CHROMIUM_ROOT=$root" >> $env:GITHUB_ENV
"JAAL_CHROMIUM_SRC=$root\src" >> $env:GITHUB_ENV
"DEPOT_TOOLS=$($drive.Name):\depot_tools" >> $env:GITHUB_ENV
Write-Output "Using $($drive.Name): with $([math]::Round($drive.Free / 1GB, 1)) GiB free."
