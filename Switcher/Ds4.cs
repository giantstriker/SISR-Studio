using System.Runtime.InteropServices;
using Microsoft.Win32;
using GIH.SDK;

sealed record Target(string Id, Guid Container, string Location, string Hid, string NativeInf = "input.inf", string NativeService = "HIDUSB")
{
    public string Key => @"SYSTEM\CurrentControlSet\Enum\" + Id + @"\Device Parameters";
    public string Token => $"SISR-GIH/2|{Id}|{Container:D}|{Location}|{Hid}|{NativeInf}|{NativeService}";
    public string LegacyToken => $"SISR-GIH/1|{Id}|{Container:D}|{Location}|{Hid}";
    public bool IsPhantom => Container == Guid.Empty || string.Equals(Location, "PHANTOM", StringComparison.OrdinalIgnoreCase);
    public Snapshot Baseline => new(Id, Hid, Container, true, true, 1, 1, 1, 5, false, NativeService, 64);
}

static partial class Ds4
{
    internal static readonly Guid Interface = DeviceRecovery.Interface;
    const string Owner="GIH.Switch.Owner", Interfaces="DeviceInterfaceGUIDs";
    [DllImport("cfgmgr32",CharSet=CharSet.Unicode)] static extern int CM_Locate_DevNodeW(out int dev,string id,int flags);
    [DllImport("cfgmgr32")] static extern int CM_Get_DevNode_Status(out uint status,out uint problem,int dev,int flags);
    [DllImport("cfgmgr32",CharSet=CharSet.Unicode)] static extern int CM_Get_DevNode_Registry_PropertyW(int dev,uint prop,out uint regType,byte[] buf,ref uint len,int flags);
    [DllImport("cfgmgr32",CharSet=CharSet.Unicode)] static extern int CM_Set_DevNode_Registry_PropertyW(int dev,uint prop,byte[] buf,uint len,int flags);
    const int Phantom = 1;
    internal static bool IsPresent(string id) => DeviceRecovery.IsPresent(CM_Locate_DevNodeW(out _, id, 0));
    [StructLayout(LayoutKind.Sequential)] struct Key {public Guid Category;public uint Id;}
    [DllImport("cfgmgr32")] static extern int CM_Get_DevNode_PropertyW(int node,ref Key key,out uint type,byte[] data,ref int len,int flags);
    static string Property(int dev,Guid group,uint id)
    {
        Key key=new(){Category=group,Id=id};
        byte[] buf=new byte[4096]; int n=buf.Length;
        if(CM_Get_DevNode_PropertyW(dev,ref key,out var kind,buf,ref n,0)!=0 || kind is not (18 or 8210))
            throw new IOException($"Missing property {id}");
        return System.Text.Encoding.Unicode.GetString(buf,0,n).TrimEnd('\0');
    }
    static bool PhysicalPath(Node n,Dictionary<string, Node> all)
    {
        var current=n;
        for(int depth=0;depth<12;depth++)
        {
            if(Physical.IsVirtualText(current.Id) || Physical.HasVirtualSerial(current.Id) ||
               Physical.IsVirtualText(current.Service) ||
               Physical.IsVirtualText(current.Hardware) || Physical.IsVirtualText(current.Compatible)) return false;
            if(string.IsNullOrEmpty(current.Parent) || !all.TryGetValue(current.Parent,out var parent)) return false;
            if(Physical.IsVirtualText(parent.Id) || Physical.HasVirtualSerial(parent.Id) ||
               Physical.IsVirtualText(parent.Service) ||
               Physical.IsVirtualText(parent.Hardware) || Physical.IsVirtualText(parent.Compatible)) return false;
            if(current.Id.StartsWith(@"USB\ROOT_HUB",StringComparison.OrdinalIgnoreCase))
                return Physical.IsPhysicalHostBus(parent.Id) && Physical.Matches(n.Id,current.Id,parent.Id);
            if(!parent.Id.StartsWith(@"USB\",StringComparison.OrdinalIgnoreCase)) return false;
            current=parent;
        }
        return false;
    }
    static bool HasOwnerMarker(string id)
    {
        using var k = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Enum\" + id + @"\Device Parameters");
        return DeviceRecovery.HasOwnerMarker(k?.GetValue(Owner));
    }
    static bool IsCandidateNode(Node x, Dictionary<string, Node> all)
    {
        if (!Physical.IsAnyUsbVidPid(x.Id)) return false;
        if (Physical.IsVirtualText(x.Id) || Physical.HasVirtualSerial(x.Id)) return false;
        if (x.Kind is "Keyboard" or "Mouse") return false;
        if (x.Service is "XUSB22" or "XBOXGIP") return true;
        if (x is { Service: "WINUSB", Class: "USBDEVICE" } && HasOwnerMarker(x.Id)) return true;
        if (x.Service == "HIDUSB")
        {
            var children = all.Values.Where(c => c.Parent == x.Id).ToArray();
            if (children.Any(c => c.Kind is "Keyboard" or "Mouse")) return false;
            if (Physical.IsSupportedHidUsb(x.Id)) return true;
            return children.Any(c => c.Kind == "Game" &&
                (c.Hardware.Split('\0').Contains("HID_DEVICE_UP:0001_U:0005") ||
                 c.Hardware.Split('\0').Contains("HID_DEVICE_UP:0001_U:0004")));
        }
        return false;
    }
    const uint DN_STARTED = 0x00000008u;
    const uint DN_NEED_RESTART = 0x00000100u;
    internal static bool IsWinUsbStarted(string id)
    {
        if (string.IsNullOrWhiteSpace(id)) return false;
        if (CM_Locate_DevNodeW(out int dev, id, 0) != 0) return false;
        if (CM_Get_DevNode_Status(out var status, out var problem, dev, 0) != 0) return false;
        if ((status & DN_STARTED) == 0 || (status & DN_NEED_RESTART) != 0 || problem != 0) return false;
        var buf = new byte[256];
        uint len = (uint)buf.Length;
        if (CM_Get_DevNode_Registry_PropertyW(dev, 5u, out _, buf, ref len, 0) != 0 || len < 2) return false;
        string svc = System.Text.Encoding.Unicode.GetString(buf, 0, (int)len).TrimEnd('\0');
        return svc.Equals("WINUSB", StringComparison.OrdinalIgnoreCase);
    }
    internal static List<string> CollectChildHids(string usbId, Dictionary<string, Node>? inventory = null)
    {
        var result = new List<string>();
        if (string.IsNullOrWhiteSpace(usbId)) return result;
        var all = inventory ?? Devices.Inventory();
        foreach (var node in all.Values)
        {
            if (!node.Parent.Equals(usbId, StringComparison.OrdinalIgnoreCase)) continue;
            if (node.Kind is "Keyboard" or "Mouse") continue;
            if (Physical.IsAnyPhysicalHidChild(node.Id))
                result.Add(node.Id.ToUpperInvariant());
        }
        return result;
    }
    static bool IsVirtualGamepadMarker(string? s)
    {
        if (string.IsNullOrEmpty(s)) return false;
        if (Physical.IsVirtualText(s) || Physical.HasVirtualSerial(s)) return true;
        string up = s.ToUpperInvariant();
        return up.Contains("C1EA054CD4A1", StringComparison.Ordinal)
            || up.Contains("A1D44C05EAC1", StringComparison.Ordinal)
            || up.Contains("GIHSRCDS4", StringComparison.Ordinal)
            || up.Contains("020BF619A50", StringComparison.Ordinal)
            || up.Contains("A5FA9CCF920", StringComparison.Ordinal)
            || up.Contains("A5FE9CCF920", StringComparison.Ordinal)
            || up.Contains("E5570", StringComparison.Ordinal)
            || up.Contains("E55E0", StringComparison.Ordinal)
            || up.Contains("VIIPER", StringComparison.Ordinal);
    }
    static bool HasPhysicalUsbOrBluetoothAncestry(Node n, Dictionary<string, Node> all)
    {
        var cur = n;
        bool sawTransport = false;
        for (int depth = 0; depth < 16; depth++)
        {
            if (IsVirtualGamepadMarker(cur.Id)
                || Physical.IsVirtualText(cur.Service)
                || Physical.IsVirtualText(cur.Hardware)
                || Physical.IsVirtualText(cur.Compatible))
            {
                return false;
            }
            if (cur.Id.StartsWith(@"USB\VID_", StringComparison.OrdinalIgnoreCase)
                || cur.Id.StartsWith(@"BTHENUM\", StringComparison.OrdinalIgnoreCase)
                || cur.Id.StartsWith(@"BTHLE\", StringComparison.OrdinalIgnoreCase)
                || cur.Id.StartsWith(@"BTHLEDEVICE\", StringComparison.OrdinalIgnoreCase))
            {
                sawTransport = true;
            }
            if (Physical.IsPhysicalHostBus(cur.Id))
                return sawTransport;
            if (string.IsNullOrEmpty(cur.Parent) || !all.TryGetValue(cur.Parent, out var parent))
                return false;
            cur = parent;
        }
        return false;
    }
    /// Enumerates all physical (USB + Bluetooth) gamepad HID collection instance IDs,
    /// strictly excluding Virtual Controller A, Virtual Controller B, and any KBM composite interfaces.
    internal static List<string> CollectPhysicalGamepadHids(Func<Dictionary<string, Node>>? inventory = null)
    {
        // Only a completed, empty scan can authorize unplugged standby.
        var all = (inventory ?? Devices.Inventory)();
        var result = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var gamepadParents = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var node in all.Values)
        {
            if (!node.Id.StartsWith(@"HID\", StringComparison.OrdinalIgnoreCase)) continue;
            if (node.Kind != "Game") continue;
            if (!HasPhysicalUsbOrBluetoothAncestry(node, all)) continue;
            if (!string.IsNullOrEmpty(node.Parent))
            {
                bool hasKbmSibling = all.Values.Any(s =>
                    s.Parent.Equals(node.Parent, StringComparison.OrdinalIgnoreCase)
                    && s.Kind is "Keyboard" or "Mouse");
                if (hasKbmSibling) continue;
                gamepadParents.Add(node.Parent);
            }
            result.Add(node.Id.ToUpperInvariant());
        }
        foreach (var node in all.Values)
        {
            if (!node.Id.StartsWith(@"HID\", StringComparison.OrdinalIgnoreCase)) continue;
            if (node.Kind is "Keyboard" or "Mouse") continue;
            if (IsVirtualGamepadMarker(node.Id)) continue;
            if (!string.IsNullOrEmpty(node.Parent) && gamepadParents.Contains(node.Parent))
                result.Add(node.Id.ToUpperInvariant());
        }
        return result.ToList();
    }
    internal static void BounceConnectedUsbGamepadsForHidHide(Action<string>? log = null)
    {
        try
        {
            var all = Devices.Inventory();
            var usbPads = all.Values
                .Where(x => IsCandidateNode(x, all) && PhysicalPath(x, all) && x.Service is "HIDUSB" or "XUSB22" or "XBOXGIP")
                .ToArray();
            if (usbPads.Length == 0) return;
            var seenContainers = new HashSet<Guid>();
            var bouncedIds = new List<string>();
            foreach (var n in usbPads)
            {
                if (n.Container != Guid.Empty && !seenContainers.Add(n.Container)) continue;
                try
                {
                    if (CM_Locate_DevNodeW(out int dev, n.Id, 0) != 0) continue;
                    var paths = Property(dev, new("a45c254e-df1c-4efd-8020-67d146a850e0"), 37)
                        .ToUpperInvariant()
                        .Split('\0')
                        .Where(x => (x.StartsWith("PCIROOT(") || x.StartsWith("ACPI(")) && x.Contains("#USBROOT(") && x.Contains("#USB("))
                        .ToArray();
                    if (paths.Length == 0) continue;
                    var location = paths.FirstOrDefault(x => x.Contains("#USBMI(")) ?? paths[0];
                    UsbHub.CyclePort(n.Id, location, log);
                    bouncedIds.Add(n.Id);
                }
                catch (Exception ex)
                {
                    log?.Invoke($"HidHide USB port bounce skipped ({n.Id}): {ex.Message}");
                }
            }
            if (bouncedIds.Count == 0) return;
            var sw = System.Diagnostics.Stopwatch.StartNew();
            while (sw.ElapsedMilliseconds < 2500)
            {
                Thread.Sleep(50);
                if (bouncedIds.All(id => IsPresent(id) && !NeedsRestart(id)) && CollectPhysicalGamepadHids().Count > 0)
                    break;
            }
        }
        catch (Exception e)
        {
            log?.Invoke($"HidHide USB bounce scan skipped: {e.Message}");
        }
    }

    internal static List<(Target Target, bool Win)> DetectAllOwnedOrStale(Action<string> onError) =>
        DetectAllOwnedOrStale(Devices.Inventory(), HasStaleParameters, onError);

    internal static List<(Target Target, bool Win)> DetectAllOwnedOrStale(
        Dictionary<string, Node> all, Func<string, bool> hasStaleParameters, Action<string> onError)
    {
        var list = new List<(Target, bool)>();
        foreach (var c in all.Values)
        {
            if (!Physical.IsAnyUsbVidPid(c.Id)) continue;
            try
            {
                if (!hasStaleParameters(c.Id)) continue;
                if (!IsCandidateNode(c, all) || !PhysicalPath(c, all))
                    throw new IOException("不能确认原手柄身份");
                list.Add(DetectFromCandidates(all, [c], null, null, recovery: true));
            }
            catch (Exception e) { onError($"pending device {c.Id}: {e.Message}"); }
        }
        return list;
    }
    internal static bool NeedsRestart(string id)
    {
        return CM_Locate_DevNodeW(out int dev, id, 0) == 0
            && CM_Get_DevNode_Status(out var status, out _, dev, 0) == 0
            && (status & DN_NEED_RESTART) != 0;
    }
    internal static bool HasStaleParameters(string id)
    {
        using var k = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Enum\" + id + @"\Device Parameters");
        if (k == null) return false;
        return DeviceRecovery.HasMarkers(k.GetValue(Owner), k.GetValue(Interfaces));
    }

    // Scan all USB instances, including ones that changed presence since either
    // recovery pass. A failed scan cannot certify a clean machine.
    static IEnumerable<string> MarkedUsbInstances()
    {
        using var usb = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Enum\USB")
            ?? throw new IOException("无法读取 USB 设备清单");
        foreach (string device in usb.GetSubKeyNames())
        {
            if (!device.StartsWith("VID_", StringComparison.OrdinalIgnoreCase)) continue;
            using var model = usb.OpenSubKey(device) ?? throw new IOException($"无法读取 USB 设备 {device}");
            foreach (string instance in model.GetSubKeyNames())
            {
                string id = $@"USB\{device}\{instance}".ToUpperInvariant();
                using var node = model.OpenSubKey(instance) ?? throw new IOException($"无法读取 USB 实例 {id}");
                const string parameters = "Device Parameters";
                if (!node.GetSubKeyNames().Contains(parameters, StringComparer.OrdinalIgnoreCase)) continue;
                using var k = node.OpenSubKey(parameters) ?? throw new IOException($"无法读取 USB 设备参数 {id}");
                var names = k.GetValueNames();
                object? Read(string name) => !names.Contains(name, StringComparer.OrdinalIgnoreCase) ? null
                    : k.GetValue(name, null, RegistryValueOptions.DoNotExpandEnvironmentNames)
                        ?? throw new IOException($"无法回读 USB 设备标记 {id} {name}");
                if (DeviceRecovery.HasMarkers(Read(Owner), Read(Interfaces))) yield return id;
            }
        }
    }

    internal static bool HasPendingRecovery()
    {
        bool pending = false;
        foreach (var id in MarkedUsbInstances()) pending = true;
        return pending;
    }
    internal static (Target Target,bool Win) Detect(Target? expected=null,int? expectedDev=null,bool recovery=false)
    {
        var all=Devices.Inventory();
        var targets=all.Values.Where(x=>IsCandidateNode(x,all) && PhysicalPath(x,all)).ToArray();
        if (recovery && expected != null)
            targets = targets.Where(x => x.Id.Equals(expected.Id, StringComparison.OrdinalIgnoreCase)).ToArray();
        return DetectFromCandidates(all,targets,expected,expectedDev,recovery);
    }
    internal static bool TryDetect(
        out (Target Target, bool Win) result,
        out int candidateCount,
        out List<string> childHids,
        out Exception? error,
        Target? expected = null,
        bool recovery = false)
    {
        result = default;
        // Zero means a completed and empty inventory, never a failed scan.
        candidateCount = -1;
        childHids = [];
        error = null;
        try
        {
            var all = Devices.Inventory();
            var targets = all.Values.Where(x => IsCandidateNode(x, all) && PhysicalPath(x, all)).ToArray();
            candidateCount = targets.Length;
            if (candidateCount != 1)
            {
                error = new IOException($"找到 {candidateCount} 只受支持的实体 USB 手柄（DS4/Switch Pro/Xbox），需要且只允许一只。请检查原端口。");
                return false;
            }
            childHids = CollectChildHids(targets[0].Id, all);
            result = DetectFromCandidates(all, targets, expected, null, recovery);
            if (result.Target.Hid.StartsWith(@"HID\", StringComparison.OrdinalIgnoreCase) &&
                !childHids.Contains(result.Target.Hid, StringComparer.OrdinalIgnoreCase))
            {
                childHids.Add(result.Target.Hid.ToUpperInvariant());
            }
            return true;
        }
        catch (Exception ex)
        {
            error = ex;
            return false;
        }
    }
    static (Target Target,bool Win) DetectFromCandidates(Dictionary<string,Node> all,Node[] targets,Target? expected,int? expectedDev,bool recovery)
    {
        if(targets.Length!=1) throw new IOException($"找到 {targets.Length} 只受支持的实体 USB 手柄（DS4/Switch Pro/Xbox），需要且只允许一只。请检查原端口。");
        var n=targets[0];
        if(n.Container==Guid.Empty ||
            CM_Locate_DevNodeW(out int dev,n.Id,0)!=0 || (expectedDev.HasValue && dev!=expectedDev))
            throw new IOException("设备身份已改变");
        var paths=Property(dev,new("a45c254e-df1c-4efd-8020-67d146a850e0"),37).ToUpperInvariant().Split('\0')
            .Where(x=>(x.StartsWith("PCIROOT(") || x.StartsWith("ACPI(")) && x.Contains("#USBROOT(") && x.Contains("#USB(")).ToArray();
        if(paths.Length==0) throw new IOException("缺少 PCI USB 路径");
        var location = paths.FirstOrDefault(x => x.Contains("#USBMI(")) ?? paths[0];
        bool win=n is {Service:"WINUSB",Class:"USBDEVICE"};
        Guid driver=new("a8b865dd-2e3d-4094-ad97-e593a70c75d6");
        string inf=Path.GetFileName(Property(dev,driver,5));
        if(Property(dev,driver,9)!="Microsoft") throw new IOException("需要系统自带的 Microsoft 驱动");
        if(win && !inf.Equals("winusb.inf",StringComparison.OrdinalIgnoreCase)) throw new IOException("需要系统自带的 Microsoft WinUSB 驱动");
        if(!win && n.Service is not ("HIDUSB" or "XUSB22" or "XBOXGIP")) throw new IOException($"未知驱动服务: {n.Service}");
        string hid;
        string nativeInf = inf;
        string nativeService = n.Service;
        if(win)
        {
            using var k=Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Enum\"+n.Id+@"\Device Parameters");
            var rawOwner = k?.GetValue(Owner) as string ?? throw new IOException("拒绝更改非本工具接管的 WinUSB 设备");
            var parts = rawOwner.Split('|');
            if (parts.Length >= 7 && parts[0] == "SISR-GIH/2")
            {
                hid = parts[4];
                nativeInf = parts[5];
                nativeService = parts[6];
            }
            else if (parts.Length >= 5 && parts[0] == "SISR-GIH/1")
            {
                hid = parts[4];
                nativeInf = "input.inf";
                nativeService = "HIDUSB";
            }
            else
            {
                throw new IOException("设备接管标记格式无效");
            }
            if (!recovery)
            {
                if (CM_Get_DevNode_Status(out var status, out var problem, dev, 0) != 0
                    || (status & DN_NEED_RESTART) != 0
                    || (status & 8u) == 0
                    || problem != 0)
                    throw new IOException("WinUSB 尚未完成重启启动");
                var peers = all.Values.Where(x => x.Id != n.Id && x.Parent == n.Id).ToArray();
                if (peers.Length != 0)
                    throw new IOException("WinUSB 尚有未释放的子设备。请停止预览和占用手柄的程序，再执行恢复。");
            }
        }
        else
        {
            if(CM_Get_DevNode_Status(out var status,out var problem,dev,0)!=0 || (status&DN_NEED_RESTART)!=0 || (status&8)==0 || problem!=0)
                throw new IOException("原生驱动未正常启动");
            if (n.Service == "HIDUSB")
            {
                var children=all.Values.Where(x=>x.Parent==n.Id).ToArray();
                if(children.Any(x=>x.Kind is "Keyboard" or "Mouse"))
                    throw new IOException("拒绝包含键盘或鼠标的 USB 接口");
                var decisions = children.Select(c => Devices.Inspect(c, all)).ToArray();
                var pads = decisions
                    .Select(d => d.Candidate)
                    .Where(c => c != null && c.Instance == n.Id && c.Container == n.Container)
                    .ToArray();
                if(pads.Length!=1)
                {
                    var why = string.Join("; ", decisions.Select(d => $"{d.Id}:{d.Reason}"));
                    throw new IOException($"需要唯一的实体游戏手柄集合，拒绝复合设备或键鼠 ({why})");
                }
                hid=pads[0]!.Collection;
            }
            else
            {
                hid = n.Id;
            }
        }
        var target=new Target(n.Id,n.Container,location,hid,nativeInf,nativeService);
        bool expectedMismatch = expected != null && (expected.IsPhantom
            ? !string.Equals(expected.Id, target.Id, StringComparison.OrdinalIgnoreCase)
            : expected != target);
        if(!Safety.ReviewCandidate(target.Baseline,target.Baseline) || expectedMismatch)
            throw new IOException("USB 设备或原始手柄集合不匹配");
        if(win) VerifyOwner(target,true);
        return (target,win);
    }
    static RegistryKey Parameters(Target t,bool write=false) =>
        Registry.LocalMachine.OpenSubKey(t.Key,write) ?? throw new IOException("无法读取设备参数");
    static void Free(RegistryKey k)
    {
        foreach(var name in new[]{Interfaces,"DeviceInterfaceGUID","GIH.Recovery.Owner",Owner})
            if(k.GetValue(name)!=null) throw new IOException("已有参数，停止接管: "+name);
    }
    internal static void CheckFree(Target t) { using var k=Parameters(t); Free(k); }
    static bool IsMatchingOwnerToken(string? val, Target t)
    {
        if (string.IsNullOrEmpty(val)) return false;
        if (Equals(val, t.Token) || Equals(val, t.LegacyToken)) return true;
        var parts = val.Split('|');
        if (parts.Length >= 7 && parts[0] == "SISR-GIH/2")
        {
            bool isPhantomToken = string.Equals(parts[2], Guid.Empty.ToString("D"), StringComparison.OrdinalIgnoreCase)
                || string.Equals(parts[3], "PHANTOM", StringComparison.OrdinalIgnoreCase);
            if (isPhantomToken &&
                string.Equals(parts[1], t.Id, StringComparison.OrdinalIgnoreCase) &&
                string.Equals(parts[5], t.NativeInf, StringComparison.OrdinalIgnoreCase) &&
                string.Equals(parts[6], t.NativeService, StringComparison.OrdinalIgnoreCase))
            {
                return true;
            }
        }
        return false;
    }
    static void VerifyOwner(Target t,bool requireGuid)
    {
        using var k=Parameters(t);
        var val = k.GetValue(Owner) as string;
        if(!IsMatchingOwnerToken(val,t) || k.GetValue("DeviceInterfaceGUID")!=null)
            throw new IOException("设备接管标记不匹配");
        var value=k.GetValue(Interfaces);
        if(value==null && !requireGuid) return;
        if(value is not string[] {Length:1} list || !list[0].Equals(Interface.ToString("B"),StringComparison.OrdinalIgnoreCase))
            throw new IOException("设备接口标记不匹配");
    }
    internal static bool UpgradePhantomOwner(Target realTarget, Action<string>? log = null)
    {
        if (realTarget.IsPhantom) return false;
        try
        {
            using var k = Registry.LocalMachine.OpenSubKey(realTarget.Key, true);
            if (k == null) return false;
            var val = k.GetValue(Owner) as string;
            if (string.Equals(val, realTarget.Token, StringComparison.Ordinal)) return false;
            if (val != null && IsMatchingOwnerToken(val, realTarget))
            {
                k.SetValue(Owner, realTarget.Token, RegistryValueKind.String);
                k.SetValue(Interfaces, new[] { Interface.ToString("B") }, RegistryValueKind.MultiString);
                k.Flush();
                log?.Invoke($"upgraded phantom owner token to live identity: {realTarget.Id} ({realTarget.Location})");
                return true;
            }
        }
        catch (Exception e)
        {
            log?.Invoke($"upgrade phantom owner skipped ({realTarget.Id}): {e.Message}");
        }
        return false;
    }
    internal static void Mark(Target t)
    {
        if(Detect(t).Win) throw new IOException("设备已切换");
        using var k=Parameters(t,true);
        Free(k);
        k.SetValue(Owner,t.Token,RegistryValueKind.String);
        k.SetValue(Interfaces,new[]{Interface.ToString("B")},RegistryValueKind.MultiString);
        k.Flush();
    }
    internal static bool MarkPhantom(Target t, Action<string>? log = null)
    {
        bool writing = false;
        try
        {
            using var k = Registry.LocalMachine.OpenSubKey(t.Key, true);
            if (k == null) return false;
            var existingOwner = k.GetValue(Owner) as string;
            if (existingOwner == null) Free(k);
            else if (!DeviceRecovery.CanRemove(t.Id, existingOwner, k.GetValue(Interfaces))) return false;
            if (existingOwner != null && !Equals(existingOwner, t.Token) && !Equals(existingOwner, t.LegacyToken))
                return false;
            if (t.Container != Guid.Empty || t.Location != "PHANTOM" || k.GetValue("DeviceInterfaceGUID") != null
                || k.GetValue("GIH.Recovery.Owner") != null || IsPresent(t.Id)) return false;
            writing = true;
            k.SetValue(Owner, t.Token, RegistryValueKind.String);
            k.SetValue(Interfaces, new[] { Interface.ToString("B") }, RegistryValueKind.MultiString);
            k.Flush();
            return true;
        }
        catch (Exception e)
        {
            // A partial write needs the caller's recovery pass, not a silent skip.
            if (writing) throw new IOException($"离线设备标记写入失败 {t.Id}", e);
            log?.Invoke($"phantom mark skipped ({t.Id}): {e.Message}");
            return false;
        }
    }
    internal static void VerifyPhantomInstall(Target t, int expectedDev)
    {
        if (t.Container != Guid.Empty || t.Location != "PHANTOM")
            throw new IOException("仅允许预装离线设备");
        using var k = Parameters(t);
        var owner = k.GetValue(Owner, null, RegistryValueOptions.DoNotExpandEnvironmentNames);
        var interfaces = k.GetValue(Interfaces);
        bool conflict = k.GetValue("DeviceInterfaceGUID") != null || k.GetValue("GIH.Recovery.Owner") != null;
        int cr = CM_Locate_DevNodeW(out int dev, t.Id, Phantom);
        if (cr != 0) throw new IOException($"无法重新确认离线设备 CR={cr}");
        // PHANTOM lookup also succeeds for live devices. Check NORMAL last.
        DeviceRecovery.CheckPhantomInstall(t.Token, owner, interfaces, conflict, expectedDev, dev,
            CM_Locate_DevNodeW(out _, t.Id, 0));
    }

    internal static bool MayInstall(Target t,int dev,bool win)
    {
        if(Detect(t,dev,recovery:!win).Win==win) return false;
        VerifyOwner(t,true);
        return true;
    }
    static void ClearOwnedParameters(Target t, RegistryKey k)
    {
        var owner = k.GetValue(Owner);
        var interfaces = k.GetValue(Interfaces);
        if (owner == null && interfaces == null) return;
        if (!DeviceRecovery.CanRemove(t.Id, owner, interfaces))
            throw new IOException("拒绝清理不属于本工具的设备参数");
        k.DeleteValue(Interfaces, false);
        k.DeleteValue(Owner, false);
        k.Flush();
        if (k.GetValue(Interfaces) != null || k.GetValue(Owner) != null)
            throw new IOException("设备参数清理未生效");
    }

    internal static void Cleanup(Target t)
    {
        if (Detect(t, recovery: true).Win) throw new IOException("HID 还未恢复");
        using var k = Registry.LocalMachine.OpenSubKey(t.Key, true);
        if (k != null) ClearOwnedParameters(t, k);
    }

    internal static bool RestoreOffline(Target t, Action<string>? log = null)
    {
        try
        {
            using var k = Registry.LocalMachine.OpenSubKey(t.Key, true);
            if (k == null) return true;
            var owner = k.GetValue(Owner);
            var interfaces = k.GetValue(Interfaces);
            if (owner == null && !DeviceRecovery.HasMarkers(owner, interfaces)) return true;
            if (!DeviceRecovery.CanRemove(t.Id, owner, interfaces))
                throw new IOException("离线设备标记或接口不匹配");
            if (IsPresent(t.Id)) throw new IOException("设备已重新连接，需要在线恢复");
            const uint ConfigFlags = 0x0B;
            int cr = CM_Locate_DevNodeW(out int dev, t.Id, Phantom);
            if (cr != 0) throw new IOException($"无法打开离线设备 CR={cr}");
            var buf = new byte[4];
            uint len = 4;
            cr = CM_Get_DevNode_Registry_PropertyW(dev, ConfigFlags, out uint kind, buf, ref len, 0);
            uint desired = DeviceRecovery.ReinstallFlags(cr, kind, len, BitConverter.ToUInt32(buf));
            BitConverter.TryWriteBytes(buf, desired);
            if (IsPresent(t.Id)) throw new IOException("设备已重新连接，停止写入离线重装标志");
            cr = CM_Set_DevNode_Registry_PropertyW(dev, ConfigFlags, buf, 4, 0);
            if (cr != 0) throw new IOException($"无法设置离线重装标志 CR={cr}");
            len = 4;
            Array.Clear(buf);
            cr = CM_Get_DevNode_Registry_PropertyW(dev, ConfigFlags, out kind, buf, ref len, 0);
            if (cr != 0 || kind != 4 || len != 4 || BitConverter.ToUInt32(buf) != desired || IsPresent(t.Id))
                throw new IOException("离线重装标志回读不一致或设备已重新连接");
            ClearOwnedParameters(t, k);
            log?.Invoke($"offline reinstall marked, ownership released: {t.Id}");
            return true;
        }
        catch (Exception e)
        {
            log?.Invoke($"offline phantom restore failed ({t.Id}): {e.Message}");
            return false;
        }
    }
    internal static (int Cleaned, int Failed) RestoreAllOfflineMarked(string? archivePath, Action<string>? log = null)
    {
        int cleaned = 0, failed = 0;
        var visited = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        void RecoverOne(string id, string hid)
        {
            try
            {
                if (visited.Contains(id) || !HasStaleParameters(id) || IsPresent(id)) return;
                visited.Add(id);
                var phantom = new Target(id, Guid.Empty, "PHANTOM", string.IsNullOrWhiteSpace(hid) ? id : hid);
                if (RestoreOffline(phantom, log)) cleaned++; else failed++;
            }
            catch (Exception e)
            {
                failed++;
                log?.Invoke($"offline device check failed ({id}): {e.Message}");
            }
        }
        if (!string.IsNullOrWhiteSpace(archivePath))
        {
            var (archivedUsbs, _) = Archive.LoadForThisMachine(archivePath);
            foreach (var u in archivedUsbs) RecoverOne(u.UsbId, u.HidId);
        }
        try
        {
            foreach (string id in MarkedUsbInstances()) RecoverOne(id, id);
        }
        catch (Exception e)
        {
            failed++;
            log?.Invoke($"offline registry scan incomplete: {e.Message}");
        }
        return (cleaned, failed);
    }
}
