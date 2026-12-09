# Turns on Windows animation effects on a runner for the sidebar check.
$ErrorActionPreference = 'Stop'

Add-Type -Namespace Jaal -Name AnimationEffects -MemberDefinition @'
[DllImport("user32.dll", EntryPoint = "SystemParametersInfoW", SetLastError = true)]
public static extern bool Get(uint action, uint unused, out int enabled, uint flags);
[DllImport("user32.dll", EntryPoint = "SystemParametersInfoW", SetLastError = true)]
public static extern bool Set(uint action, uint unused, IntPtr enabled, uint flags);
'@
$enabled = 0
if (-not [Jaal.AnimationEffects]::Get(0x1042, 0, [ref]$enabled, 0)) { throw 'Could not read Windows animation effects' }
"Windows animation effects before setup: $enabled"
if (-not $enabled -and -not [Jaal.AnimationEffects]::Set(0x1043, 0, [IntPtr]1, 0)) {
  throw 'Could not enable Windows animation effects'
}
if (-not [Jaal.AnimationEffects]::Get(0x1042, 0, [ref]$enabled, 0) -or -not $enabled) {
  throw 'Windows animation effects are disabled'
}
