using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

internal sealed class HidHideDriver : ICloakDriver
{
    const uint DeviceType = 32769;
    static uint Ctl(uint op) => (DeviceType << 16) | (1u << 14) | (op << 2);

    const uint OpGetWhitelist = 2048;
    const uint OpSetWhitelist = 2049;
    const uint OpGetBlacklist = 2050;
    const uint OpSetBlacklist = 2051;
    const uint OpGetActive = 2052;
    const uint OpSetActive = 2053;
    const uint OpGetInverse = 2054;
    const uint OpSetInverse = 2055;

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern SafeFileHandle CreateFileW(string name, uint access, uint share, nint sec, uint disp, uint flags, nint template);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool DeviceIoControl(SafeFileHandle h, uint code, byte[]? inBuf, uint inLen, byte[]? outBuf, uint outLen, out uint bytes, nint ov);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern uint QueryDosDeviceW(string deviceName, char[] targetPath, uint maxChars);

    readonly SafeFileHandle _handle = OpenDriver();
    public Cloak Read() => new(GetFlag(_handle, OpGetActive), GetFlag(_handle, OpGetInverse),
        GetList(_handle, OpGetBlacklist), GetList(_handle, OpGetWhitelist));
    public void Active(bool value) => SetFlag(_handle, OpSetActive, value);
    public void Inverse(bool value) => SetFlag(_handle, OpSetInverse, value);
    public void Block(string[] values) => SetList(_handle, OpSetBlacklist, values);
    public void Allow(string[] values) => SetList(_handle, OpSetWhitelist, values);
    public void Dispose() => _handle.Dispose();

    static SafeFileHandle OpenDriver()
    {
        var h = CreateFileW(@"\\.\HidHide", 0x80000000u, 7u, 0, 3u, 0u, 0);
        if (h.IsInvalid) throw new Win32Exception(Marshal.GetLastWin32Error(), "无法打开 \\\\.\\HidHide");
        return h;
    }

    static uint Ioctl(SafeFileHandle h, uint op, byte[]? input, byte[]? output)
    {
        if (!DeviceIoControl(h, Ctl(op), input, (uint)(input?.Length ?? 0), output, (uint)(output?.Length ?? 0), out uint got, 0))
            throw new Win32Exception(Marshal.GetLastWin32Error(), $"HidHide IOCTL {op} 失败");
        return got;
    }

    static bool GetFlag(SafeFileHandle h, uint op)
    {
        var buf = new byte[1];
        if (Ioctl(h, op, null, buf) != 1) throw new IOException("HidHide 标志读取失败");
        return buf[0] != 0;
    }

    static void SetFlag(SafeFileHandle h, uint op, bool value) =>
        Ioctl(h, op, [value ? (byte)1 : (byte)0], null);

    static string[] GetList(SafeFileHandle h, uint op)
    {
        uint needed = Ioctl(h, op, null, null);
        if (needed == 0) return [];
        if ((needed & 1) != 0 || needed > 16 * 1024 * 1024)
            throw new IOException("HidHide 列表长度无效");
        var buf = new byte[needed];
        if (Ioctl(h, op, null, buf) != needed) throw new IOException("HidHide 列表读取不完整");
        string text = Encoding.Unicode.GetString(buf);
        int end = text.IndexOf("\0\0", StringComparison.Ordinal);
        if (end < 0 && text != "\0") throw new IOException("HidHide 列表没有结束符");
        text = end < 0 ? "" : text[..end];
        return string.IsNullOrEmpty(text) ? [] : text.Split('\0', StringSplitOptions.RemoveEmptyEntries);
    }

    static void SetList(SafeFileHandle h, uint op, IEnumerable<string> items)
    {
        var list = items.Where(s => !string.IsNullOrWhiteSpace(s)).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
        if (list.Length == 0)
        {
            Ioctl(h, op, [], null);
            return;
        }
        string joined = string.Join('\0', list) + "\0\0";
        Ioctl(h, op, Encoding.Unicode.GetBytes(joined), null);
    }

    internal static string ToNtDevicePath(string path)
    {
        string trimmed = path.Trim();
        if (trimmed.StartsWith(@"\\?\UNC\", StringComparison.OrdinalIgnoreCase))
            trimmed = @"\\" + trimmed[8..];
        else if (trimmed.StartsWith(@"\\?\", StringComparison.OrdinalIgnoreCase))
            trimmed = trimmed[4..];
        if (trimmed.StartsWith(@"\Device\", StringComparison.OrdinalIgnoreCase)) return trimmed;
        string full = Path.GetFullPath(trimmed);
        if (full.Length < 3 || full[1] != ':') throw new IOException("无效的可执行文件路径: " + path);
        string drive = full[..2];
        var buf = new char[1024];
        uint n = QueryDosDeviceW(drive, buf, (uint)buf.Length);
        if (n == 0) throw new Win32Exception(Marshal.GetLastWin32Error(), $"QueryDosDeviceW({drive}) 失败");
        string target = new string(buf, 0, (int)n).Split('\0')[0];
        return target + full[2..];
    }
}
