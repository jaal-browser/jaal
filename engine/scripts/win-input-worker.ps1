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
  try {
    $message = [IO.File]::ReadAllText($request)
    [IO.File]::Delete($request)
  } catch [IO.IOException] {
    # The request can become visible before Windows releases its file handle.
    $errorCode = $_.Exception.GetBaseException().HResult -band 0xffff
    if ($errorCode -notin 32, 33) { throw }
    Start-Sleep -Milliseconds 10
    continue
  }
  $arguments = [string[]](ConvertFrom-Json -InputObject $message)
  try {
    $output = @(& $helper @arguments) -join "`n"
    $result = @{ output = $output }
  } catch {
    $result = @{ error = $_.ToString() }
  }
  [IO.File]::WriteAllText($pending, (ConvertTo-Json -InputObject $result -Compress))
  [IO.File]::Move($pending, $reply)
}
