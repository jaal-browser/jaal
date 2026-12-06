param([string]$Directory, [int]$ParentPid)

$ErrorActionPreference = 'Stop'
$parent = [Diagnostics.Process]::GetProcessById($ParentPid)
$request = Join-Path $Directory 'request.json'
$reply = Join-Path $Directory 'reply.json'
$pending = "$reply.pending"
$helper = Join-Path $PSScriptRoot 'win-input.ps1'

# Each check sends one command at a time. Rename complete messages into place
# so the reader never sees a half-written request or reply.
while (-not $parent.HasExited) {
  if (-not [IO.File]::Exists($request)) {
    Start-Sleep -Milliseconds 10
    continue
  }
  $arguments = [string[]](ConvertFrom-Json -InputObject ([IO.File]::ReadAllText($request)))
  [IO.File]::Delete($request)
  try {
    $output = @(& $helper @arguments) -join "`n"
    $result = @{ output = $output }
  } catch {
    $result = @{ error = $_.ToString() }
  }
  [IO.File]::WriteAllText($pending, (ConvertTo-Json -InputObject $result -Compress))
  [IO.File]::Move($pending, $reply)
}
