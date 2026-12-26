using Microsoft.Win32;
using System.Text.Json;
using System.Text.Json.Serialization;

internal sealed record Cloak(
    [property: JsonRequired] bool Active,
    [property: JsonRequired] bool Inverse,
    [property: JsonRequired] string[] Blocked,
    [property: JsonRequired] string[] Allowed)
{
    internal static readonly StringComparer Names = StringComparer.OrdinalIgnoreCase;
    internal bool Same(Cloak other) => Active == other.Active && Inverse == other.Inverse
        && Blocked.ToHashSet(Names).SetEquals(other.Blocked)
        && Allowed.ToHashSet(Names).SetEquals(other.Allowed);
}

internal sealed record CloakChange(Cloak Before, Cloak Owned)
{
    // Restore membership changed by this lease, leaving unrelated edits alone.
    // The operation is idempotent, including after a partial write / process loss.
    static string[] Undo(string[] current, string[] original, string[] applied) =>
        current.Except(applied.Except(original, Cloak.Names), Cloak.Names)
               .Union(original.Except(applied, Cloak.Names), Cloak.Names).ToArray();

    internal Cloak Undo(Cloak current) => new(Before.Active, Before.Inverse,
        Undo(current.Blocked, Before.Blocked, Owned.Blocked),
        Undo(current.Allowed, Before.Allowed, Owned.Allowed));
}

internal interface ICloakDriver : IDisposable
{
    Cloak Read();
    void Active(bool value);
    void Inverse(bool value);
    void Block(string[] values);
    void Allow(string[] values);
}

internal interface ICloakJournal
{
    CloakChange? Load();
    void Save(CloakChange value);
    void Clear();
}

[JsonSerializable(typeof(CloakChange))]
internal partial class CloakJson : JsonSerializerContext { }

// Driver state is machine-wide. The elevated helper holds the global switcher
// mutex; keep a single write-ahead record outside removable/user-writable installs.
internal sealed class MachineJournal : ICloakJournal
{
    const string Path = @"SOFTWARE\SISR Studio\Recovery";
    const string Name = "HidHide.v1";
    internal static byte[] Encode(CloakChange value) =>
        JsonSerializer.SerializeToUtf8Bytes(value, CloakJson.Default.CloakChange);

    internal static CloakChange Decode(byte[] bytes)
    {
        static bool Valid(string[]? entries) =>
            entries != null && entries.All(x => !string.IsNullOrWhiteSpace(x) && !x.Contains('\0'));
        static bool Complete(Cloak? value) => value != null && Valid(value.Blocked) && Valid(value.Allowed);
        var value = JsonSerializer.Deserialize(bytes, CloakJson.Default.CloakChange);
        if (value == null || !Complete(value.Before) || !Complete(value.Owned) ||
            !value.Owned.Active || value.Owned.Inverse || value.Owned.Blocked.Length == 0 || value.Owned.Allowed.Length == 0)
            throw new InvalidDataException("HidHide 恢复记录不完整");
        return value;
    }

    public CloakChange? Load()
    {
        using var key = Registry.LocalMachine.OpenSubKey(Path);
        return key?.GetValue(Name) switch {
            null => null,
            byte[] data => Decode(data),
            _ => throw new InvalidDataException("HidHide 恢复记录格式错误")
        };
    }

    public void Save(CloakChange value)
    {
        using var key = Registry.LocalMachine.CreateSubKey(Path);
        key.SetValue(Name, Encode(value), RegistryValueKind.Binary);
        key.Flush();
    }

    public void Clear()
    {
        using var key = Registry.LocalMachine.OpenSubKey(Path, true);
        key?.DeleteValue(Name, false);
        key?.Flush();
    }
}

internal sealed class HidHideSession : IDisposable
{
    readonly object _sync = new();
    readonly Func<ICloakDriver> _open;
    readonly ICloakJournal _journal;
    // Intent survives a failed readback. Only confirmed IDs may skip another attempt.
    readonly HashSet<string> _confirmed;
    CloakChange? _change;

    HidHideSession(Func<ICloakDriver> open, ICloakJournal journal, CloakChange change)
    {
        _open = open;
        _journal = journal;
        _change = change;
        _confirmed = change.Owned.Blocked.ToHashSet(Cloak.Names);
    }

    static void Verify(ICloakDriver driver, Cloak expected)
    {
        if (!driver.Read().Same(expected))
            throw new IOException("HidHide 规则回读不一致");
    }

