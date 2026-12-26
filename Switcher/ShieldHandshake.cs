using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

// The host owns both manual-reset events. It may send Ready while we are still
// acquiring the lease. Only signal Applied after this process finished setup.
internal static class ShieldHandshake
{
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode, ExactSpelling = true)]
    static extern SafeWaitHandle OpenEventW(uint access, bool inherit, string name);

    [DllImport("kernel32", SetLastError = true, ExactSpelling = true)]
    static extern bool SetEvent(SafeWaitHandle handle);

    static SafeWaitHandle Open(string name, uint access)
    {
        var handle = OpenEventW(access, false, name);
        if (!handle.IsInvalid) return handle;
        int code = Marshal.GetLastWin32Error();
        handle.Dispose();
        throw new IOException($"无法打开 Studio 确认事件 ({code})");
    }

    internal static ManualResetEvent OpenReady(int pid) =>
        new(false) { SafeWaitHandle = Open(@"Local\SISR.GIH.Ready." + pid, 0x00100000) };

    internal static SafeWaitHandle OpenApplied(int pid) => Open(@"Local\SISR.GIH.Applied." + pid, 2);

    internal static void Confirm(SafeWaitHandle? applied)
    {
        if (applied != null && !SetEvent(applied)) throw new IOException("未能向 Studio 确认屏蔽就绪");
    }
}
