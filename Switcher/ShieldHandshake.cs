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

    static SafeWaitHandle? TryOpenRelay(int pid, string stage)
    {
        var handle = OpenEventW(2, false, $@"Local\SISR.GIH.{stage}.{pid}");
        if (!handle.IsInvalid) return handle;
        handle.Dispose();
        return null;
    }

    // Only acknowledge an exact collection of our own USB/IP pad, never a
    // same-model physical pad, a game-facing pad, a keyboard or a mouse.
    internal static bool IsRelay(Node hid, IReadOnlyDictionary<string, Node> inventory)
    {
        if (hid.Kind != "Game" || !hid.Id.StartsWith(@"HID\VID_", StringComparison.Ordinal)) return false;
        var parts = hid.Id.Split('\\');
        if (parts.Length != 3 || parts[2].Length == 0 || parts[1].Length < 17 ||
            (parts[1].Length > 17 && parts[1][17] != '&')) return false;
        var product = parts[1][..17];
        var serial = product switch
        {
            "VID_054C&PID_09CC" => "1111C1EA054CD4A1",
            "VID_054C&PID_0CE6" or "VID_054C&PID_0DF2" or "VID_045E&PID_028E" or
            "VID_057E&PID_2009" or "VID_057E&PID_2069" => "C1EA054CD4A1",
            _ => null
        };
        if (serial == null) return false;
        var usb = $@"USB\{product}\{serial}";
        bool found = false;
        var node = hid;
        for (int i = 0; i < 12 && inventory.TryGetValue(node.Parent, out var parent); i++)
        {
            if (parent.Id == usb) found = true;
            if (parent.Id.StartsWith(@"ROOT\USBIP_WIN2\", StringComparison.Ordinal) ||
                (parent.Id.StartsWith(@"ROOT\USB\", StringComparison.Ordinal) &&
                 parent.Hardware.Split('\0').Any(h => h is @"ROOT\USBIP_WIN2\UDE" or @"USBIP_WIN2\UDE")))
                return found;
            node = parent;
        }
        return false;
    }

    internal static void ConfirmRelay(int pid, Func<bool> stopped, Func<Dictionary<string,Node>> scan,
        Action<string> applyAndVerify)
    {
        using var request = TryOpenRelay(pid, "RelayPending");
        if (request == null || stopped()) return;
        var inventory = scan();
        var peers = inventory.Values.Where(h => IsRelay(h, inventory)).Take(2).ToArray();
        if (peers.Length != 1) return;
        string id = peers[0].Id;
        using var ack = TryOpenRelay(pid, "Relay-" + id.Replace('\\', '#'));
        if (ack == null || stopped()) return;
        applyAndVerify(id);
        if (!stopped()) Confirm(ack);
    }

    internal static void Confirm(SafeWaitHandle? applied)
    {
        if (applied != null && !SetEvent(applied)) throw new IOException("未能向 Studio 确认屏蔽就绪");
    }
}
