using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Security.Principal;
using Microsoft.Win32.SafeHandles;

internal sealed class PnpWatch : IDisposable
{
    [StructLayout(LayoutKind.Explicit, Size = 416)]
    struct CmNotifyFilter
    {
        [FieldOffset(0)] public uint cbSize;
        [FieldOffset(4)] public uint Flags;
        [FieldOffset(8)] public int FilterType;
        [FieldOffset(12)] public uint Reserved;
        [FieldOffset(16)] public Guid ClassGuid;
    }

    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    delegate uint CmNotifyCallback(nint hNotify, nint context, int action, nint eventData, uint eventDataSize);

    [DllImport("cfgmgr32.dll", ExactSpelling = true)]
    static extern int CM_Register_Notification(ref CmNotifyFilter filter, nint context, CmNotifyCallback callback, out nint notifyContext);

    [DllImport("cfgmgr32.dll", ExactSpelling = true)]
    static extern int CM_Unregister_Notification(nint notifyContext);

    public AutoResetEvent Signal { get; } = new(false);
    readonly CmNotifyCallback _callback;
    nint _ifaceHandle;
    nint _instHandle;
    bool _disposed;

    public PnpWatch(Action<string>? log = null)
    {
        _callback = OnNotify;
        var ifaceFilter = new CmNotifyFilter
        {
            cbSize = 416,
            Flags = 0x00000001u, // CM_NOTIFY_FILTER_FLAG_ALL_INTERFACE_CLASSES
            FilterType = 0,      // CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE
        };
        int cr1 = CM_Register_Notification(ref ifaceFilter, 0, _callback, out _ifaceHandle);
        var instFilter = new CmNotifyFilter
        {
            cbSize = 416,
            Flags = 0x00000002u, // CM_NOTIFY_FILTER_FLAG_ALL_DEVICE_INSTANCES
            FilterType = 2,      // CM_NOTIFY_FILTER_TYPE_DEVICEINSTANCE
        };
        int cr2 = CM_Register_Notification(ref instFilter, 0, _callback, out _instHandle);
        if (cr1 != 0 || cr2 != 0)
            log?.Invoke($"PnpWatch notification registration status: ifaceCR={cr1} instCR={cr2}");
    }

    uint OnNotify(nint hNotify, nint context, int action, nint eventData, uint eventDataSize)
    {
        // 0=InterfaceArrival, 1=InterfaceRemoval, 6=InstanceEnumerated, 7=InstanceStarted, 8=InstanceRemoved
        if (action is 0 or 1 or 6 or 7 or 8)
        {
            try { Signal.Set(); } catch { }
        }
        return 0;
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        if (_ifaceHandle != 0)
        {
            CM_Unregister_Notification(_ifaceHandle);
            _ifaceHandle = 0;
        }
        if (_instHandle != 0)
        {
            CM_Unregister_Notification(_instHandle);
            _instHandle = 0;
        }
        GC.KeepAlive(_callback);
        Signal.Dispose();
    }
}

