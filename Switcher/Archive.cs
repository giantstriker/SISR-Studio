using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;
using Microsoft.Win32;

sealed class KnownUsbTarget
{
    [JsonPropertyName("usb_id")] public string UsbId { get; set; } = "";
    [JsonPropertyName("hid_id")] public string HidId { get; set; } = "";
    [JsonPropertyName("kind")] public string Kind { get; set; } = "HidUsb";
}

sealed class KnownDeviceEntry
{
    [JsonPropertyName("machine")] public string Machine { get; set; } = "";
    [JsonPropertyName("vid")] public string Vid { get; set; } = "";
    [JsonPropertyName("pid")] public string Pid { get; set; } = "";
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("serial")] public string Serial { get; set; } = "";
    [JsonPropertyName("usb_targets")] public List<KnownUsbTarget> UsbTargets { get; set; } = [];
    [JsonPropertyName("hid_instances")] public List<string> HidInstances { get; set; } = [];
}

sealed class KnownDevicesFile
{
    [JsonPropertyName("version")] public int Version { get; set; } = 1;
    [JsonPropertyName("devices")] public List<KnownDeviceEntry> Devices { get; set; } = [];
}

[JsonSourceGenerationOptions(WriteIndented = true)]
[JsonSerializable(typeof(KnownDevicesFile))]
internal partial class ArchiveJsonContext : JsonSerializerContext
{
}

static class Archive
{
    static readonly string[] VirtualSerials = { "1111C1EA054CD4A1", "020BF619A50", "A5FA9CCF920", "A5FE9CCF920", "E5570", "E55E0", "2&540A18D" };

    static bool IsVirtualInstance(string id)
    {
        if (string.IsNullOrWhiteSpace(id)) return true;
        if (Physical.IsVirtualText(id)) return true;
        string up = id.ToUpperInvariant();
        foreach (var v in VirtualSerials)
            if (up.Contains(v, StringComparison.Ordinal)) return true;
        return false;
    }

    internal static KnownDevicesFile LoadAll(string path)
    {
        try
        {
            if (File.Exists(path))
            {
                var data = JsonSerializer.Deserialize(File.ReadAllText(path), ArchiveJsonContext.Default.KnownDevicesFile);
                if (data != null) return data;
            }
        }
        catch { }
        return new KnownDevicesFile();
    }

    static bool IsPhysicalInstance(string id) =>
        !IsVirtualInstance(id) && Physical.IsPhysicalUsbAncestryPhantom(id);

