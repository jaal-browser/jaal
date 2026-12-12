# Window and input helpers for the engine acceptance scripts on Windows.
#   win-input.ps1 rect <hwnd>              -> "left top right bottom"
#   win-input.ps1 client <hwnd>            -> the client area, same form, in screen pixels
#   win-input.ps1 front <hwnd>             brings the window to the front
#   win-input.ps1 click <x> <y>            left click at screen coordinates
#   win-input.ps1 move <x> <y>             moves the pointer there
#   win-input.ps1 wheel <x> <y> <up|down> <notches>   mouse wheel there
#   win-input.ps1 key <chord>              one key or chord to the focused window:
#                                          esc, enter, f11, a, ctrl+t, alt+f4, win+up
#   win-input.ps1 type <text>              types the text into the focused window
#   win-input.ps1 place <hwnd> <x> <y> <w> <h> [any]   moves and resizes the window;
#                                          any: to a size larger than the screen too
#   win-input.ps1 show <hwnd> <minimize|maximize|restore|minimizeinactive|showinactive>
#                                          the inactive two minimize and restore
#                                          without activating any window
#   win-input.ps1 postclickseries <hwnd> <clickhwnd> <x> <y> <prefix> <n>   click, then n frames of hwnd
#   win-input.ps1 postdragseries <hwnd> <x1,y1> <x2,y2> <prefix> <n> <hold-ms>   drag, filmed in n frames; up hold-ms after the moves (-1 keeps it down)
#   win-input.ps1 state <hwnd>             -> minimized, maximized or normal
#   win-input.ps1 foreground               -> the foreground window's handle
#   win-input.ps1 workheight               -> the primary display's work area
#                                          height in DIPs, as --window-size counts
#   win-input.ps1 shot <hwnd> <png>        screenshot of the window's rectangle
#   win-input.ps1 pixel <x> <y>            -> "r g b" of one screen pixel
#   win-input.ps1 row <x1> <x2> <y>        -> "step min max" for one screen row:
#                                          the largest change between neighbouring
#                                          pixels, and the darkest and lightest
#                                          pixel (0 to 255). Blur lowers the step.
#   win-input.ps1 span <x1> <x2> <y> <r> <g> <b>   -> "first last": the first and
#                                          last x in that screen row whose pixel
#                                          is not that color (a difference over
#                                          24 in some channel), or "none"
#   win-input.ps1 children <hwnd>          -> one line per direct child window:
#                                          "hwnd class visible left top right bottom"
#   win-input.ps1 toplevel <pid>           -> one line per visible top-level window
#                                          of the process: "hwnd class owner
#                                          taskbar left top right bottom"
#   win-input.ps1 owned <hwnd>             -> the same, for the visible windows
#                                          that window owns, in any process
#   win-input.ps1 wake                     closes a running screen saver, so input
#                                          and screenshots reach the desktop
#   win-input.ps1 enabled <hwnd>           -> 1 when the window takes input, 0 while
#                                          a modal dialog has disabled it
#   win-input.ps1 buttonpoint <hwnd> <name> -> client pixel at the named button's center
#   win-input.ps1 print <hwnd> <png>       screenshot of the window itself
#                                          (PrintWindow), even behind other windows
#   win-input.ps1 image-contrast <png> <x> <y> <radius>
#                                          largest channel range in a square
#   win-input.ps1 postright <hwnd> <x> <y> right click, posted the same way
#   win-input.ps1 postmodclick <hwnd> <x> <y> <ctrl|shift>
#                                          left click with Ctrl or Shift held,
#                                          as the button messages' MK_ flags
#   win-input.ps1 postwheel <hwnd> <x> <y> <notches> <up|down>
#                                          a vertical wheel turn, posted
#   win-input.ps1 postdraghold <hwnd> <x1> <y1> <x2> <y2>
#                                          postdrag without the release
#   win-input.ps1 postrelease <hwnd> <x> <y> releases the left button
#   win-input.ps1 postdrag <hwnd> <x1> <y1> <x2> <y2>   left-button drag from
#                                          one client point to another, posted
#   win-input.ps1 close <hwnd>             asks the window to close, as its close
#                                          button does
#   win-input.ps1 postclick <hwnd> <x> <y> left click at client coordinates,
#                                          posted to the window: no pointer move,
#                                          no foreground change
#   win-input.ps1 childat <hwnd> <x> <y>   -> "hwnd class" of the direct child a real
#                                          click at that client pixel reaches: the
#                                          topmost visible one there that doesn't
#                                          answer WM_NCHITTEST with HTTRANSPARENT
#   win-input.ps1 keyboardfocus <hwnd>     -> the window with keyboard focus in
#                                          that window's thread, or 0
#   win-input.ps1 activatebehind <hwnd>    makes the window its thread's active
#                                          window; on an idle desktop that also
#                                          brings it to the front
#   win-input.ps1 inputdesktop             -> 1 when this runs on the desktop
#                                          that takes the person's input
#   win-input.ps1 sendchord <hwnd> <ctrl|ctrl+shift> <key>
#                                          a Ctrl or Ctrl+Shift chord sent to the
#                                          window, with no key really pressed
#   win-input.ps1 childat <hwnd> <x> <y>   -> "hwnd class" of the direct child a real
#                                          click at that client pixel reaches: the
#                                          topmost visible one there that doesn't
#                                          answer WM_NCHITTEST with HTTRANSPARENT
param([string]$Command, [string]$A, [string]$B, [string]$C, [string]$D, [string]$E, [string]$F)
$ErrorActionPreference = "Stop"
if (-not ('JaalWin' -as [type])) {
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class JaalWin {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT { public ushort Vk, Scan; public uint Flags, Time; public IntPtr Extra; }
  // INPUT with its union padded to the size of MOUSEINPUT, the largest member.
  [StructLayout(LayoutKind.Sequential)] public struct INPUT { public uint Type; public KEYBDINPUT Key; public long Padding; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [StructLayout(LayoutKind.Sequential)] public struct LASTINPUTINFO { public uint Size; public uint Time; }
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LASTINPUTINFO info);
  // Milliseconds since the person at the machine last touched the keyboard
  // or mouse.
  public static uint IdleMs() {
    LASTINPUTINFO info = new LASTINPUTINFO();
    info.Size = (uint)Marshal.SizeOf(info);
    GetLastInputInfo(ref info);
    return (uint)Environment.TickCount - info.Time;
  }
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int height, uint flags);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, int d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint f, UIntPtr e);
  [DllImport("user32.dll")] public static extern uint SendInput(uint n, INPUT[] inputs, int size);
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr parent, EnumProc proc, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc proc, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint cmd);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder name, int max);
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtr(IntPtr h, int index);
  [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  public static string ClassName(IntPtr h) {
    System.Text.StringBuilder name = new System.Text.StringBuilder(256);
    GetClassNameW(h, name, 256);
    return name.ToString().Replace(' ', '_');
  }
  static string Describe(IntPtr h) {
    RECT r; GetWindowRect(h, out r);
    return r.Left + " " + r.Top + " " + r.Right + " " + r.Bottom;
  }
  public static System.Collections.Generic.List<string> Children(IntPtr parent) {
    System.Collections.Generic.List<string> lines = new System.Collections.Generic.List<string>();
    EnumChildWindows(parent, delegate(IntPtr h, IntPtr l) {
      if (GetParent(h) == parent) {
        lines.Add(h.ToInt64() + " " + ClassName(h) + " " + (IsWindowVisible(h) ? 1 : 0) + " " + Describe(h));
      }
      return true;
    }, IntPtr.Zero);
    return lines;
  }
  // Visible top-level windows: of one process (pid), or owned by one window
  // (owner_filter) whatever process made them. Chrome shows file dialogs from
  // a utility process, owned by the browser's window.
  public static System.Collections.Generic.List<string> TopLevel(uint pid, IntPtr owner_filter) {
    System.Collections.Generic.List<string> lines = new System.Collections.Generic.List<string>();
    EnumWindows(delegate(IntPtr h, IntPtr l) {
      uint owner_pid; GetWindowThreadProcessId(h, out owner_pid);
      bool wanted = owner_filter != IntPtr.Zero ? GetWindow(h, 4) == owner_filter : owner_pid == pid;
      if (wanted && IsWindowVisible(h)) {
        IntPtr owner = GetWindow(h, 4);
        long ex = GetWindowLongPtr(h, -20).ToInt64();
        // What the taskbar shows: an unowned window that isn't a tool
        // window, or any window that asks for a button.
        bool taskbar = (ex & 0x00040000) != 0 || (owner == IntPtr.Zero && (ex & 0x00000080) == 0);
        lines.Add(h.ToInt64() + " " + ClassName(h) + " " + owner.ToInt64() + " " + (taskbar ? 1 : 0) + " " + Describe(h));
      }
      return true;
    }, IntPtr.Zero);
    return lines;
  }
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr OpenDesktopW(string name, uint flags, bool inherit, uint access);
  [DllImport("user32.dll")] public static extern bool EnumDesktopWindows(IntPtr desk, EnumProc proc, IntPtr l);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [StructLayout(LayoutKind.Sequential)]
  private struct MSG { public IntPtr Window; public uint Id; public IntPtr W, L; public uint Time; public POINT Position; public uint Private; }
  [DllImport("user32.dll")] static extern bool PeekMessageW(out MSG msg, IntPtr h, uint low, uint high, uint remove);
  [DllImport("user32.dll")] static extern bool GetKeyboardState(byte[] state);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] state);
  // A posted key leaves the modifier state alone, and GPUI reads Ctrl and
  // Shift from GetKeyState. Sharing the window thread's input state for the
  // length of the chord holds them down for it alone: no real key is pressed
  // and no window is activated.
  public static void SendChord(IntPtr h, bool ctrl, bool shift, int vk) {
    uint pid;
    uint thread = GetWindowThreadProcessId(h, out pid);
    uint self = GetCurrentThreadId();
    // AttachThreadInput requires both threads to have a message queue.
    MSG message;
    PeekMessageW(out message, IntPtr.Zero, 0, 0, 0);
    if (!AttachThreadInput(self, thread, true)) throw new Exception("could not share the window's input state");
    try {
      byte[] before = new byte[256];
      if (!GetKeyboardState(before)) throw new Exception("could not read the window's keyboard state");
      byte[] held = (byte[])before.Clone();
      if (ctrl) { held[0x11] = 0x80; held[0xA2] = 0x80; }
      if (shift) { held[0x10] = 0x80; held[0xA0] = 0x80; }
      if (!SetKeyboardState(held)) throw new Exception("could not set the window's keyboard state");
      try {
        SendMessageW(h, 0x0100, (IntPtr)vk, (IntPtr)1);
        SendMessageW(h, 0x0101, (IntPtr)vk, unchecked((IntPtr)0xC0000001L));
      } finally {
        SetKeyboardState(before);
      }
    } finally {
      AttachThreadInput(self, thread, false);
    }
  }
  [DllImport("user32.dll")] public static extern bool CloseDesktop(IntPtr d);
  // A screen saver runs on its own desktop, where a WM_CLOSE ends it. While it
  // runs, SendInput and screen copies from the default desktop fail.
  public static int CloseScreenSaver() {
    IntPtr desk = OpenDesktopW("Screen-saver", 0, false, 0x0001 | 0x0040 | 0x0080);
    if (desk == IntPtr.Zero) return 0;
    int closed = 0;
    EnumDesktopWindows(desk, delegate(IntPtr h, IntPtr l) {
      if (IsWindowVisible(h)) { PostMessageW(h, 0x0010, IntPtr.Zero, IntPtr.Zero); closed++; }
      return true;
    }, IntPtr.Zero);
    CloseDesktop(desk);
    return closed;
  }
  // Types one UTF-16 unit as a key press that carries the character itself,
  // so the keyboard layout doesn't matter.
  public static void TypeUnit(char unit) {
    INPUT[] inputs = new INPUT[2];
    inputs[0].Type = 1; inputs[0].Key.Scan = unit; inputs[0].Key.Flags = 0x0004;
    inputs[1].Type = 1; inputs[1].Key.Scan = unit; inputs[1].Key.Flags = 0x0004 | 0x0002;
    SendInput(2, inputs, Marshal.SizeOf(typeof(INPUT)));
  }
  [StructLayout(LayoutKind.Sequential)] public struct GUITHREADINFO {
    public int Size, Flags;
    public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
    public RECT CaretRect;
  }
  [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GUITHREADINFO info);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint from, uint to, bool attach);
  [DllImport("user32.dll")] static extern IntPtr SetActiveWindow(IntPtr h);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  // The window a key typed now goes to: its thread's keyboard focus.
  public static IntPtr KeyboardFocus(IntPtr h) {
    uint pid;
    GUITHREADINFO info = new GUITHREADINFO();
    info.Size = Marshal.SizeOf(info);
    if (!GetGUIThreadInfo(GetWindowThreadProcessId(h, out pid), ref info)) return IntPtr.Zero;
    return info.Focus;
  }
  // Makes the window its thread's active window, as when the person last
  // used it. Once the desktop has been idle past the foreground lock,
  // Windows brings it to the front too.
  public static bool ActivateBehind(IntPtr h) {
    uint pid;
    uint thread = GetWindowThreadProcessId(h, out pid);
    uint self = GetCurrentThreadId();
    if (!AttachThreadInput(self, thread, true)) return false;
    try {
      SetActiveWindow(h);
    } finally {
      AttachThreadInput(self, thread, false);
    }
    GUITHREADINFO info = new GUITHREADINFO();
    info.Size = Marshal.SizeOf(info);
    return GetGUIThreadInfo(thread, ref info) && info.Active == h;
  }
  [DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(uint thread);
  [DllImport("user32.dll")] static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern bool GetUserObjectInformationW(IntPtr h, int index, System.Text.StringBuilder info, int length, out int needed);
  static string DesktopName(IntPtr desk) {
    var name = new System.Text.StringBuilder(256);
    int needed;
    return GetUserObjectInformationW(desk, 2, name, name.Capacity * 2, out needed) ? name.ToString() : "";  // UOI_NAME
  }
  // Whether this process runs on the desktop that takes the person's input.
  // check-desktop.ps1 gives each check one that never does.
  public static bool OnInputDesktop() {
    IntPtr input = OpenInputDesktop(0, false, 0x0001);  // DESKTOP_READOBJECTS
    if (input == IntPtr.Zero) return false;
    try {
      return DesktopName(input) == DesktopName(GetThreadDesktop(GetCurrentThreadId()));
    } finally {
      CloseDesktop(input);
    }
  }
}
"@
# Physical pixels everywhere, so window rects, clicks and screenshots agree on
# a scaled display.
[void][JaalWin]::SetProcessDPIAware()
}
$keys = @{
  esc = 0x1B; enter = 0x0D; tab = 0x09; space = 0x20; backspace = 0x08; delete = 0x2E
  up = 0x26; down = 0x28; left = 0x25; right = 0x27; home = 0x24; end = 0x23
  ctrl = 0x11; shift = 0x10; alt = 0x12; win = 0x5B; comma = 0xBC
}
function VirtualKey([string]$name) {
  if ($keys.ContainsKey($name)) { return $keys[$name] }
  if ($name -match '^f(\d+)$') { return 0x6F + [int]$Matches[1] }
  if ($name.Length -eq 1) { return [int][char]$name.ToUpper() }
  throw "unknown key $name"
}
switch ($Command) {
  "buttonpoint" {
    Add-Type -AssemblyName UIAutomationClient
    Add-Type -AssemblyName UIAutomationTypes
    $h = [IntPtr][long]$A
    $dialog = [System.Windows.Automation.AutomationElement]::FromHandle($h)
    $name = [System.Windows.Automation.PropertyCondition]::new(
      [System.Windows.Automation.AutomationElement]::NameProperty, $B)
    $kind = [System.Windows.Automation.PropertyCondition]::new(
      [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
      [System.Windows.Automation.ControlType]::Button)
    $condition = [System.Windows.Automation.AndCondition]::new($name, $kind)
    $button = $dialog.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
    if (!$button -or $button.Current.IsOffscreen -or !$button.Current.IsEnabled) {
      throw "no visible, enabled '$B' button in window $A"
    }
    $bounds = $button.Current.BoundingRectangle
    $origin = New-Object JaalWin+POINT
    if (![JaalWin]::ClientToScreen($h, [ref]$origin)) { throw "no client origin for window $A" }
    $x = [Math]::Round($bounds.X + $bounds.Width / 2 - $origin.X)
    $y = [Math]::Round($bounds.Y + $bounds.Height / 2 - $origin.Y)
    "$x $y"
  }
  "wake" {
    if ([JaalWin]::CloseScreenSaver() -gt 0) { Start-Sleep -Milliseconds 1500 }
  }
  "rect" {
    $r = New-Object JaalWin+RECT
    [void][JaalWin]::GetWindowRect([IntPtr][long]$A, [ref]$r)
    "$($r.Left) $($r.Top) $($r.Right) $($r.Bottom)"
  }
  "client" {
    $h = [IntPtr][long]$A
    $r = New-Object JaalWin+RECT
    [void][JaalWin]::GetClientRect($h, [ref]$r)
    $p = New-Object JaalWin+POINT
    [void][JaalWin]::ClientToScreen($h, [ref]$p)
    "$($p.X) $($p.Y) $($p.X + $r.Right) $($p.Y + $r.Bottom)"
  }
  "front" {
    $h = [IntPtr][long]$A
    # An Alt tap lets this process move another window to the front.
    [JaalWin]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero)
    [JaalWin]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
    if ([JaalWin]::IsIconic($h)) { [void][JaalWin]::ShowWindow($h, 9) }
    [void][JaalWin]::SetForegroundWindow($h)
  }
  "foreground" { [long][JaalWin]::GetForegroundWindow() }
  "workheight" {
    # Chrome scales --window-size by the monitor's own DPI, which can differ
    # from the system DPI this process got from SetProcessDPIAware, so this
    # thread reads the primary monitor per-monitor aware.
    if (-not ('JaalMonitor' -as [type])) {
      Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class JaalMonitor {
  [StructLayout(LayoutKind.Sequential)] struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] struct INFO { public int Size; public RECT Monitor; public RECT Work; public uint Flags; }
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
  [DllImport("user32.dll")] static extern IntPtr MonitorFromPoint(long point, uint flags);
  [DllImport("user32.dll")] static extern bool GetMonitorInfoW(IntPtr monitor, ref INFO info);
  [DllImport("shcore.dll")] static extern int GetDpiForMonitor(IntPtr monitor, int type, out uint x, out uint y);
  public static int WorkHeight() {
    IntPtr before = SetThreadDpiAwarenessContext(new IntPtr(-4));
    try {
      IntPtr monitor = MonitorFromPoint(0, 1);
      INFO info = new INFO();
      info.Size = Marshal.SizeOf(typeof(INFO));
      uint x, y;
      if (!GetMonitorInfoW(monitor, ref info) || GetDpiForMonitor(monitor, 0, out x, out y) != 0) {
        throw new InvalidOperationException("no primary monitor");
      }
      return (info.Work.Bottom - info.Work.Top) * 96 / (int)y;
    } finally {
      SetThreadDpiAwarenessContext(before);
    }
  }
}
"@
    }
    [JaalMonitor]::WorkHeight()
  }
  "watchforeground" {
    # Until process A exits: every 100 ms, a line in file B when the
    # foreground window is one of A's: the time, the window and its class,
    # so a failure says which window came forward, and how long the person
    # at the machine had been idle, which tells their own click on the
    # window from the browser taking the foreground.
    $target = [uint32]$A
    while (Get-Process -Id $target -ErrorAction SilentlyContinue) {
      $owner = [uint32]0
      $front = [JaalWin]::GetForegroundWindow()
      [void][JaalWin]::GetWindowThreadProcessId($front, [ref]$owner)
      if ($owner -eq $target) {
        $name = New-Object System.Text.StringBuilder 256
        [void][JaalWin]::GetClassNameW($front, $name, 256)
        Add-Content -Path $B -Value "$(Get-Date -Format o) $([long]$front) $name idle $([JaalWin]::IdleMs())"
      }
      Start-Sleep -Milliseconds 100
    }
  }
  "click" {
    [void][JaalWin]::SetCursorPos([int]$A, [int]$B)
    Start-Sleep -Milliseconds 60
    [JaalWin]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
    [JaalWin]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
  }
  "move" { [void][JaalWin]::SetCursorPos([int]$A, [int]$B) }
  "wheel" {
    [void][JaalWin]::SetCursorPos([int]$A, [int]$B)
    Start-Sleep -Milliseconds 60
    # A direction word, not a signed count: PowerShell reads an argument like
    # -12 as a parameter name.
    if ($C -ne "up" -and $C -ne "down") { throw "wheel takes up or down, got '$C'" }
    $step = if ($C -eq "down") { -120 } else { 120 }
    for ($i = 0; $i -lt [int]$D; $i++) {
      [JaalWin]::mouse_event(0x0800, 0, 0, $step, [UIntPtr]::Zero)
      Start-Sleep -Milliseconds 15
    }
  }
  "hwheel" {
    [void][JaalWin]::SetCursorPos([int]$A, [int]$B)
    Start-Sleep -Milliseconds 60
    [JaalWin]::mouse_event(0x1000, 0, 0, 120, [UIntPtr]::Zero)
  }
  "key" {
    $parts = $A.ToLower().Split("+") | ForEach-Object { VirtualKey $_ }
    foreach ($vk in $parts) { [JaalWin]::keybd_event([byte]$vk, 0, 0, [UIntPtr]::Zero) }
    [array]::Reverse($parts)
    foreach ($vk in $parts) { [JaalWin]::keybd_event([byte]$vk, 0, 2, [UIntPtr]::Zero) }
  }
  "type" {
    foreach ($unit in $A.ToCharArray()) { [JaalWin]::TypeUnit($unit); Start-Sleep -Milliseconds 12 }
  }
  "place" {
    # SWP_NOZORDER | SWP_NOACTIVATE, and SWP_NOSENDCHANGING keeps Windows
    # from holding the window to the screen's size.
    $flags = 0x0004 -bor 0x0010
    if ($F -eq "any") { $flags = $flags -bor 0x0400 }
    [void][JaalWin]::SetWindowPos([IntPtr][long]$A, [IntPtr]::Zero, [int]$B, [int]$C, [int]$D, [int]$E, $flags)
  }
  "show" {
    $cmd = @{ minimize = 6; maximize = 3; restore = 9; showinactive = 4; minimizeinactive = 7 }[$B]
    [void][JaalWin]::ShowWindow([IntPtr][long]$A, $cmd)
  }
  "state" {
    $h = [IntPtr][long]$A
    if ([JaalWin]::IsIconic($h)) { "minimized" } elseif ([JaalWin]::IsZoomed($h)) { "maximized" } else { "normal" }
  }
  "shot" {
    $r = New-Object JaalWin+RECT
    [void][JaalWin]::GetWindowRect([IntPtr][long]$A, [ref]$r)
    $w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, $bmp.Size)
    $bmp.Save($B, [System.Drawing.Imaging.ImageFormat]::Png)
  }
  "pixel" {
    $bmp = New-Object System.Drawing.Bitmap 1, 1
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen([int]$A, [int]$B, 0, 0, $bmp.Size)
    # Not $c: PowerShell names ignore case, and $C is a string parameter.
    $color = $bmp.GetPixel(0, 0)
    "$($color.R) $($color.G) $($color.B)"
  }
  "row" {
    $x1 = [int]$A; $x2 = [int]$B
    $bmp = New-Object System.Drawing.Bitmap ($x2 - $x1), 1
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($x1, [int]$C, 0, 0, $bmp.Size)
    $step = 0; $min = 255; $max = 0; $previous = $null
    for ($x = 0; $x -lt $bmp.Width; $x++) {
      $color = $bmp.GetPixel($x, 0)
      $light = [int](($color.R + $color.G + $color.B) / 3)
      if ($light -lt $min) { $min = $light }
      if ($light -gt $max) { $max = $light }
      if ($previous) {
        $change = [Math]::Max([Math]::Abs($color.R - $previous.R), [Math]::Max([Math]::Abs($color.G - $previous.G), [Math]::Abs($color.B - $previous.B)))
        if ($change -gt $step) { $step = $change }
      }
      $previous = $color
    }
    "$step $min $max"
  }
  "span" {
    $x1 = [int]$A; $x2 = [int]$B
    $bmp = New-Object System.Drawing.Bitmap ($x2 - $x1), 1
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($x1, [int]$C, 0, 0, $bmp.Size)
    $first = -1; $last = -1
    for ($x = 0; $x -lt $bmp.Width; $x++) {
      $color = $bmp.GetPixel($x, 0)
      if ([Math]::Abs($color.R - [int]$D) -gt 24 -or [Math]::Abs($color.G - [int]$E) -gt 24 -or [Math]::Abs($color.B - [int]$F) -gt 24) {
        if ($first -lt 0) { $first = $x }
        $last = $x
      }
    }
    if ($first -lt 0) { "none" } else { "$($x1 + $first) $($x1 + $last)" }
  }
  "children" { [JaalWin]::Children([IntPtr][long]$A) }
  "window-thread" {
    [uint32]$windowProcess = 0
    [JaalWin]::GetWindowThreadProcessId([IntPtr][long]$A, [ref]$windowProcess)
  }
  "toplevel" { [JaalWin]::TopLevel([uint32]$A, [IntPtr]::Zero) }
  "owned" { [JaalWin]::TopLevel(0, [IntPtr][long]$A) }
  "enabled" { if ([JaalWin]::IsWindowEnabled([IntPtr][long]$A)) { 1 } else { 0 } }
  "print" {
    $h = [IntPtr][long]$A
    $r = New-Object JaalWin+RECT
    [void][JaalWin]::GetWindowRect($h, [ref]$r)
    $bmp = New-Object System.Drawing.Bitmap ([Math]::Max(1, $r.Right - $r.Left)), ([Math]::Max(1, $r.Bottom - $r.Top))
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $dc = $g.GetHdc()
    # PW_RENDERFULLCONTENT, so GPU-drawn content is in the picture.
    [void][JaalWin]::PrintWindow($h, $dc, 2)
    $g.ReleaseHdc($dc); $g.Dispose()
    $bmp.Save($B); $bmp.Dispose()
  }
  "image-contrast" {
    $bmp = [System.Drawing.Bitmap]::new($A)
    try {
      $min = @(255, 255, 255); $max = @(0, 0, 0)
      for ($y = [int]$C - [int]$D; $y -le [int]$C + [int]$D; $y++) {
        for ($x = [int]$B - [int]$D; $x -le [int]$B + [int]$D; $x++) {
          $pixel = $bmp.GetPixel($x, $y)
          $channels = @($pixel.R, $pixel.G, $pixel.B)
          for ($i = 0; $i -lt 3; $i++) {
            $min[$i] = [Math]::Min([int]$min[$i], [int]$channels[$i])
            $max[$i] = [Math]::Max([int]$max[$i], [int]$channels[$i])
          }
        }
      }
      [Math]::Max($max[0] - $min[0], [Math]::Max($max[1] - $min[1], $max[2] - $min[2]))
    } finally {
      $bmp.Dispose()
    }
  }
  "postclick" {
    $h = [IntPtr][long]$A
    $lp = [IntPtr](([int]$C -shl 16) -bor ([int]$B -band 0xFFFF))
    [void][JaalWin]::PostMessageW($h, 0x0200, [IntPtr]0, $lp)  # WM_MOUSEMOVE
    [void][JaalWin]::PostMessageW($h, 0x0201, [IntPtr]1, $lp)  # WM_LBUTTONDOWN
    [void][JaalWin]::PostMessageW($h, 0x0202, [IntPtr]0, $lp)  # WM_LBUTTONUP
  }
  "pngpixel" {
    $bitmap = [System.Drawing.Bitmap]::new($A)
    try {
      $color = $bitmap.GetPixel([int]$B, [int]$C)
      "$($color.R) $($color.G) $($color.B)"
    } finally {
      $bitmap.Dispose()
    }
  }
  "postdoubleclick" {
    # Two clicks close enough together to count as a double click.
    $h = [IntPtr][long]$A
    $lp = [IntPtr](([int]$C -shl 16) -bor ([int]$B -band 0xFFFF))
    [void][JaalWin]::PostMessageW($h, 0x0200, [IntPtr]0, $lp)  # WM_MOUSEMOVE
    foreach ($i in 1, 2) {
      [void][JaalWin]::PostMessageW($h, 0x0201, [IntPtr]1, $lp)  # WM_LBUTTONDOWN
      [void][JaalWin]::PostMessageW($h, 0x0202, [IntPtr]0, $lp)  # WM_LBUTTONUP
    }
  }
  "postmodclick" {
    # The button messages carry the held keys in wParam. The keyboard itself
    # is never touched, so nothing else sees Ctrl or Shift go down.
    $h = [IntPtr][long]$A
    $lp = [IntPtr](([int]$C -shl 16) -bor ([int]$B -band 0xFFFF))
    $key = switch ($D) { "ctrl" { 0x0008 } "shift" { 0x0004 } default { throw "postmodclick: ctrl or shift, not $D" } }
    [void][JaalWin]::PostMessageW($h, 0x0200, [IntPtr]$key, $lp)        # WM_MOUSEMOVE
    [void][JaalWin]::PostMessageW($h, 0x0201, [IntPtr](1 -bor $key), $lp)  # WM_LBUTTONDOWN
    [void][JaalWin]::PostMessageW($h, 0x0202, [IntPtr]$key, $lp)        # WM_LBUTTONUP
  }
  "postright" {
    $h = [IntPtr][long]$A
    $lp = [IntPtr](([int]$C -shl 16) -bor ([int]$B -band 0xFFFF))
    [void][JaalWin]::PostMessageW($h, 0x0200, [IntPtr]0, $lp)  # WM_MOUSEMOVE
    [void][JaalWin]::PostMessageW($h, 0x0204, [IntPtr]2, $lp)  # WM_RBUTTONDOWN
    [void][JaalWin]::PostMessageW($h, 0x0205, [IntPtr]0, $lp)  # WM_RBUTTONUP
  }
  "postdrag" {
    # Press at (B, C), move in steps to (D, E) with the button held, release.
    $h = [IntPtr][long]$A
    $from = @([int]$B, [int]$C); $to = @([int]$D, [int]$E)
    $at = { param($x, $y) [IntPtr](([int]$y -shl 16) -bor ([int]$x -band 0xFFFF)) }
    [void][JaalWin]::PostMessageW($h, 0x0200, [IntPtr]0, (& $at $from[0] $from[1]))
    [void][JaalWin]::PostMessageW($h, 0x0201, [IntPtr]1, (& $at $from[0] $from[1]))
    Start-Sleep -Milliseconds 80
    for ($i = 1; $i -le 12; $i++) {
      $x = $from[0] + ($to[0] - $from[0]) * $i / 12
      $y = $from[1] + ($to[1] - $from[1]) * $i / 12
      [void][JaalWin]::PostMessageW($h, 0x0200, [IntPtr]1, (& $at $x $y))  # WM_MOUSEMOVE, MK_LBUTTON
      Start-Sleep -Milliseconds 30
    }
    Start-Sleep -Milliseconds 120
    [void][JaalWin]::PostMessageW($h, 0x0202, [IntPtr]0, (& $at $to[0] $to[1]))
  }
  "postdraghold" {
    # The same press and moves as postdrag, with the button still down, for
    # a picture of a drag or a key pressed during one.
    $h = [IntPtr][long]$A
    $from = @([int]$B, [int]$C); $to = @([int]$D, [int]$E)
    $at = { param($x, $y) [IntPtr](([int]$y -shl 16) -bor ([int]$x -band 0xFFFF)) }
    [void][JaalWin]::PostMessageW($h, 0x0200, [IntPtr]0, (& $at $from[0] $from[1]))
    [void][JaalWin]::PostMessageW($h, 0x0201, [IntPtr]1, (& $at $from[0] $from[1]))
    Start-Sleep -Milliseconds 80
    for ($i = 1; $i -le 12; $i++) {
      $x = $from[0] + ($to[0] - $from[0]) * $i / 12
      $y = $from[1] + ($to[1] - $from[1]) * $i / 12
      [void][JaalWin]::PostMessageW($h, 0x0200, [IntPtr]1, (& $at $x $y))  # WM_MOUSEMOVE, MK_LBUTTON
      Start-Sleep -Milliseconds 30
    }
  }
  "postrelease" {
    $lp = [IntPtr](([int]$C -shl 16) -bor ([int]$B -band 0xFFFF))
    [void][JaalWin]::PostMessageW([IntPtr][long]$A, 0x0202, [IntPtr]0, $lp)  # WM_LBUTTONUP
  }
  "close" { [void][JaalWin]::PostMessageW([IntPtr][long]$A, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) }  # WM_CLOSE
  "printseries" {
    # C pictures of window A, D ms apart, as B-0.png, B-1.png...: frames of
    # an animation.
    $h = [IntPtr][long]$A
    for ($i = 0; $i -lt [int]$C; $i++) {
      $r = New-Object JaalWin+RECT
      [void][JaalWin]::GetWindowRect($h, [ref]$r)
      $bmp = New-Object System.Drawing.Bitmap ([Math]::Max(1, $r.Right - $r.Left)), ([Math]::Max(1, $r.Bottom - $r.Top))
      $g = [System.Drawing.Graphics]::FromImage($bmp)
      $dc = $g.GetHdc()
      [void][JaalWin]::PrintWindow($h, $dc, 2)
      $g.ReleaseHdc($dc); $g.Dispose()
      $bmp.Save("$B-$i.png"); $bmp.Dispose()
      Start-Sleep -Milliseconds ([int]$D)
    }
  }
  "postdragseries" {
    # A drag filmed: press at B ("x,y" in client pixels), move in 12 steps
    # to C ("x,y") with the button held, one step per frame, and take E
    # pictures of window A as fast as it can, as D-0.png, D-1.png... The
    # button goes up F ms after the last step; F of -1 keeps it held.
    # Prints each frame's time in ms and "up" where the button went up.
    $h = [IntPtr][long]$A
    $from = $B.Split(",") | ForEach-Object { [int]$_ }
    $to = $C.Split(",") | ForEach-Object { [int]$_ }
    $at = { param($x, $y) [IntPtr](([int]$y -shl 16) -bor ([int]$x -band 0xFFFF)) }
    [void][JaalWin]::PostMessageW($h, 0x0200, [IntPtr]0, (& $at $from[0] $from[1]))
    [void][JaalWin]::PostMessageW($h, 0x0201, [IntPtr]1, (& $at $from[0] $from[1]))
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $times = @()
    $frames = New-Object System.Collections.Generic.List[System.Drawing.Bitmap]
    $still = $null
    for ($i = 0; $i -lt [int]$E; $i++) {
      if ($i -ge 1 -and $i -le 12) {
        $x = $from[0] + ($to[0] - $from[0]) * $i / 12
        $y = $from[1] + ($to[1] - $from[1]) * $i / 12
        [void][JaalWin]::PostMessageW($h, 0x0200, [IntPtr]1, (& $at $x $y))  # WM_MOUSEMOVE, MK_LBUTTON
        if ($i -eq 12) { $still = $clock.ElapsedMilliseconds }
      }
      if ($null -ne $still -and [int]$F -ge 0 -and $clock.ElapsedMilliseconds - $still -ge [int]$F) {
        [void][JaalWin]::PostMessageW($h, 0x0202, [IntPtr]0, (& $at $to[0] $to[1]))  # WM_LBUTTONUP
        $times += "up"
        $still = $null
      }
      $r = New-Object JaalWin+RECT
      [void][JaalWin]::GetWindowRect($h, [ref]$r)
      $bmp = New-Object System.Drawing.Bitmap ([Math]::Max(1, $r.Right - $r.Left)), ([Math]::Max(1, $r.Bottom - $r.Top))
      $g = [System.Drawing.Graphics]::FromImage($bmp)
      $dc = $g.GetHdc()
      [void][JaalWin]::PrintWindow($h, $dc, 2)
      $g.ReleaseHdc($dc); $g.Dispose()
      $times += $clock.ElapsedMilliseconds
      # Saved after the drag: a PNG write per frame halves the frame rate.
      $frames.Add($bmp)
    }
    if ($null -ne $still -and [int]$F -ge 0) {
      # The frames ran out first: the button still goes up.
      [void][JaalWin]::PostMessageW($h, 0x0202, [IntPtr]0, (& $at $to[0] $to[1]))
      $times += "up"
    }
    for ($i = 0; $i -lt $frames.Count; $i++) { $frames[$i].Save("$D-$i.png"); $frames[$i].Dispose() }
    $times -join " "
  }
  "postclickseries" {
    # Posts a click to window B at (C, D) in its client pixels, then takes
    # F pictures of window A as fast as it can, as E-0.png, E-1.png...: an
    # animation the click starts, from its first frame. One process, so
    # PowerShell's start-up doesn't fall between the click and the frames.
    $target = [IntPtr][long]$B
    $lp = [IntPtr](([int]$D -shl 16) -bor ([int]$C -band 0xFFFF))
    [void][JaalWin]::PostMessageW($target, 0x0200, [IntPtr]0, $lp)
    [void][JaalWin]::PostMessageW($target, 0x0201, [IntPtr]1, $lp)
    [void][JaalWin]::PostMessageW($target, 0x0202, [IntPtr]0, $lp)
    $h = [IntPtr][long]$A
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $times = @()
    for ($i = 0; $i -lt [int]$F; $i++) {
      $r = New-Object JaalWin+RECT
      [void][JaalWin]::GetWindowRect($h, [ref]$r)
      $bmp = New-Object System.Drawing.Bitmap ([Math]::Max(1, $r.Right - $r.Left)), ([Math]::Max(1, $r.Bottom - $r.Top))
      $g = [System.Drawing.Graphics]::FromImage($bmp)
      $dc = $g.GetHdc()
      [void][JaalWin]::PrintWindow($h, $dc, 2)
      $g.ReleaseHdc($dc); $g.Dispose()
      $times += $clock.ElapsedMilliseconds
      $bmp.Save("$E-$i.png"); $bmp.Dispose()
    }
    $times -join " "
  }
  "postmove" {
    # The pointer moving over the window at client pixel (B, C), with no
    # real pointer moved.
    $lp = [IntPtr](([int]$C -shl 16) -bor ([int]$B -band 0xFFFF))
    [void][JaalWin]::PostMessageW([IntPtr][long]$A, 0x0200, [IntPtr]0, $lp)  # WM_MOUSEMOVE
  }
  "posthwheel" {
    # A sideways wheel turn at client pixel (B, C), D "left" or "right", as
    # a tilted wheel or a two-finger swipe sends: one notch, 120. (A word,
    # not a signed number: PowerShell reads "-120" as a parameter's name.)
    # Wheel messages carry screen coordinates.
    $h = [IntPtr][long]$A
    $p = New-Object JaalWin+POINT
    $p.X = [int]$B; $p.Y = [int]$C
    [void][JaalWin]::ClientToScreen($h, [ref]$p)
    $lp = [IntPtr](([int]$p.Y -shl 16) -bor ([int]$p.X -band 0xFFFF))
    $amount = if ($D -eq "left") { -120 } else { 120 }
    $wp = [IntPtr](($amount -band 0xFFFF) -shl 16)
    [void][JaalWin]::PostMessageW($h, 0x020E, $wp, $lp)  # WM_MOUSEHWHEEL
  }
  "postwheel" {
    # D notches of the wheel at client pixel (B, C), E "up" or "down",
    # posted so the pointer and the foreground stay the user's. Wheel
    # messages carry screen coordinates.
    $h = [IntPtr][long]$A
    $p = New-Object JaalWin+POINT
    $p.X = [int]$B; $p.Y = [int]$C
    [void][JaalWin]::ClientToScreen($h, [ref]$p)
    $lp = [IntPtr](([int]$p.Y -shl 16) -bor ([int]$p.X -band 0xFFFF))
    $amount = if ($E -eq "up") { 120 } else { -120 }
    $wp = [IntPtr](($amount -band 0xFFFF) -shl 16)
    for ($i = 0; $i -lt [int]$D; $i++) {
      [void][JaalWin]::PostMessageW($h, 0x020A, $wp, $lp)  # WM_MOUSEWHEEL
      Start-Sleep -Milliseconds 15
    }
  }
  "postxbutton" {
    # The mouse's back (D = 1) or forward (D = 2) button at client pixel
    # (B, C), pressed and let go.
    $h = [IntPtr][long]$A
    $lp = [IntPtr](([int]$C -shl 16) -bor ([int]$B -band 0xFFFF))
    $flag = if ([int]$D -eq 1) { 0x20 } else { 0x40 }  # MK_XBUTTON1, MK_XBUTTON2
    [void][JaalWin]::PostMessageW($h, 0x020B, [IntPtr](([int]$D -shl 16) -bor $flag), $lp)  # WM_XBUTTONDOWN
    [void][JaalWin]::PostMessageW($h, 0x020C, [IntPtr]([int]$D -shl 16), $lp)  # WM_XBUTTONUP
  }
  "childat" {
    $h = [IntPtr][long]$A
    $p = New-Object JaalWin+POINT
    $p.X = [int]$B; $p.Y = [int]$C
    [void][JaalWin]::ClientToScreen($h, [ref]$p)
    $lp = [IntPtr](([int]$p.Y -shl 16) -bor ([int]$p.X -band 0xFFFF))
    # GW_CHILD, then GW_HWNDNEXT: the children from the top of the z-order.
    $child = [JaalWin]::GetWindow($h, 5)
    $hit = $null
    while ($child -ne [IntPtr]::Zero -and -not $hit) {
      $r = New-Object JaalWin+RECT
      [void][JaalWin]::GetWindowRect($child, [ref]$r)
      if ([JaalWin]::IsWindowVisible($child) -and $p.X -ge $r.Left -and $p.X -lt $r.Right -and
          $p.Y -ge $r.Top -and $p.Y -lt $r.Bottom -and
          [long][JaalWin]::SendMessageW($child, 0x0084, [IntPtr]::Zero, $lp) -ne -1) {  # WM_NCHITTEST, HTTRANSPARENT
        $hit = $child
      }
      $child = [JaalWin]::GetWindow($child, 2)
    }
    if ($hit) { "$($hit.ToInt64()) $([JaalWin]::ClassName($hit))" } else { "0 none" }
  }
  "hittest" {
    # What window A says is at its client pixel (B, C): Windows' HT* code,
    # such as 1 for the client area, 2 for a title bar, 12 for the top
    # sizing border.
    $h = [IntPtr][long]$A
    $p = New-Object JaalWin+POINT
    $p.X = [int]$B; $p.Y = [int]$C
    [void][JaalWin]::ClientToScreen($h, [ref]$p)
    $lp = [IntPtr](([int]$p.Y -shl 16) -bor ([int]$p.X -band 0xFFFF))
    [long][JaalWin]::SendMessageW($h, 0x0084, [IntPtr]::Zero, $lp)  # WM_NCHITTEST
  }
  "postleave" { [void][JaalWin]::PostMessageW([IntPtr][long]$A, 0x02A3, [IntPtr]::Zero, [IntPtr]::Zero) }  # WM_MOUSELEAVE
  "postchars" {
    # Text typed into the window that has it focused inside, with no
    # keyboard focus taken: one WM_CHAR per UTF-16 unit.
    $h = [IntPtr][long]$A
    foreach ($unit in $B.ToCharArray()) {
      [void][JaalWin]::PostMessageW($h, 0x0102, [IntPtr][int]$unit, [IntPtr]1)  # WM_CHAR
      Start-Sleep -Milliseconds 15
    }
  }
  "keyboardfocus" { [long][JaalWin]::KeyboardFocus([IntPtr][long]$A) }
  "inputdesktop" { if ([JaalWin]::OnInputDesktop()) { 1 } else { 0 } }
  "activatebehind" {
    if (-not [JaalWin]::ActivateBehind([IntPtr][long]$A)) { throw "window $A did not become its thread's active window" }
  }
  "sendchord" {
    $mods = $B.ToLower().Split("+")
    [JaalWin]::SendChord([IntPtr][long]$A, $mods -contains "ctrl", $mods -contains "shift", (VirtualKey $C.ToLower()))
  }
  "postkey" {
    # A key without modifiers, by name (enter, esc, f3...).
    $h = [IntPtr][long]$A
    $vk = VirtualKey $B.ToLower()
    if ($C -eq "timestamp") { [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() }
    [void][JaalWin]::PostMessageW($h, 0x0100, [IntPtr][int]$vk, [IntPtr]1)  # WM_KEYDOWN
    [void][JaalWin]::PostMessageW($h, 0x0101, [IntPtr][int]$vk, [IntPtr]0xC0000001L)  # WM_KEYUP
  }
  default { throw "unknown command $Command" }
}
