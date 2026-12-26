using System.Runtime.InteropServices;
using System.Text;

static class Physical
{
    [DllImport("cfgmgr32", CharSet = CharSet.Unicode)] static extern int CM_Locate_DevNodeW(out uint node, string instance, uint flags);
    [DllImport("cfgmgr32")] static extern int CM_Get_Parent(out uint parent, uint node, uint flags);
    [DllImport("cfgmgr32", CharSet = CharSet.Unicode)] static extern int CM_Get_Device_IDW(uint node, StringBuilder buffer, int size, uint flags);
    [DllImport("cfgmgr32", CharSet = CharSet.Unicode)] static extern int CM_Get_DevNode_Registry_PropertyW(uint node, int prop, out uint regType, byte[] data, ref int len, int flags);
    static readonly string[] VirtualTags = { "USBIP_WIN2", "USBIP", "VIIPER", "VIGEM", "VIRTUAL", "VHCI", "VJOY" };
    internal static bool IsVirtualText(string? s)
    {
        if (string.IsNullOrEmpty(s)) return false;
        string up = s.ToUpperInvariant();
        if (up.StartsWith(@"ROOT\USB\", StringComparison.Ordinal) || up.StartsWith(@"ROOT\", StringComparison.Ordinal) || up.StartsWith(@"SWD\", StringComparison.Ordinal))
            return true;
        foreach (var tag in VirtualTags)
            if (up.Contains(tag, StringComparison.Ordinal)) return true;
        return false;
    }
    static string ReadRegProp(uint node, int prop)
    {
        var buf = new byte[4096];
        int len = buf.Length;
        return CM_Get_DevNode_Registry_PropertyW(node, prop, out _, buf, ref len, 0) == 0 && len > 0
            ? Encoding.Unicode.GetString(buf, 0, len).TrimEnd('\0')
            : "";
    }
    internal static bool IsVirtualDevNode(uint node, string? knownId = null)
    {
        string id = knownId ?? Id(node);
        if (IsVirtualText(id)) return true;
        if (IsVirtualText(ReadRegProp(node, 2))) return true; // CM_DRP_HARDWAREID
        if (IsVirtualText(ReadRegProp(node, 3))) return true; // CM_DRP_COMPATIBLEIDS
        if (IsVirtualText(ReadRegProp(node, 5))) return true; // CM_DRP_SERVICE
        return false;
    }
    static readonly string[] VirtualSerialMarkers = { "1111C1EA054CD4A1", "020BF619A50", "A5FA9CCF920", "A5FE9CCF920", "E5570", "E55E0", "2&540A18D" };
    internal static bool HasVirtualSerial(string? s)
    {
        if (string.IsNullOrEmpty(s)) return false;
        string up = s.ToUpperInvariant();
        foreach (var m in VirtualSerialMarkers)
            if (up.Contains(m, StringComparison.Ordinal)) return true;
        return false;
    }
    internal static bool IsPhysicalHostBus(string? bus) =>
        !string.IsNullOrEmpty(bus) &&
        !IsVirtualText(bus) &&
        (bus.StartsWith(@"PCI\", StringComparison.OrdinalIgnoreCase) ||
         bus.StartsWith(@"ACPI\", StringComparison.OrdinalIgnoreCase));
    internal static bool IsPhysicalUsbAncestryPhantom(string instanceId)
    {
        if (string.IsNullOrWhiteSpace(instanceId)) return false;
        const uint CM_LOCATE_DEVNODE_PHANTOM = 1;
        if (CM_Locate_DevNodeW(out uint current, instanceId, CM_LOCATE_DEVNODE_PHANTOM) != 0)
            return false;
        bool sawUsbVid = false;
        for (int depth = 0; depth < 24; depth++)
        {
            string id;
            try { id = Id(current); } catch { return false; }
            string up = id.ToUpperInvariant();
            if (IsVirtualDevNode(current, up)) return false;
            foreach (var m in VirtualSerialMarkers)
                if (up.Contains(m, StringComparison.Ordinal)) return false;
            if (up.StartsWith(@"USB\VID_", StringComparison.Ordinal))
                sawUsbVid = true;
            if (up.StartsWith(@"PCI\", StringComparison.Ordinal) || up.StartsWith(@"ACPI\", StringComparison.Ordinal))
                return sawUsbVid;
            if (CM_Get_Parent(out uint parent, current, 0) != 0 || parent == 0 || parent == current)
                return false;
            current = parent;
        }
        return false;
    }
    static readonly string[] SupportedHidUsbPrefixes =
    {
        @"USB\VID_054C&PID_09CC\",
        @"USB\VID_054C&PID_09CC&MI_",
        @"USB\VID_054C&PID_05C4\",
        @"USB\VID_054C&PID_05C4&MI_",
        @"USB\VID_057E&PID_2009\",
    };
    internal static bool IsAnyUsbVidPid(string usb) =>
        System.Text.RegularExpressions.Regex.IsMatch(usb ?? "", @"\AUSB\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4}(?:&MI_[0-9A-F]{2})?\\", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
    internal static bool IsSupportedHidUsb(string usb) =>
        SupportedHidUsbPrefixes.Any(p => usb.StartsWith(p, StringComparison.OrdinalIgnoreCase));
    internal static bool IsSupportedUsb(string usb) => IsAnyUsbVidPid(usb);
    internal static bool IsSupportedHid(string hid) =>
        System.Text.RegularExpressions.Regex.IsMatch(hid ?? "", @"\AHID\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4}(?:&MI_[0-9A-F]{2})?\\", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
    internal static bool IsAnyPhysicalHidChild(string hid) =>
        !IsVirtualText(hid) && !HasVirtualSerial(hid) &&
        System.Text.RegularExpressions.Regex.IsMatch(hid ?? "", @"\AHID\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4}(?:&(MI|IG)_[0-9A-F]{2})?\\", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
    internal static bool Matches(string usb, string root, string bus) =>
        IsAnyUsbVidPid(usb) &&
        root.StartsWith(@"USB\ROOT_HUB", StringComparison.OrdinalIgnoreCase) &&
        IsPhysicalHostBus(bus);
    static string Id(uint node)
    {
        var name = new StringBuilder(512);
        if (CM_Get_Device_IDW(node, name, name.Capacity, 0) != 0) throw new IOException("读取设备拓扑失败");
        return name.ToString();
    }
    internal static void Require(string path)
    {
        var parts = path.Split('#');
        if (parts.Length != 4 || CM_Locate_DevNodeW(out var current, @"HID\" + parts[1] + @"\" + parts[2], 0) != 0 ||
            CM_Get_Parent(out var parent, current, 0) != 0) throw new IOException("无法识别物理手柄");
        var usb = Id(parent);
        if (IsVirtualDevNode(current) || IsVirtualDevNode(parent, usb))
            throw new IOException("拒绝虚拟 USB/IP 设备。");
        for (int i = 0; i < 10; i++)
        {
            if (CM_Get_Parent(out var next, parent, 0) != 0) break;
            var root = Id(next);
            if (IsVirtualDevNode(next, root))
                throw new IOException("拒绝虚拟 USB/IP 设备。");
            if (root.StartsWith(@"USB\ROOT_HUB", StringComparison.OrdinalIgnoreCase))
            {
                if (CM_Get_Parent(out var pci, next, 0) == 0 && !IsVirtualDevNode(pci) && Matches(usb, root, Id(pci))) return;
                break;
            }
            if (!root.StartsWith(@"USB\", StringComparison.OrdinalIgnoreCase)) break;
            parent = next;
        }
        throw new IOException("无法确认 PCI USB 实体连接，拒绝激活租约。");
    }
}
