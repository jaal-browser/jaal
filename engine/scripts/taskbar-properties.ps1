param([long]$Hwnd)
$ErrorActionPreference = 'Stop'
Add-Type @"
using System;
using System.Runtime.InteropServices;

public static class TaskbarProperties {
    [StructLayout(LayoutKind.Sequential)]
    private struct Key {
        public Guid Format;
        public uint Id;
    }

    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPropertyStore {
        void GetCount(out uint count);
        void GetAt(uint index, out Key key);
        void GetValue(ref Key key, IntPtr value);
    }

    [DllImport("shell32.dll")]
    private static extern int SHGetPropertyStoreForWindow(
        IntPtr window, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out IPropertyStore store);
    [DllImport("propsys.dll")]
    private static extern int PropVariantToStringAlloc(IntPtr value, out IntPtr text);
    [DllImport("ole32.dll")]
    private static extern int PropVariantClear(IntPtr value);

    public static string[] Read(IntPtr window) {
        Guid iid = typeof(IPropertyStore).GUID;
        IPropertyStore store;
        Marshal.ThrowExceptionForHR(SHGetPropertyStoreForWindow(window, ref iid, out store));
        try {
            uint[] ids = { 5, 2, 4, 3 };
            string[] strings = new string[ids.Length];
            for (int index = 0; index < ids.Length; index++) {
                Key key = new Key { Format = new Guid("9f4c2855-9f79-4b39-a8d0-e1d42de1d5f3"), Id = ids[index] };
                // PROPVARIANT is 24 bytes on x64 and 16 on x86.
                byte[] zero = new byte[IntPtr.Size == 8 ? 24 : 16];
                IntPtr value = Marshal.AllocCoTaskMem(zero.Length);
                Marshal.Copy(zero, 0, value, zero.Length);
                try {
                    store.GetValue(ref key, value);
                    IntPtr text;
                    Marshal.ThrowExceptionForHR(PropVariantToStringAlloc(value, out text));
                    try { strings[index] = Marshal.PtrToStringUni(text); }
                    finally { Marshal.FreeCoTaskMem(text); }
                } finally {
                    PropVariantClear(value);
                    Marshal.FreeCoTaskMem(value);
                }
            }
            return strings;
        } finally {
            Marshal.ReleaseComObject(store);
        }
    }
}
"@
ConvertTo-Json -Compress -InputObject ([TaskbarProperties]::Read([IntPtr]$Hwnd))