    internal static (List<KnownUsbTarget> UsbTargets, List<string> HidInstances) LoadForThisMachine(string path)
    {
        var file = LoadAll(path);
        var usbs = new List<KnownUsbTarget>();
        var hids = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var seenUsb = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        string machine = Environment.MachineName;
        bool dirty = false;

        foreach (var d in file.Devices)
        {
            if (!string.Equals(d.Machine, machine, StringComparison.OrdinalIgnoreCase)) continue;
            int beforeUsb = d.UsbTargets.Count;
            d.UsbTargets = d.UsbTargets.Where(u => IsPhysicalInstance(u.UsbId)).ToList();
            if (d.UsbTargets.Count != beforeUsb) dirty = true;
            int beforeHid = d.HidInstances.Count;
            d.HidInstances = d.HidInstances.Where(IsPhysicalInstance).ToList();
            if (d.HidInstances.Count != beforeHid) dirty = true;

            foreach (var u in d.UsbTargets)
            {
                if (seenUsb.Add(u.UsbId))
                    usbs.Add(u);
            }
            foreach (var h in d.HidInstances)
            {
                hids.Add(h);
            }
        }
        if (dirty)
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(path)!);
                File.WriteAllText(path, JsonSerializer.Serialize(file, ArchiveJsonContext.Default.KnownDevicesFile));
            }
            catch { }
        }
        return (usbs, hids.ToList());
    }

    static string FriendlyName(string vid, string pid, string service) => (vid, pid) switch
    {
        ("054C", "09CC") => "DualShock 4 (PS4)",
        ("054C", "05C4") => "DualShock 4 v1 (PS4)",
        ("054C", "0CE6") => "DualSense (PS5)",
        ("057E", "2009") => "Nintendo Switch Pro",
        _ => service is "XUSB22" or "XBOXGIP" ? $"Xbox Controller ({vid}:{pid})" : $"USB Gamepad ({vid}:{pid})"
    };

    internal static void Record(string path, Target t, Action<string>? log = null)
    {
        try
        {
            var m = Regex.Match(t.Id, @"USB\\VID_([0-9A-F]{4})&PID_([0-9A-F]{4})(&MI_[0-9A-F]{2})?\\", RegexOptions.IgnoreCase);
            if (!m.Success) return;
            string vid = m.Groups[1].Value.ToUpperInvariant();
            string pid = m.Groups[2].Value.ToUpperInvariant();
            string mi = m.Groups[3].Success ? m.Groups[3].Value.ToUpperInvariant() : "";
            string machine = Environment.MachineName;

            var file = LoadAll(path);
            var entry = file.Devices.FirstOrDefault(d =>
                string.Equals(d.Machine, machine, StringComparison.OrdinalIgnoreCase) &&
                string.Equals(d.Vid, vid, StringComparison.OrdinalIgnoreCase) &&
                string.Equals(d.Pid, pid, StringComparison.OrdinalIgnoreCase));
            if (entry == null)
            {
                entry = new KnownDeviceEntry
                {
                    Machine = machine,
                    Vid = vid,
                    Pid = pid,
                    Name = FriendlyName(vid, pid, t.NativeService),
                };
                file.Devices.Add(entry);
            }

            void AddUsb(string usbId, string hidId, string kind)
            {
                if (!IsPhysicalInstance(usbId)) return;
                if (!entry.UsbTargets.Any(x => x.UsbId.Equals(usbId, StringComparison.OrdinalIgnoreCase)))
                    entry.UsbTargets.Add(new KnownUsbTarget { UsbId = usbId, HidId = hidId, Kind = kind });
            }
            void AddHid(string hidId)
            {
                if (!IsPhysicalInstance(hidId)) return;
                if (!entry.HidInstances.Any(x => x.Equals(hidId, StringComparison.OrdinalIgnoreCase)))
                    entry.HidInstances.Add(hidId);
            }

            AddUsb(t.Id, t.Hid, t.NativeService);
            if (t.Hid.StartsWith(@"HID\", StringComparison.OrdinalIgnoreCase))
                AddHid(t.Hid);

            // Auto-harvest historical USB ports for the same VID:PID (matching MI layout)
            string usbKeyName = $@"SYSTEM\CurrentControlSet\Enum\USB\VID_{vid}&PID_{pid}{mi}";
            using (var usbKey = Registry.LocalMachine.OpenSubKey(usbKeyName))
            {
                if (usbKey != null)
                {
                    foreach (var inst in usbKey.GetSubKeyNames())
                    {
                        string fullId = $@"USB\VID_{vid}&PID_{pid}{mi}\{inst}".ToUpperInvariant();
                        if (IsVirtualInstance(fullId)) continue;
                        using var sub = usbKey.OpenSubKey(inst);
                        string svc = (sub?.GetValue("Service") as string ?? "").ToUpperInvariant();
                        if (svc is "HIDUSB" or "XUSB22" or "XBOXGIP" or "WINUSB")
                            AddUsb(fullId, fullId, t.NativeService);
                    }
                }
            }

            // Auto-harvest historical HID gamepad instances for the same VID:PID
            using (var hidRoot = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Enum\HID"))
            {
                if (hidRoot != null)
                {
                    string prefix = $"VID_{vid}&PID_{pid}";
                    foreach (var devKeyName in hidRoot.GetSubKeyNames())
                    {
                        if (!devKeyName.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) continue;
                        using var devKey = hidRoot.OpenSubKey(devKeyName);
                        if (devKey == null) continue;
                        foreach (var inst in devKey.GetSubKeyNames())
                        {
                            using var sub = devKey.OpenSubKey(inst);
                            string svc = (sub?.GetValue("Service") as string ?? "").ToUpperInvariant();
                            if (svc is "KBDHID" or "MOUHID") continue;
                            string hw = sub?.GetValue("HardwareID") is string[] arr ? string.Join(";", arr).ToUpperInvariant() : "";
                            if (hw.Contains("UP:0001_U:0006") || hw.Contains("UP:0001_U:0002")) continue;
                            if (hw.Contains("UP:0001_U:0005") || hw.Contains("UP:0001_U:0004") || hw.Contains("SYSTEM_GAME"))
                            {
                                string fullHid = $@"HID\{devKeyName}\{inst}".ToUpperInvariant();
                                AddHid(fullHid);
                            }
                        }
                    }
                }
            }

            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            File.WriteAllText(path, JsonSerializer.Serialize(file, ArchiveJsonContext.Default.KnownDevicesFile));
            log?.Invoke($"archive updated: {vid}:{pid} usbTargets={entry.UsbTargets.Count} hidInstances={entry.HidInstances.Count}");
        }
        catch (Exception e)
        {
            log?.Invoke($"archive record skipped: {e.Message}");
        }
    }
}
