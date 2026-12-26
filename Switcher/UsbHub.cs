using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using Microsoft.Win32.SafeHandles;

internal static class UsbHub
{
    const uint IOCTL_USB_HUB_CYCLE_PORT = 0x00220444;
    const uint CM_DRP_ADDRESS = 29;
    static readonly Guid GUID_DEVINTERFACE_USB_HUB = new("f18a0e88-c30c-11d0-8815-00a0c906bed8");

    [DllImport("cfgmgr32", CharSet = CharSet.Unicode)]
    static extern int CM_Locate_DevNodeW(out int dev, string id, int flags);

    [DllImport("cfgmgr32")]
    static extern int CM_Get_Parent(out int parent, int dev, int flags);

    [DllImport("cfgmgr32", CharSet = CharSet.Unicode)]
    static extern int CM_Get_Device_IDW(int dev, StringBuilder buf, int len, int flags);

    [DllImport("cfgmgr32", CharSet = CharSet.Unicode)]
    static extern int CM_Get_DevNode_Registry_PropertyW(int dev, uint prop, out uint regType, byte[] buf, ref uint len, int flags);

    [DllImport("cfgmgr32", CharSet = CharSet.Unicode)]
    static extern int CM_Get_Device_Interface_ListW(ref Guid iface, string? deviceId, char[] buf, int len, int flags);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern SafeFileHandle CreateFileW(string name, uint access, uint share, nint sec, uint disp, uint flags, nint template);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool DeviceIoControl(SafeFileHandle h, uint code, byte[] inBuf, uint inLen, byte[] outBuf, uint outLen, out uint bytes, nint ov);

    static uint ParseLocationPort(string location)
    {
        var matches = Regex.Matches(location ?? "", @"#USB\((\d+)\)", RegexOptions.IgnoreCase);
        if (matches.Count > 0 && uint.TryParse(matches[^1].Groups[1].Value, out uint p) && p > 0)
            return p;
        return 0;
    }

    internal static void CyclePort(string targetUsbId, string location, Action<string>? log = null)
    {
        if (CM_Locate_DevNodeW(out int dev, targetUsbId, 0) != 0)
            throw new IOException($"UsbHub.CyclePort: 无法定位设备 {targetUsbId}");

        int usbDev = dev;
        if (targetUsbId.Contains("&MI_", StringComparison.OrdinalIgnoreCase))
        {
            if (CM_Get_Parent(out int parent, dev, 0) != 0)
                throw new IOException($"UsbHub.CyclePort: 无法定位复合父设备 {targetUsbId}");
            usbDev = parent;
        }

        if (CM_Get_Parent(out int hubDev, usbDev, 0) != 0)
            throw new IOException($"UsbHub.CyclePort: 无法定位父 USB Hub ({targetUsbId})");

        var hubIdBuf = new StringBuilder(512);
        if (CM_Get_Device_IDW(hubDev, hubIdBuf, hubIdBuf.Capacity, 0) != 0)
            throw new IOException("UsbHub.CyclePort: 无法读取 USB Hub 设备 ID");
        string hubId = hubIdBuf.ToString();

        uint portIndex = 0;
        var addrBuf = new byte[4];
        uint addrLen = 4;
        if (CM_Get_DevNode_Registry_PropertyW(usbDev, CM_DRP_ADDRESS, out _, addrBuf, ref addrLen, 0) == 0 && addrLen == 4)
            portIndex = BitConverter.ToUInt32(addrBuf, 0);
        if (portIndex == 0)
            portIndex = ParseLocationPort(location);
        if (portIndex == 0)
            throw new IOException($"UsbHub.CyclePort: 无法解析 USB 端口号 (location={location})");

        Guid hubGuid = GUID_DEVINTERFACE_USB_HUB;
        var pathsBuf = new char[4096];
        if (CM_Get_Device_Interface_ListW(ref hubGuid, hubId, pathsBuf, pathsBuf.Length, 0) != 0)
            throw new IOException($"UsbHub.CyclePort: 无法枚举 USB Hub 接口 ({hubId})");
        var paths = new string(pathsBuf).Split('\0', StringSplitOptions.RemoveEmptyEntries);
        if (paths.Length == 0)
            throw new IOException($"UsbHub.CyclePort: 未找到 USB Hub 接口 ({hubId})");

        string hubPath = paths[0];
        log?.Invoke($"UsbHub.CyclePort(hub={hubId}, port={portIndex})");
        using var hHub = CreateFileW(hubPath, 0xC0000000u, 3u, 0, 3u, 0u, 0);
        if (hHub.IsInvalid)
            throw new Win32Exception(Marshal.GetLastWin32Error(), $"UsbHub.CyclePort: 无法打开 {hubPath}");

        var buf = new byte[8];
        BitConverter.TryWriteBytes(buf.AsSpan(0, 4), portIndex);
        if (!DeviceIoControl(hHub, IOCTL_USB_HUB_CYCLE_PORT, buf, 8, buf, 8, out _, 0))
            throw new Win32Exception(Marshal.GetLastWin32Error(), $"UsbHub.CyclePort(hub={hubId}, port={portIndex}) IOCTL 失败");
    }
}
