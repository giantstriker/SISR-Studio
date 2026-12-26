// Decisions shared by live and offline recovery. An archived ID by itself
// does not confer ownership of a device's original registry parameters.
internal static class DeviceRecovery
{
    internal static readonly Guid Interface = new("3a054f76-7285-4cf3-a363-320d32ecba18");
    internal static bool IsPresent(int locateResult)
    {
        const int NoSuchDevNode = 0x0D, DeviceNotThere = 0x24;
        return locateResult switch
        {
            0 => true,
            NoSuchDevNode or DeviceNotThere => false,
            _ => throw new IOException($"无法确认设备是否在线 CR={locateResult}")
        };
    }

    internal static bool HasOwnerMarker(object? owner) => owner is string s &&
        (s.StartsWith("SISR-GIH/1|", StringComparison.Ordinal) ||
         s.StartsWith("SISR-GIH/2|", StringComparison.Ordinal));

    // Mixed or malformed interface records still require attention. They do not
    // grant permission to remove another program's GUIDs.
    internal static bool HasMarkers(object? owner, object? interfaces)
    {
        static bool Matches(string s) => Guid.TryParse(s, out var value) && value == Interface;
        return HasOwnerMarker(owner) || (interfaces is string[] list && list.Any(Matches))
            || (interfaces is string single && Matches(single));
    }

    internal static void CheckPhantomInstall(string token, object? owner, object? interfaces,
        bool conflictingMarkers, int expectedDev, int actualDev, int locateResult)
    {
        if (conflictingMarkers || !Equals(token, owner) || !OurInterface(interfaces))
            throw new IOException("离线设备接管标记或接口已改变");
        if (expectedDev != actualDev || IsPresent(locateResult))
            throw new IOException("离线设备已改变或重新连接，停止预装");
    }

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
