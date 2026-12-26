// Decisions shared by live and offline recovery. An archived ID by itself
// does not confer ownership of a device's original registry parameters.
internal static class DeviceRecovery
{
    internal static readonly Guid Interface = new("3a054f76-7285-4cf3-a363-320d32ecba18");
    internal static bool Owned(string id, object? owner)
    {
        if (owner is not string value) return false;
        var parts = value.Split('|');
        return ((parts.Length == 5 && parts[0] == "SISR-GIH/1") ||
                (parts.Length == 7 && parts[0] == "SISR-GIH/2"))
            && string.Equals(parts[1], id, StringComparison.OrdinalIgnoreCase);
    }

    internal static bool OurInterface(object? value) =>
        value is string[] { Length: 1 } ids &&
        string.Equals(ids[0], Interface.ToString("B"), StringComparison.OrdinalIgnoreCase);

    internal static bool CanRemove(string id, object? owner, object? interfaces)
    {
        if (owner is null) return OurInterface(interfaces);
        return Owned(id, owner) && (interfaces == null || OurInterface(interfaces));
    }

    internal static uint ReinstallFlags(int result, uint type, uint length, uint flags)
    {
        const int NoSuchValue = 0x25;
        const uint Reinstall = 0x20;
        if (result == NoSuchValue) return Reinstall;
        if (result != 0 || type != 4 || length != 4)
            throw new IOException($"无法确认设备原始配置标志 CR={result}");
        return flags | Reinstall;
    }
}
