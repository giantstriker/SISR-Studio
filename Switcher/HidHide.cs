using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

internal sealed class HidHideSession : IDisposable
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

    readonly bool _prevActive;
    readonly bool _prevInverse;
    readonly string[] _prevBlacklist;
    readonly string[] _prevWhitelist;
    readonly HashSet<string> _activeBlacklist = new(StringComparer.OrdinalIgnoreCase);
    readonly object _sync = new();
    bool _restored;

    HidHideSession(bool active, bool inverse, string[] blacklist, string[] whitelist)
    {
        _prevActive = active;
        _prevInverse = inverse;
        _prevBlacklist = blacklist;
        _prevWhitelist = whitelist;
    }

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
        Ioctl(h, op, null, buf);
        return buf[0] != 0;
    }

    static void SetFlag(SafeFileHandle h, uint op, bool value) =>
        Ioctl(h, op, [value ? (byte)1 : (byte)0], null);

    static string[] GetList(SafeFileHandle h, uint op)
    {
        uint needed = Ioctl(h, op, null, null);
        if (needed == 0) return [];
        var buf = new byte[needed];
        Ioctl(h, op, null, buf);
        string text = Encoding.Unicode.GetString(buf).TrimEnd('\0');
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

    internal static HidHideSession Apply(IReadOnlyList<string> cloakHids, IReadOnlyList<string> allowExes)
    {
        var allExes = new List<string>(allowExes);
        if (!string.IsNullOrWhiteSpace(Environment.ProcessPath))
            allExes.Add(Environment.ProcessPath);
        var ntApps = allExes.Select(ToNtDevicePath).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
        if (ntApps.Length == 0) throw new IOException("HidHide 白名单为空");
        var blacklist = cloakHids.Where(s => !string.IsNullOrWhiteSpace(s)).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
        if (blacklist.Length == 0) throw new IOException("HidHide 屏蔽列表为空");
        using var h = OpenDriver();
        var session = new HidHideSession(false, false, [], []);
        try
        {
            SetFlag(h, OpSetActive, false);
            SetFlag(h, OpSetInverse, false); // false = Whitelist mode (ONLY ntApps can see cloaked devices)
            SetList(h, OpSetWhitelist, ntApps);
            SetList(h, OpSetBlacklist, blacklist);
            SetFlag(h, OpSetActive, true);
            foreach (var item in blacklist)
                session._activeBlacklist.Add(item.Trim().ToUpperInvariant());
            return session;
        }
        catch
        {
            session.Restore();
            throw;
        }
    }

    internal int AddCloakedHids(IEnumerable<string> hids)
    {
        lock (_sync)
        {
            if (_restored) return 0;
            int added = 0;
            foreach (var raw in hids)
            {
                if (string.IsNullOrWhiteSpace(raw)) continue;
                string trimmed = raw.Trim().ToUpperInvariant();
                if (!trimmed.StartsWith(@"HID\", StringComparison.OrdinalIgnoreCase)) continue;
                if (_activeBlacklist.Add(trimmed))
                    added++;
            }
            if (added == 0) return 0;
            using var h = OpenDriver();
            // Update blacklist in-place while Active remains true (0ms uncloak gap for Virtual A).
            SetList(h, OpSetBlacklist, _activeBlacklist);
            return added;
        }
    }

    internal void Restore()
    {
        lock (_sync)
        {
            if (_restored) return;
            _restored = true;
            _activeBlacklist.Clear();
        }
        ClearAll();
    }

    internal static void ClearAll()
    {
        try
        {
            using var h = OpenDriver();
            SetFlag(h, OpSetActive, false);
            SetFlag(h, OpSetInverse, false);
            SetList(h, OpSetBlacklist, []);
            SetList(h, OpSetWhitelist, []);
        }
        catch { /* Best-effort clear when HidHide is not installed or unavailable. */ }
    }

    public void Dispose() => Restore();
}
