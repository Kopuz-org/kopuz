param(
    [Parameter(Mandatory = $true)][string]$ShortcutPath,
    [Parameter(Mandatory = $true)][string]$Aumid
)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

[StructLayout(LayoutKind.Sequential, Pack = 4)]
public struct KopuzPropertyKey {
    public Guid fmtid;
    public uint pid;
}

[StructLayout(LayoutKind.Explicit)]
public struct KopuzPropVariant {
    [FieldOffset(0)] public ushort vt;
    [FieldOffset(8)] public IntPtr pwszVal;
}

[ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IKopuzPropertyStore {
    int GetCount(out uint cProps);
    int GetAt(uint iProp, out KopuzPropertyKey pkey);
    int GetValue(ref KopuzPropertyKey key, out KopuzPropVariant pv);
    int SetValue(ref KopuzPropertyKey key, ref KopuzPropVariant pv);
    int Commit();
}

public static class KopuzShortcutAumid {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    static extern int SHGetPropertyStoreFromParsingName(string pszPath, IntPtr pbc, int flags, ref Guid riid, out IKopuzPropertyStore ppv);

    [DllImport("ole32.dll")]
    static extern int PropVariantClear(ref KopuzPropVariant pvar);

    public static void Set(string path, string aumid) {
        var iid = new Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99");
        IKopuzPropertyStore store;
        var hr = SHGetPropertyStoreFromParsingName(path, IntPtr.Zero, 2, ref iid, out store);
        if (hr != 0) Marshal.ThrowExceptionForHR(hr);
        var key = new KopuzPropertyKey { fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 };
        var pv = new KopuzPropVariant { vt = 31, pwszVal = Marshal.StringToCoTaskMemUni(aumid) };
        try {
            hr = store.SetValue(ref key, ref pv);
            if (hr != 0) Marshal.ThrowExceptionForHR(hr);
            hr = store.Commit();
            if (hr != 0) Marshal.ThrowExceptionForHR(hr);
        } finally {
            PropVariantClear(ref pv);
            Marshal.ReleaseComObject(store);
        }
    }
}
"@

[KopuzShortcutAumid]::Set($ShortcutPath, $Aumid)
