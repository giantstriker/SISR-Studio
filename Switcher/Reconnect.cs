using System.Text.RegularExpressions;

static partial class Ds4
{
    internal static string? RecentTake(IEnumerable<string> lines, DateTimeOffset now, bool automatic)
    {
        string? record = null;
        foreach (string line in lines)
        {
            if (line.Contains("take PID=") && line.Contains(" device=")) record = line;
            if (automatic && line.Contains("Reconnect automatic=")) record = null;
        }
        if (record == null || !DateTimeOffset.TryParse(record.Split(' ')[0], out var stamp)
            || stamp > now || now - stamp > TimeSpan.FromHours(2)) return null;
        return record;
    }

    internal static bool ReportOk(byte[] bytes, int n) =>
        n > 0 && n <= bytes.Length && ((bytes[0] == 0x30 && n >= 49) || (bytes[0] == 0x3f && n >= 12));

    static bool ConfirmInput(Target t)
    {
        // Switch Pro may enumerate with a valid HID interface but no reports.
        if (!t.Id.StartsWith(@"USB\VID_057E&PID_2009\", StringComparison.OrdinalIgnoreCase)) return true;
        var devices = Devices.Inventory();
        if (!devices.TryGetValue(t.Hid.ToUpperInvariant(), out var node) ||
            Devices.Inspect(node, devices).Path is not string path) return false;
        using var stream = new FileStream(path, FileMode.Open, FileAccess.Read,
            FileShare.ReadWrite, 1, FileOptions.Asynchronous);
        using var timeout = new CancellationTokenSource(3000);
        var buf = new byte[64];
        while (!timeout.IsCancellationRequested)
        {
            int n = stream.ReadAsync(buf.AsMemory(), timeout.Token).AsTask().GetAwaiter().GetResult();
            if (n == 0) break;
            if (ReportOk(buf, n)) return true;
        }
        return false;
    }

    internal static bool CanRecover(string logPath)
    {
        try {
            return File.Exists(logPath) && RecentTake(File.ReadLines(logPath), DateTimeOffset.Now, true) != null &&
                FailedPort(logPath, out _) != null && !TryDetect(out _, out int count, out _, out _) && count == 0;
        } catch { return false; }
    }

    // A descriptor failure has no usable VID/PID. Never reset a random unknown
    // device: require a recent physical takeover and matching Windows port history.
    static string? FailedPort(string logPath, out string expected)
    {
        expected = "";
        if (!File.Exists(logPath)) return null;
        var line = RecentTake(File.ReadLines(logPath), DateTimeOffset.Now, false);
        if (line == null) return null;
        var match = Regex.Match(line, @" device=(USB\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4}\\[^ ]+) location=(\S+)");
        string id = match.Groups[1].Value, path = match.Groups[2].Value;
        if (!match.Success || !Physical.IsSupportedHidUsb(id) || Physical.HasVirtualSerial(id)
            || IsPresent(id) || CM_Locate_DevNodeW(out int old, id, Phantom) != 0) return null;
        var locations = new Guid("a45c254e-df1c-4efd-8020-67d146a850e0");
        if (!Property(old, locations, 37).Split('\0').Contains(path, StringComparer.OrdinalIgnoreCase)) return null;
        var candidates = new List<string>();
        foreach (var node in Devices.Inventory().Values)
        {
            if (!node.Id.StartsWith(@"USB\VID_0000&PID_0002\", StringComparison.OrdinalIgnoreCase)
                || CM_Locate_DevNodeW(out int dev, node.Id, 0) != 0
                || CM_Get_DevNode_Status(out _, out uint problem, dev, 0) != 0 || problem != 43
                || CM_Locate_DevNodeW(out int hub, node.Parent, 0) != 0) continue;
            byte[] address = new byte[4];
            uint len = 4;
            if (CM_Get_DevNode_Registry_PropertyW(dev, 29, out _, address, ref len, 0) != 0 || len != 4) continue;
            uint port = BitConverter.ToUInt32(address);
            if (port == 0 || !Property(hub, locations, 37).Split('\0').Any(p =>
                string.Equals(p + $"#USB({port})", path, StringComparison.OrdinalIgnoreCase))) continue;
            candidates.Add(node.Id);
        }
        expected = id;
        return candidates.Count == 1 ? candidates[0] : null;
    }

    [System.Runtime.InteropServices.DllImport("cfgmgr32")]
    static extern int CM_Reenumerate_DevNode(int dev, int flags);

    // Only discard the failed descriptor node. Never uninstall a driver,
    // remove the controller's real identity or restart the whole USB hub.
    static bool RescanFailed(string logPath, string expected, Action<string> log)
    {
        if (FailedPort(logPath, out var current) is not string broken || current != expected ||
            !Devices.Inventory().TryGetValue(broken, out var node) ||
            CM_Locate_DevNodeW(out int parent, node.Parent, 0) != 0) return false;
        var info = new System.Diagnostics.ProcessStartInfo(
            Path.Combine(Environment.SystemDirectory,"pnputil.exe")) {
            UseShellExecute = false, CreateNoWindow = true
        };
        info.ArgumentList.Add("/remove-device");
        info.ArgumentList.Add(broken);
        using var p = System.Diagnostics.Process.Start(info);
        if (p == null || !p.WaitForExit(8000) || p.ExitCode != 0) return false;
        int rc = CM_Reenumerate_DevNode(parent, 0);
        log($"Removed failed descriptor and rescanned parent: {rc}");
        return rc == 0;
    }

    internal static bool Reconnect(string logPath, Action<string> log, bool automatic)
    {
        if (automatic && !CanRecover(logPath)) return false;
        var live = TryDetect(out var state, out int count, out _, out _);
        string id, expected;
        if (live && !automatic && !state.Win && !state.Target.Id.Contains("&MI_"))
        {
            id = expected = state.Target.Id;
        }
        else if (count == 0 && FailedPort(logPath, out expected) is string failed)
        {
            id = failed;
            if (FailedPort(logPath, out var again) != id || again != expected) return false;
        }
        else return false;
        if (live && (!TryDetect(out var fresh, out _, out _, out _, state.Target) || fresh.Win)) return false;
        log($"Reconnect automatic={automatic} target={expected} current={id}");
        if (id != expected && !RescanFailed(logPath, expected, log)) return false;
        if (id == expected) {
            UsbHub.CyclePort(id, "", log);
        }
        int stable = 0;
        for (int i=0; i<80; i++)
        {
            Thread.Sleep(250);
            if (TryDetect(out var back, out _, out _, out _) && !back.Win &&
                string.Equals(back.Target.Id, expected, StringComparison.OrdinalIgnoreCase) &&
                back.Target.Hid.Length != 0)
            {
                if (++stable >= 3) {
                    try {
                        if (!ConfirmInput(back.Target)) return false;
                    } catch (Exception ex) { log("Reconnect report: " + ex.Message); return false; }
                    log("Reconnect: native device verified");
                    return true;
                }
            }
            else stable = 0;
        }
        log("Reconnect: native device not verified");
        return false;
    }
}
