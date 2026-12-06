$ErrorActionPreference = 'Stop'

$drives = Get-PSDrive -PSProvider FileSystem | Where-Object { $null -ne $_.Free }
$drives | Format-Table Name, @{n='FreeGiB';e={[math]::Round($_.Free / 1GB, 1)}}
$workspace = (Get-Item -LiteralPath $env:GITHUB_WORKSPACE).PSDrive
# The drive with the most room. The release build needs about 60 GiB.
$drive = $drives | Sort-Object Free -Descending | Select-Object -First 1

$root = "$($drive.Name):\c"
"CHROMIUM_ROOT=$root" >> $env:GITHUB_ENV
"JAAL_CHROMIUM_SRC=$root\src" >> $env:GITHUB_ENV
"DEPOT_TOOLS=$($drive.Name):\depot_tools" >> $env:GITHUB_ENV
Write-Output "Using $($drive.Name): with $([math]::Round($drive.Free / 1GB, 1)) GiB free."