internal static class Program
{
    static readonly string LogPath=Path.Combine(AppContext.BaseDirectory,"Data","gih_switch.log");
    static void Log(string text)
    {
        try {
            Directory.CreateDirectory(Path.GetDirectoryName(LogPath)!);
            File.AppendAllText(LogPath,$"{DateTimeOffset.Now:O} [{Environment.ProcessId}] {text}{Environment.NewLine}");
        } catch(Exception) { /* Do not block recovery if logging fails. */ }
    }
    const string Gate=@"Global\SISR.GIH.Switch.v1", Stop=@"Global\SISR.GIH.Switch.Stop.v1";
    [StructLayout(LayoutKind.Sequential)]
    struct SecurityAttributes { public int nLength; public nint lpSecurityDescriptor; public int bInheritHandle; }
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern int MessageBoxW(nint window,string message,string title,uint flags);
    [DllImport("kernel32",SetLastError=true,CharSet=CharSet.Unicode)] static extern SafeWaitHandle OpenEventW(uint access,bool inherit,string name);
    [DllImport("kernel32",SetLastError=true,CharSet=CharSet.Unicode)] static extern SafeWaitHandle CreateEventW(ref SecurityAttributes sa,bool manualReset,bool initialState,string name);
    [DllImport("kernel32")] static extern nint LocalFree(nint hMem);
    [DllImport("kernel32")] static extern uint WaitForSingleObject(SafeWaitHandle h,uint timeout);
    [DllImport("advapi32",SetLastError=true)] static extern bool OpenProcessToken(SafeProcessHandle process,uint access,out SafeAccessTokenHandle token);
    [DllImport("advapi32",SetLastError=true,CharSet=CharSet.Unicode)] static extern bool ConvertStringSecurityDescriptorToSecurityDescriptorW(string sddl,uint revision,out nint sd,out uint sdSize);
    static bool Admin => new WindowsPrincipal(WindowsIdentity.GetCurrent()).IsInRole(WindowsBuiltInRole.Administrator);
    static SecurityIdentifier ConfirmStudio(Process studio)
    {
        string dir=AppContext.BaseDirectory;
        string? path=studio.MainModule?.FileName;
        using var self=Process.GetCurrentProcess();
        if(studio.HasExited || studio.SessionId!=self.SessionId ||
            !new[]{"SISR Studio.exe","sisr-studio.exe"}.Any(name=>string.Equals(path,Path.Combine(dir,name),StringComparison.OrdinalIgnoreCase)))
            throw new IOException("需要同一登录会话、同目录的 SISR Studio");
        if(!OpenProcessToken(studio.SafeHandle,8,out var token)) throw new UnauthorizedAccessException();
        using(token)
        using(var user=new WindowsIdentity(token.DangerousGetHandle()))
        using(var current=WindowsIdentity.GetCurrent())
        {
            if(user.User==null || user.User!=current.User) throw new UnauthorizedAccessException("Studio 用户不匹配");
            return user.User;
        }
    }
    static EventWaitHandle? OpenOrCreateUserEvent(string prefix, int pid, SecurityIdentifier studioUserSid, bool manualReset)
    {
        string name = prefix + pid;
        try
        {
            if (EventWaitHandle.TryOpenExisting(name, out var existing))
                return existing;
            string sddl = $"D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x001F0003;;;{studioUserSid.Value})S:(ML;;NW;;;ME)";
            if (ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, 1, out nint sd, out _))
            {
                try
                {
                    var sa = new SecurityAttributes
                    {
                        nLength = Marshal.SizeOf<SecurityAttributes>(),
                        lpSecurityDescriptor = sd,
                        bInheritHandle = 0,
                    };
                    var handle = CreateEventW(ref sa, manualReset, false, name);
                    if (!handle.IsInvalid)
                    {
                        return manualReset
                            ? new ManualResetEvent(false) { SafeWaitHandle = handle }
                            : new AutoResetEvent(false) { SafeWaitHandle = handle };
                    }
                }
                finally
                {
                    LocalFree(sd);
                }
            }
        }
        catch { }
        try
        {
            return new EventWaitHandle(
                false,
                manualReset ? EventResetMode.ManualReset : EventResetMode.AutoReset,
                name);
        }
        catch { return null; }
    }
    static EventWaitHandle? OpenOrCreateRescanEvent(int pid, SecurityIdentifier studioUserSid) =>
        OpenOrCreateUserEvent(@"Local\SISR.GIH.Rescan.", pid, studioUserSid, manualReset: false);
    static EventWaitHandle? OpenOrCreateLocalStopEvent(int pid, SecurityIdentifier studioUserSid) =>
        OpenOrCreateUserEvent(@"Local\SISR.GIH.Stop.", pid, studioUserSid, manualReset: true);
    static bool Lock(Mutex gate,int ms)
    {
        try {return gate.WaitOne(ms);} catch(AbandonedMutexException){return true;}
    }
    static (Target Target,bool Win) Inspect(bool readOnly=false)
    {
        var state=Ds4.Detect(recovery:readOnly);
        var t=state.Target;
        if(!state.Win) {
            try {Ds4.CheckFree(t);}
            catch(IOException e) when(readOnly) {
                Console.WriteLine("HidUsb healthy. Check existing device parameters before takeover: "+e.Message);
            }
        } else if(readOnly) {
            try {Devices.WinUsb(t.Baseline); Console.WriteLine("WinUSB interface present. Restore available.");}
            catch(IOException e){Console.WriteLine("WinUSB configured but not ready. Restore only: "+e.Message);}
        }
        Console.WriteLine($"{t.Id} {t.Location} {t.Hid} {(state.Win?"WinUSB":"HidUsb")} 64B");
        if(readOnly) {
            Console.WriteLine(Ds4Driver.Find(t,false));
            if(!state.Win) Console.WriteLine(Ds4Driver.Find(t,true));
        }
        return state;
    }
    static void Await(Target target,bool win)
    {
        var watch=Stopwatch.StartNew();
        string last="PnP";
        while(true) {
            try {
                if(Ds4.Detect(target).Win==win) {
                    if(win) Devices.WinUsb(target.Baseline);
                    return;
                }
            } catch(Exception e){last=e.Message;}
            if(watch.ElapsedMilliseconds>=10000) break;
            Thread.Sleep(40);
        }
        throw new IOException("切换未确认: "+last);
    }
    static int RecoverHidHide(string reason, HidHideSession? session = null)
    {
        try
        {
            if (session == null) HidHideSession.Recover();
            else session.Restore();
            return 0;
        }
        catch (Exception e)
        {
            Log($"[{reason}] HidHide restore pending: {e}");
            return 3;
        }
    }
    static int ScrubCleanSlate(string archivePath, string reason)
    {
        int rc = RecoverHidHide(reason);
        int cleaned = Ds4.RestoreAllOfflineMarked(archivePath, Log);
        var ownedOrStale = Ds4.DetectAllOwnedOrStale();
        if (ownedOrStale.Count == 0)
        {
            Log($"[{reason}] clean-slate scrub completed (0 WinUSB/stale physical targets, offlineCleaned={cleaned}).");
            return rc;
        }
        foreach (var (ownedTarget, _) in ownedOrStale)
        {
            if (Restore(ownedTarget, archivePath) != 0)
                rc = 3;
        }
        Log($"[{reason}] clean-slate scrub finished (targets={ownedOrStale.Count}, offlineCleaned={cleaned}, rc={rc}).");
        return rc;
    }
    static int Restore(Target? expected=null, string? knownDevicesPath=null)
    {
        string archivePath = string.IsNullOrWhiteSpace(knownDevicesPath)
            ? Path.Combine(AppContext.BaseDirectory, "Data", "gih_known_devices.json")
            : knownDevicesPath;
        if (expected == null)
            return ScrubCleanSlate(archivePath, "restore");
        Exception? last=null;
        for(int attempt=0;attempt<3;attempt++)
        {
            try {
                if (expected != null && !Ds4.IsPresent(expected.Id))
                {
                    if (Ds4.RestoreOffline(expected, Log)) return 0;
                }
                var (t,win)=Ds4.Detect(expected,recovery:true);
                expected=t;
                Log($"restore attempt={attempt+1} device={t.Id} location={t.Location} configured={(win?"WinUSB":"HidUsb")}");
                if(win) {
                    string result=Ds4Driver.Find(t,false,true);
                    Log($"restore driver ({t.NativeInf}): "+result);
                    if(result=="Reboot required" || Ds4.NeedsRestart(t.Id))
                        UsbHub.CyclePort(t.Id,t.Location,Log);
                    Await(t,false);
                }
                Ds4.Cleanup(t);
                if (attempt == 0)
                    Ds4.RestoreAllOfflineMarked(archivePath, Log);
                Log("restore verified Microsoft HidUsb; original gamepad confirmed.");
                return 0;
            } catch(Exception e){
                if (expected == null)
                {
                    Ds4.TryDetect(out _, out int remainingCandidates, out _, out _, expected: null, recovery: true);
                    if (remainingCandidates == 0)
                    {
                        int cleaned = Ds4.RestoreAllOfflineMarked(archivePath, Log);
                        Log($"restore completed after unplug (0 physical present, offlineCleaned={cleaned}).");
                        return 0;
                    }
                }
                last=e; Log($"restore attempt={attempt+1} {e}"); Thread.Sleep(600);
            }
        }
        Console.Error.WriteLine(last?.Message);
        return 3;
    }
    static int Take(int pid, List<string> cloakHids, List<string> allowExes, bool allowUnplugged, string? knownDevicesPath)
    {
        using var studio=Process.GetProcessById(pid);
        var studioUserSid=ConfirmStudio(studio);
        var readyHandle=OpenEventW(0x00100000,false,@"Local\SISR.GIH.Ready."+pid);
        if(readyHandle.IsInvalid)
            throw new IOException("需要 Studio 创建未触发的采集确认事件");
        using var ready=new ManualResetEvent(false){SafeWaitHandle=readyHandle};
        if(ready.WaitOne(0))
            ready.Reset();
        using var stop=new EventWaitHandle(false,EventResetMode.ManualReset,Stop,out _);
        stop.Reset();
        using var localStop=OpenOrCreateLocalStopEvent(pid, studioUserSid);
        localStop?.Reset();
        using var rescan=OpenOrCreateRescanEvent(pid, studioUserSid);
        using var studioWait=new ManualResetEvent(false){SafeWaitHandle=new SafeWaitHandle(studio.SafeHandle.DangerousGetHandle(), ownsHandle:false)};
        using var pnpWatch=new PnpWatch(Log);

        string archivePath = string.IsNullOrWhiteSpace(knownDevicesPath)
            ? Path.Combine(AppContext.BaseDirectory, "Data", "gih_known_devices.json")
            : knownDevicesPath;
        if (ScrubCleanSlate(archivePath, "gih-pre-take") != 0)
            return 3;
        var (archivedUsbs, archivedHids) = Archive.LoadForThisMachine(archivePath);

        Target? target=null;
        bool win=false;
        var initialChildHids=new List<string>();
        bool detectedOk = Ds4.TryDetect(out var preState, out int candidateCount, out initialChildHids, out var detectErr, recovery: true);
        if (!detectedOk && candidateCount == 0 && allowUnplugged)
        {
            Log($"take PID={pid} pre-armed standby (0 physical present, archivedUsbs={archivedUsbs.Count}, archivedHids={archivedHids.Count})");
            target=null;
            win=false;
        }
        else if (!detectedOk)
        {
            throw detectErr ?? new IOException("未检测到受支持的实体 USB 手柄");
        }
        else
        {
            var (preTarget, preWin) = preState;
            if(preWin)
            {
                Log($"take detected stale WinUSB on {preTarget.Id}; auto-healing before takeover");
                if(Restore(preTarget, archivePath)!=0) return 3;
            }
            else if(Ds4.HasStaleParameters(preTarget.Id))
            {
                Log($"cleaning stale GIH parameters on native driver ({preTarget.Id})");
                Ds4.Cleanup(preTarget);
            }
            (target,win)=Inspect();
            initialChildHids = Ds4.CollectChildHids(target.Id);
            if (target.Hid.StartsWith(@"HID\", StringComparison.OrdinalIgnoreCase) &&
                !initialChildHids.Contains(target.Hid, StringComparer.OrdinalIgnoreCase))
            {
                initialChildHids.Add(target.Hid.ToUpperInvariant());
            }
            Log($"take PID={pid} device={target.Id} location={target.Location} cloakCount={cloakHids.Count} archivedHids={archivedHids.Count} childHids={initialChildHids.Count} allowCount={allowExes.Count}");
            if(win) throw new IOException("请先执行恢复");
        }
        ConfirmStudio(studio);

        int outcome=1;
        HidHideSession? hidHide=null;
        bool StopRequested() => stop.WaitOne(0) || (localStop != null && localStop.WaitOne(0)) || studio.HasExited;
        var takenTargets=new List<Target>();
        void UpsertTakenTarget(Target t)
        {
            int idx = takenTargets.FindIndex(x => x.Id.Equals(t.Id, StringComparison.OrdinalIgnoreCase));
            if (idx >= 0) takenTargets[idx] = t;
            else takenTargets.Add(t);
        }
        void PreArmArchivedPhantoms(List<KnownUsbTarget> usbs)
        {
            foreach(var u in usbs)
            {
                if(takenTargets.Any(x=>x.Id.Equals(u.UsbId,StringComparison.OrdinalIgnoreCase))) continue;
                if(Ds4.IsPresent(u.UsbId)) continue;
                string nativeInf = u.Kind.Equals("XUSB22", StringComparison.OrdinalIgnoreCase) ? "xusb22.inf"
                    : u.Kind.Equals("XBOXGIP", StringComparison.OrdinalIgnoreCase) ? "xboxgip.inf" : "input.inf";
                var phantom = new Target(u.UsbId, Guid.Empty, "PHANTOM", string.IsNullOrWhiteSpace(u.HidId) ? u.UsbId : u.HidId, nativeInf, u.Kind);
                if(Ds4.MarkPhantom(phantom, Log))
                {
                    try
                    {
                        string pr = Ds4Driver.InstallWinUsbPhantom(phantom);
                        Log($"pre-armed phantom WINUSB ({phantom.Id}): {pr}");
                        UpsertTakenTarget(phantom);
                    }
                    catch(Exception pe)
                    {
                        Log($"pre-arm phantom skipped ({phantom.Id}): {pe.Message}");
                        Ds4.RestoreOffline(phantom, Log);
                    }
                }
            }
        }

        if(target!=null) UpsertTakenTarget(target);
        Target? activeTarget=target;

        void CloakLiveHids(IReadOnlyList<string> hids, string reason)
        {
            if (hids.Count == 0) return;
            if (hidHide != null)
            {
                int added = hidHide.AddCloakedHids(hids);
                if (added > 0) Log($"HidHide blacklist updated ({reason}): +{added}");
            }
            else if (allowExes.Count > 0)
            {
                var valid = hids.Where(s => s.StartsWith(@"HID\", StringComparison.OrdinalIgnoreCase)).ToList();
                if (valid.Count > 0)
                {
                    hidHide = HidHideSession.Apply(valid, allowExes);
                    Log($"HidHide initialized ({reason}): cloakCount={valid.Count} allow={string.Join(",", allowExes)}");
                }
            }
        }

        bool TryAutoShieldHotplug()
        {
            if (activeTarget != null)
            {
                if (Ds4.IsWinUsbStarted(activeTarget.Id))
                    return false;
                Log($"active physical pad disconnected or left WinUSB: {activeTarget.Id}; watching for hot-plug");
                activeTarget = null;
            }

            if (!Ds4.TryDetect(out var detected, out int count, out var childHids, out _, recovery: true))
            {
                if (count == 1 && childHids.Count > 0)
                    CloakLiveHids(childHids, "hot-plug enumerating");
                return count == 1;
            }

            var (found, foundWin) = detected;
            if (childHids.Count > 0)
                CloakLiveHids(childHids, $"hot-plug {found.Id}");

            if (foundWin)
            {
                Ds4.UpgradePhantomOwner(found, Log);
                activeTarget = found;
                UpsertTakenTarget(found);
                Archive.Record(archivePath, found, Log);
                var (newUsbs, newHids) = Archive.LoadForThisMachine(archivePath);
                CloakLiveHids(newHids, $"archive {found.Id}");
                PreArmArchivedPhantoms(newUsbs);
                Log($"hot-plug WinUSB physical pad attached: {found.Id} ({found.Location})");
                return false;
            }

            Log($"hot-plug physical pad detected: {found.Id} ({found.Location}) service={found.NativeService}; auto-shielding");
            if (Ds4.HasStaleParameters(found.Id)) Ds4.Cleanup(found);
            Ds4.Mark(found);
            if (StopRequested()) return false;
            string r = Ds4Driver.Find(found, true, true);
            Log($"hot-plug winusb.inf WINUSB ({found.Id}): " + r);
            if (r == "Installed" || r == "Reboot required")
            {
                if (r == "Reboot required" || Ds4.NeedsRestart(found.Id))
                    UsbHub.CyclePort(found.Id, found.Location, Log);
                Await(found, true);
                activeTarget = found;
                UpsertTakenTarget(found);
                Archive.Record(archivePath, found, Log);
                var (newUsbs, newHids) = Archive.LoadForThisMachine(archivePath);
                CloakLiveHids(newHids, $"archive {found.Id}");
                PreArmArchivedPhantoms(newUsbs);
                Log($"hot-plug auto-shield confirmed: {found.Id}");
                return false;
            }
            return true;
        }

        try
        {
            if(StopRequested()) return 6;
            var allCloakHids = cloakHids.Concat(archivedHids).Concat(initialChildHids)
                .Where(s => !string.IsNullOrWhiteSpace(s) && s.Trim().StartsWith(@"HID\", StringComparison.OrdinalIgnoreCase))
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .ToList();
            if(allCloakHids.Count>0 && allowExes.Count>0)
            {
                hidHide=HidHideSession.Apply(allCloakHids,allowExes);
                Log($"HidHide applied: cloakCount={allCloakHids.Count} allow={string.Join(",",allowExes)}");
            }
            if(target!=null)
            {
                Ds4.Mark(target);
                if(StopRequested()) return 6;
                string result=Ds4Driver.Find(target,true,true);
                Log("winusb.inf WINUSB: "+result);
                if(result!="Installed" && result!="Reboot required") throw new IOException(result);
                if(result=="Reboot required" || Ds4.NeedsRestart(target.Id))
                    UsbHub.CyclePort(target.Id,target.Location,Log);
                Await(target,true);
                Archive.Record(archivePath,target,Log);
                (archivedUsbs, archivedHids) = Archive.LoadForThisMachine(archivePath);
                CloakLiveHids(archivedHids, $"archive {target.Id}");
            }
            // Pre-arm unplugged phantom USB targets from archive so plug-in binds WINUSB in 0ms
            PreArmArchivedPhantoms(archivedUsbs);

            if(StopRequested()) outcome=6;
            else
            {
                var timer=Stopwatch.StartNew();
                long switchBonusMs=0;
                outcome=0;
                var startupList = new List<WaitHandle> { ready, stop, studioWait, pnpWatch.Signal };
                if (localStop != null) startupList.Add(localStop);
                if (rescan != null) startupList.Add(rescan);
                var startupHandles = startupList.ToArray();
                long startupBurstUntilMs = 0;
                while(!studio.HasExited)
                {
                    int remaining=(int)(20000 + switchBonusMs - timer.ElapsedMilliseconds);
                    if(remaining<=0){Log("First frame missing, timeout; rolling back.");outcome=5;break;}
                    int waitSlice = timer.ElapsedMilliseconds < startupBurstUntilMs ? 100 : 250;
                    int hit=WaitHandle.WaitAny(startupHandles,Math.Min(remaining,waitSlice));
                    bool hotplugEvent = false;
                    if (hit != WaitHandle.WaitTimeout)
                    {
                        var triggered = startupHandles[hit];
                        if (ReferenceEquals(triggered, ready)) break;
                        if (ReferenceEquals(triggered, stop) || ReferenceEquals(triggered, localStop) || ReferenceEquals(triggered, studioWait) || studio.HasExited)
                        {
                            outcome = 6;
                            break;
                        }
                        hotplugEvent = ReferenceEquals(triggered, pnpWatch.Signal) || ReferenceEquals(triggered, rescan);
                    }
                    if(hotplugEvent || activeTarget==null)
                    {
                        if(hotplugEvent) startupBurstUntilMs = timer.ElapsedMilliseconds + 5000;
                        long beforeSwitch = timer.ElapsedMilliseconds;
                        try
                        {
                            if(TryAutoShieldHotplug())
                                startupBurstUntilMs = Math.Max(startupBurstUntilMs, timer.ElapsedMilliseconds + 5000);
                        }
                        catch(Exception e) { Log("startup hot-plug auto-shield error: "+e.Message); }
                        long elapsedSwitch = timer.ElapsedMilliseconds - beforeSwitch;
                        if(elapsedSwitch > 250) switchBonusMs += elapsedSwitch;
                    }
                }

                var loopClock = Stopwatch.StartNew();
                long burstUntilMs = activeTarget == null ? 1000 : 0;
                var leaseList = new List<WaitHandle> { stop, studioWait, pnpWatch.Signal };
                if (localStop != null) leaseList.Add(localStop);
                if (rescan != null) leaseList.Add(rescan);
                var leaseHandles = leaseList.ToArray();
                while(outcome==0 && !studio.HasExited)
                {
                    bool inBurst = loopClock.ElapsedMilliseconds < burstUntilMs;
                    int waitMs = inBurst ? 100 : 2500;
                    int hit = WaitHandle.WaitAny(leaseHandles, waitMs);
                    if (hit != WaitHandle.WaitTimeout)
                    {
                        var triggered = leaseHandles[hit];
                        if (ReferenceEquals(triggered, stop) || ReferenceEquals(triggered, localStop) || ReferenceEquals(triggered, studioWait) || studio.HasExited)
                            break;
                        if (ReferenceEquals(triggered, pnpWatch.Signal) || ReferenceEquals(triggered, rescan))
                            burstUntilMs = loopClock.ElapsedMilliseconds + 5000;
                    }
                    try
                    {
                        if(TryAutoShieldHotplug())
                            burstUntilMs = Math.Max(burstUntilMs, loopClock.ElapsedMilliseconds + 5000);
                        else if(activeTarget!=null && hit==WaitHandle.WaitTimeout)
                            burstUntilMs = 0;
                    }
                    catch(Exception e) { Log("hot-plug auto-shield error: "+e.Message); }
                }
            }
        }
        catch(Exception e){Log("take failed, rolling back: "+e);Console.Error.WriteLine(e.Message);}
        finally
        {
            RecoverHidHide("gih-release", hidHide); // ScrubCleanSlate retries below.
            foreach(var t in takenTargets)
            {
                if(Ds4.IsPresent(t.Id))
                {
                    if(Restore(t, archivePath)!=0) outcome=3;
                }
                else
                {
                    if(!Ds4.RestoreOffline(t,Log)) outcome=3;
                }
            }
            if (ScrubCleanSlate(archivePath, "gih-teardown") != 0)
                outcome = 3;
        }
        return outcome;
    }
    static bool IsVirtualRelayHid(string hid)
    {
        if (string.IsNullOrWhiteSpace(hid)) return true;
        string up = hid.Trim().ToUpperInvariant();
        return !up.StartsWith(@"HID\", StringComparison.Ordinal)
            || up.Contains("C1EA054CD4A1", StringComparison.Ordinal)
            || up.Contains("A1D44C05EAC1", StringComparison.Ordinal)
            || up.Contains("GIHSRCDS4", StringComparison.Ordinal)
            || up.Contains("020BF619A50", StringComparison.Ordinal)
            || up.Contains("A5FA9CCF920", StringComparison.Ordinal)
            || up.Contains("A5FE9CCF920", StringComparison.Ordinal)
            || up.Contains("E5570", StringComparison.Ordinal)
            || up.Contains("E55E0", StringComparison.Ordinal)
            || up.Contains("VIIPER", StringComparison.Ordinal)
            || Physical.IsVirtualText(up);
    }
    static int TakeHidHideOnly(int pid, List<string> allowExes, string? knownDevicesPath)
    {
        using var studio = Process.GetProcessById(pid);
        var studioUserSid = ConfirmStudio(studio);
        var readyHandle = OpenEventW(0x00100000, false, @"Local\SISR.GIH.Ready." + pid);
        if (readyHandle.IsInvalid)
            throw new IOException("需要 Studio 创建未触发的采集确认事件");
        using var ready = new ManualResetEvent(false) { SafeWaitHandle = readyHandle };
        if (ready.WaitOne(0))
            ready.Reset();
        using var stop = new EventWaitHandle(false, EventResetMode.ManualReset, Stop, out _);
        stop.Reset();
        using var localStop = OpenOrCreateLocalStopEvent(pid, studioUserSid);
        localStop?.Reset();
        using var rescan = OpenOrCreateRescanEvent(pid, studioUserSid);
        using var studioWait = new ManualResetEvent(false)
        {
            SafeWaitHandle = new SafeWaitHandle(studio.SafeHandle.DangerousGetHandle(), ownsHandle: false)
        };
        using var pnpWatch = new PnpWatch(Log);

        string archivePath = string.IsNullOrWhiteSpace(knownDevicesPath)
            ? Path.Combine(AppContext.BaseDirectory, "Data", "gih_known_devices.json")
            : knownDevicesPath;

        if (ScrubCleanSlate(archivePath, "hidhide-pre-take") != 0)
            return 3;

        HidHideSession? hidHide = null;
        int outcome = 1;
        bool StopRequested() => stop.WaitOne(0) || (localStop != null && localStop.WaitOne(0)) || studio.HasExited;

        void SyncPhysicalCloak(string reason)
        {
            var (_, archivedHids) = Archive.LoadForThisMachine(archivePath);
            var liveHids = Ds4.CollectPhysicalGamepadHids();
            var targets = archivedHids.Concat(liveHids)
                .Where(h => !IsVirtualRelayHid(h))
                .Select(h => h.Trim().ToUpperInvariant())
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .ToList();
            if (targets.Count == 0 || allowExes.Count == 0) return;
            if (hidHide != null)
            {
                int added = hidHide.AddCloakedHids(targets);
                if (added > 0)
                    Log($"HidHide-only blacklist updated ({reason}): +{added}");
            }
            else
            {
                hidHide = HidHideSession.Apply(targets, allowExes);
                Log($"HidHide-only applied ({reason}): cloakCount={targets.Count} allow={string.Join(",", allowExes)}");
            }
        }

        try
        {
            ConfirmStudio(studio);
            if (StopRequested()) return 6;
            SyncPhysicalCloak("initial");
            if (hidHide != null)
            {
                // Drop any pre-existing Steam open handle on connected USB gamepads while keeping native HidUsb.
                Ds4.BounceConnectedUsbGamepadsForHidHide(Log);
                SyncPhysicalCloak("post-bounce");
            }

            var timer = Stopwatch.StartNew();
            outcome = 0;
            var startupList = new List<WaitHandle> { ready, stop, studioWait, pnpWatch.Signal };
            if (localStop != null) startupList.Add(localStop);
            if (rescan != null) startupList.Add(rescan);
            var startupHandles = startupList.ToArray();
            while (!studio.HasExited)
            {
                int remaining = (int)(20000 - timer.ElapsedMilliseconds);
                if (remaining <= 0) { Log("HidHide-only startup confirmation timeout."); outcome = 5; break; }
                int hit = WaitHandle.WaitAny(startupHandles, Math.Min(remaining, 200));
                if (hit != WaitHandle.WaitTimeout)
                {
                    var triggered = startupHandles[hit];
                    if (ReferenceEquals(triggered, ready)) break;
                    if (ReferenceEquals(triggered, stop) || ReferenceEquals(triggered, localStop) || ReferenceEquals(triggered, studioWait) || studio.HasExited)
                    {
                        outcome = 6;
                        break;
                    }
                    if (ReferenceEquals(triggered, pnpWatch.Signal) || ReferenceEquals(triggered, rescan))
                    {
                        try { SyncPhysicalCloak("startup-hotplug"); }
                        catch (Exception e) { Log("HidHide-only startup hotplug error: " + e.Message); }
                    }
                }
            }

            var loopClock = Stopwatch.StartNew();
            long burstUntilMs = 1500;
            var leaseList = new List<WaitHandle> { stop, studioWait, pnpWatch.Signal };
            if (localStop != null) leaseList.Add(localStop);
            if (rescan != null) leaseList.Add(rescan);
            var leaseHandles = leaseList.ToArray();
            while (outcome == 0 && !studio.HasExited)
            {
                int waitMs = loopClock.ElapsedMilliseconds < burstUntilMs ? 100 : 2000;
                int hit = WaitHandle.WaitAny(leaseHandles, waitMs);
                if (hit != WaitHandle.WaitTimeout)
                {
                    var triggered = leaseHandles[hit];
                    if (ReferenceEquals(triggered, stop) || ReferenceEquals(triggered, localStop) || ReferenceEquals(triggered, studioWait) || studio.HasExited)
                        break;
                    if (ReferenceEquals(triggered, pnpWatch.Signal) || ReferenceEquals(triggered, rescan))
                        burstUntilMs = loopClock.ElapsedMilliseconds + 4000;
                }
                try { SyncPhysicalCloak("hotplug"); }
                catch (Exception e) { Log("HidHide-only hotplug error: " + e.Message); }
            }
        }
        catch (Exception e)
        {
            Log("HidHide-only take failed: " + e);
            Console.Error.WriteLine(e.Message);
            outcome = 1;
        }
        finally
        {
            if (RecoverHidHide("hidhide-teardown", hidHide) != 0) outcome = 3;
        }
        return outcome;
    }
    static void SignalAllStopEvents(int? targetPid = null)
    {
        try
        {
            if (EventWaitHandle.TryOpenExisting(Stop, out var gStop))
                using (gStop) gStop.Set();
        }
        catch { }
        if (targetPid is > 0)
        {
            try
            {
                if (EventWaitHandle.TryOpenExisting(@"Local\SISR.GIH.Stop." + targetPid.Value, out var lStop))
                    using (lStop) lStop.Set();
            }
            catch { }
        }
    }
    static int Run(string[] args)
    {
        if(args is ["--check"]) {Inspect(readOnly:true); return 0;}
        if(!Admin) return 2;
        int? targetPid = args.Length >= 2 && args[0] == "--take" && int.TryParse(args[1], out int p) && p > 0 ? p : null;
        bool canPreempt = args is ["--restore"] || targetPid.HasValue;
        using var gate=new Mutex(false,Gate);
        if(!Lock(gate,0))
        {
            if(!canPreempt) return 4;
            // Preempt any active or retiring lease cleanly and wait for its teardown.
            for(int i=0;i<150;i++)
            {
                SignalAllStopEvents(targetPid);
                if(Lock(gate,200)) break;
                if(i==149) return 4;
            }
        }
        try {
            if(args is ["--restore"])return Restore();
            if(args.Length>=2 && args[0]=="--take" && int.TryParse(args[1],out int pid) && pid>0)
            {
                var cloakHids=new List<string>();
                var allowExes=new List<string>();
                bool allowUnplugged=false;
                bool hidHideOnly=false;
                string? knownDevicesPath=null;
                for(int i=2;i<args.Length;i++)
                {
                    if(args[i]=="--cloak-hid" && i+1<args.Length) cloakHids.Add(args[++i]);
                    else if(args[i]=="--allow-exe" && i+1<args.Length) allowExes.Add(args[++i]);
                    else if(args[i]=="--known-devices" && i+1<args.Length) knownDevicesPath=args[++i];
                    else if(args[i]=="--allow-unplugged") allowUnplugged=true;
                    else if(args[i]=="--hidhide-only") hidHideOnly=true;
                    else return 1;
                }
                if(hidHideOnly)
                    return TakeHidHideOnly(pid,allowExes,knownDevicesPath);
                return Take(pid,cloakHids,allowExes,allowUnplugged,knownDevicesPath);
            }
            return 1;
        } finally {gate.ReleaseMutex();}
    }
    static int Manual()
    {
        if(MessageBoxW(0,"停止 GIH 直读并恢复本工具接管的 USB DS4 至 Microsoft HidUsb？\n请将手柄连接至接管时的同一端口。","GIH · 恢复实体手柄",0x124)!=6) return 6;
        int code;
        try {
            if(Admin) code=Run(["--restore"]);
            else {
                using var child=Process.Start(new ProcessStartInfo(Environment.ProcessPath!,"--restore"){
                    Verb="runas",UseShellExecute=true,WindowStyle=ProcessWindowStyle.Hidden})!;
                child.WaitForExit();
                code=child.ExitCode;
            }
        } catch(Exception e){Console.Error.WriteLine(e.Message);code=1;}
        MessageBoxW(0,code==0?"已确认 USB DS4 正在使用 Microsoft HidUsb。":
            $"未能确认恢复（{code}）。请检查管理员权限和原 USB 端口，关闭占用手柄的程序后重试。\n日志：{LogPath}","GIH · 恢复实体手柄",code==0?64u:16u);
        return code;
    }
    static int Main(string[] args)
    {
        bool check=args is ["--check"];
        try {
            int code=args.Length==0?Manual():Run(args);
            if(!check)Log($"command={args.FirstOrDefault()??"manual"} exit={code}");
            return code;
        }
        catch(Exception e){if(!check)Log(e.ToString());Console.Error.WriteLine(e.Message);return 1;}
    }
}