    static void Replace(ICloakDriver driver, Cloak current, Cloak target)
    {
        if (current.Same(target)) return;
        if (current.Active) driver.Active(false);
        if (current.Inverse != target.Inverse) driver.Inverse(target.Inverse);
        if (!current.Allowed.ToHashSet(Cloak.Names).SetEquals(target.Allowed))
            driver.Allow(target.Allowed);
        if (!current.Blocked.ToHashSet(Cloak.Names).SetEquals(target.Blocked))
            driver.Block(target.Blocked);
        if (target.Active) driver.Active(true);
        Verify(driver, target);
    }

    internal static void Recover() => Recover(() => new HidHideDriver(), new MachineJournal());

    internal static void Recover(Func<ICloakDriver> open, ICloakJournal journal)
    {
        if (journal.Load() is not { } change) return;
        using var driver = open();
        var current = driver.Read();
        Replace(driver, current, change.Undo(current));
        journal.Clear();
    }

    internal static HidHideSession Apply(IReadOnlyList<string> hids, IReadOnlyList<string> exes)
    {
        var apps = exes.Select(HidHideDriver.ToNtDevicePath).ToList();
        if (!string.IsNullOrWhiteSpace(Environment.ProcessPath))
            apps.Add(HidHideDriver.ToNtDevicePath(Environment.ProcessPath));
        return Start(() => new HidHideDriver(), new MachineJournal(), hids, apps);
    }

    static IEnumerable<string> Hids(IEnumerable<string> hids) =>
        hids.Where(s => !string.IsNullOrWhiteSpace(s)).Select(s => s.Trim())
            .Where(s => s.StartsWith(@"HID\", StringComparison.OrdinalIgnoreCase))
            .Distinct(Cloak.Names);

    internal static HidHideSession Start(Func<ICloakDriver> open, ICloakJournal journal,
                                        IEnumerable<string> hids, IEnumerable<string> apps)
    {
        var target = new Cloak(true, false, Hids(hids).ToArray(), apps.Distinct(Cloak.Names).ToArray());
        if (target.Blocked.Length == 0 || target.Allowed.Length == 0)
            throw new IOException("HidHide 屏蔽列表或白名单为空");
        if (journal.Load() != null) throw new IOException("存在待恢复的 HidHide 会话");
        using var driver = open();
        var change = new CloakChange(driver.Read(), target);
        journal.Save(change);
        try
        {
            Replace(driver, change.Before, target);
            return new HidHideSession(open, journal, change);
        }
        catch (Exception apply)
        {
            // HidHide 1.5.230 opens the control device exclusively. Roll back on
            // this handle, not a second open that would fail with access denied.
            try
            {
                var current = driver.Read();
                Replace(driver, current, change.Undo(current));
                journal.Clear();
            }
            catch (Exception rollback) { throw new AggregateException(apply, rollback); }
            throw;
        }
    }

    void CheckRules(Cloak current, CloakChange change)
    {
        // Additional entries may belong to another client. Check the lease's
        // requirements without rewriting unrelated settings or claiming ownership.
        if (!current.Active || current.Inverse ||
            !_confirmed.IsSubsetOf(current.Blocked) ||
            change.Owned.Allowed.Except(current.Allowed, Cloak.Names).Any())
            throw new IOException("HidHide 运行设置已被外部修改，无法确认屏蔽");
    }

    internal void VerifyApplied()
    {
        lock (_sync)
        {
            if (_change is not { } change) throw new IOException("HidHide 会话已结束");
            using var driver = _open();
            CheckRules(driver.Read(), change);
        }
    }

    internal int AddCloakedHids(IEnumerable<string> hids)
    {
        lock (_sync)
        {
            if (_change is not { } change) return 0;
            var added = Hids(hids).Except(_confirmed, Cloak.Names).ToArray();
            if (added.Length == 0) return 0;
            using var driver = _open();
            var current = driver.Read();
            CheckRules(current, change);
            var missing = added.Except(current.Blocked, Cloak.Names).ToArray();
            if (missing.Length > 0)
            {
                // Never claim a device another client already added. If the previous
                // readback failed, retain its rollback intent across unrelated batches.
                var target = current with { Blocked = [.. current.Blocked, .. missing] };
                var next = change with { Owned = change.Owned with {
                    // IDs suspended at initial takeover must remain in the undo
                    // set, even if their re-add fails before reaching the driver.
                    Blocked = change.Owned.Blocked
                        .Union(missing.Except(change.Before.Blocked, Cloak.Names), Cloak.Names).ToArray()
                }};
                _journal.Save(next);
                _change = next;
                driver.Block(target.Blocked);
                Verify(driver, target);
            }
            _confirmed.UnionWith(added);
            return missing.Length;
        }
    }

    internal void Restore()
    {
        lock (_sync)
        {
            if (_change == null) return;
            using var driver = _open();
            var current = driver.Read();
            Replace(driver, current, _change.Undo(current));
            _journal.Clear();
            _change = null;
        }
    }

    public void Dispose() => Restore();
}
