# Confine one check and its browser processes to a job. On a developer's
# machine, give them a desktop that never becomes the input desktop. On a
# runner, checks.ts passes -Slots: the runner is the suite's own machine.
param([string]$Executable, [string]$Script, [switch]$UseRunnerDesktop, [int]$Slots = 0)

$ErrorActionPreference = 'Stop'
[Diagnostics.Process]::GetCurrentProcess().PriorityClass = 'BelowNormal'
Add-Type @"
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class JaalCheckDesktop {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct StartupInfo {
        public int Size;
        public string Reserved, Desktop, Title;
        public int X, Y, Width, Height, BufferX, BufferY, Fill, Flags;
        public short ShowWindow, ReservedSize;
        public IntPtr ReservedData, Input, Output, Error;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ProcessInfo {
        public IntPtr Process, Thread;
        public uint ProcessId, ThreadId;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct JobLimits {
        public long PerProcessTime, PerJobTime;
        public uint Flags;
        public UIntPtr MinimumWorkingSet, MaximumWorkingSet;
        public uint ActiveProcessLimit;
        public UIntPtr Affinity;
        public uint PriorityClass, SchedulingClass;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ExtendedJobLimits {
        public JobLimits Basic;
        public ulong ReadOperations, WriteOperations, OtherOperations, ReadBytes, WriteBytes, OtherBytes;
        public UIntPtr ProcessMemory, JobMemory, PeakProcessMemory, PeakJobMemory;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MemoryStatus {
        public uint Length, Load;
        public ulong TotalPhysical, AvailablePhysical, TotalCommit, AvailableCommit, TotalVirtual, AvailableVirtual, ExtendedVirtual;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr mode, uint flags, uint access, IntPtr security);
    [DllImport("user32.dll")]
    private static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool CreateProcess(string executable, StringBuilder command, IntPtr processSecurity, IntPtr threadSecurity,
        bool inheritHandles, uint flags, IntPtr environment, string directory, ref StartupInfo startup, out ProcessInfo process);
    [DllImport("kernel32.dll")]
    private static extern IntPtr GetStdHandle(int which);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetHandleInformation(IntPtr handle, uint mask, uint flags);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetExitCodeProcess(IntPtr process, out int exitCode);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreateJobObject(IntPtr security, string name);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetInformationJobObject(IntPtr job, int kind, ref ExtendedJobLimits limits, uint size);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint ResumeThread(IntPtr thread);
    [DllImport("kernel32.dll")]
    private static extern bool TerminateProcess(IntPtr process, uint code);
    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GlobalMemoryStatusEx(ref MemoryStatus status);

    public static int Run(string executable, string script, bool useRunnerDesktop, int slots) {
        // Other worktrees use these slots too. Windows releases the slot if
        // its launcher exits, including when the runner kills a timed-out check.
        int capacity = slots > 0 ? slots : Math.Min(3, Math.Max(1, Environment.ProcessorCount / 4));
        var waited = Stopwatch.StartNew();
        while (waited.Elapsed < TimeSpan.FromMinutes(1)) {
            var memory = new MemoryStatus { Length = (uint)Marshal.SizeOf(typeof(MemoryStatus)) };
            if (!GlobalMemoryStatusEx(ref memory))
                throw new Win32Exception(Marshal.GetLastWin32Error(), "GlobalMemoryStatusEx");
            for (int i = 0; i < capacity && memory.AvailablePhysical >= (ulong)(3 + i) * 1024 * 1024 * 1024; i++) {
                using (var slot = new Mutex(false, @"Local\jaal-browser-check-" + i)) {
                    bool acquired;
                    try { acquired = slot.WaitOne(0); }
                    catch (AbandonedMutexException) { acquired = true; }
                    if (!acquired) continue;
                    try { return useRunnerDesktop ? RunWithJob(executable, script, null) : RunOnDesktop(executable, script); }
                    finally { slot.ReleaseMutex(); }
                }
            }
            Thread.Sleep(1000);
        }
        Console.Error.WriteLine("No browser-check slot with enough available memory opened in one minute.");
        return 75;
    }

    private static int RunOnDesktop(string executable, string script) {
        string name = "jaal-check-" + Guid.NewGuid().ToString("N");
        IntPtr desktop = CreateDesktop(name, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero); // GENERIC_ALL
        if (desktop == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error(), "CreateDesktop");
        try {
            return RunWithJob(executable, script, name);
        } finally {
            CloseDesktop(desktop);
        }
    }

    private static int RunWithJob(string executable, string script, string desktop) {
        IntPtr job = CreateJobObject(IntPtr.Zero, null);
        if (job == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error(), "CreateJobObject");
        try {
            var limits = new ExtendedJobLimits { Basic = new JobLimits { Flags = 0x2000 } }; // KILL_ON_JOB_CLOSE
            const int JobObjectExtendedLimitInformation = 9;
            if (!SetInformationJobObject(job, JobObjectExtendedLimitInformation, ref limits, (uint)Marshal.SizeOf(typeof(ExtendedJobLimits))))
                throw new Win32Exception(Marshal.GetLastWin32Error(), "SetInformationJobObject");
            return RunInJob(executable, script, desktop, job);
        } finally {
            // Also covers a crash, a hung check, or subprocesses that outlive Bun.
            CloseHandle(job);
        }
    }

    private static int RunInJob(string executable, string script, string name, IntPtr job) {
        var startup = new StartupInfo {
            Size = Marshal.SizeOf(typeof(StartupInfo)),
            Desktop = name,
            Flags = 0x100, // STARTF_USESTDHANDLES
            Input = GetStdHandle(-10),
            Output = GetStdHandle(-11),
            Error = GetStdHandle(-12),
        };
        foreach (IntPtr handle in new[] { startup.Input, startup.Output, startup.Error }) {
            if (handle != IntPtr.Zero && handle != new IntPtr(-1) && !SetHandleInformation(handle, 1, 1))
                throw new Win32Exception(Marshal.GetLastWin32Error(), "SetHandleInformation");
        }
        var command = new StringBuilder("\"" + executable + "\" \"" + script + "\"");
        ProcessInfo child;
        const uint CreateNoWindow = 0x08000000;
        const uint CreateSuspended = 0x00000004;
        const uint BelowNormalPriority = 0x00004000;
        if (!CreateProcess(executable, command, IntPtr.Zero, IntPtr.Zero, true, CreateNoWindow | CreateSuspended | BelowNormalPriority, IntPtr.Zero, null, ref startup, out child))
            throw new Win32Exception(Marshal.GetLastWin32Error(), "CreateProcess");
        try {
            if (!AssignProcessToJobObject(job, child.Process)) {
                int error = Marshal.GetLastWin32Error();
                TerminateProcess(child.Process, 1);
                throw new Win32Exception(error, "AssignProcessToJobObject");
            }
            if (ResumeThread(child.Thread) == 0xffffffff)
                throw new Win32Exception(Marshal.GetLastWin32Error(), "ResumeThread");
            if (WaitForSingleObject(child.Process, 0xffffffff) != 0)
                throw new Win32Exception(Marshal.GetLastWin32Error(), "WaitForSingleObject");
            int code;
            if (!GetExitCodeProcess(child.Process, out code))
                throw new Win32Exception(Marshal.GetLastWin32Error(), "GetExitCodeProcess");
            return code;
        } finally {
            CloseHandle(child.Thread);
            CloseHandle(child.Process);
        }
    }
}
"@

if (($UseRunnerDesktop -or $Slots -gt 0) -and $env:GITHUB_ACTIONS -ne 'true') {
    throw '-UseRunnerDesktop and -Slots require a GitHub Actions runner.'
}
exit [JaalCheckDesktop]::Run($Executable, $Script, $UseRunnerDesktop.IsPresent, $Slots)
