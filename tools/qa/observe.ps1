param(
    [switch]$HoldNative,
    [ValidateRange(1,86400)][int]$Seconds=30,
    [string]$Log=(Join-Path $PSScriptRoot 'observe.jsonl')
)
$ErrorActionPreference='Stop'
if (-not ('GihReadOnly' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class GihReadOnly {
    [StructLayout(LayoutKind.Sequential)] struct Raw { public IntPtr dev; public uint type; }
    [StructLayout(LayoutKind.Sequential)] struct State {
        public uint packet; public ushort mask; public byte lt,rt; public short lx,ly,rx,ry;
    }
    [DllImport("user32")] static extern uint GetRawInputDeviceList([Out] Raw[] entries, ref uint size, int stride);
    [DllImport("user32",EntryPoint="GetRawInputDeviceInfoW")] static extern uint Info(IntPtr dev,uint cmd,[In,Out] uint[] data,ref uint n);
    [DllImport("user32",EntryPoint="GetRawInputDeviceInfoW",CharSet=CharSet.Unicode)] static extern uint Name(IntPtr dev,uint cmd,StringBuilder path,ref uint n);
    [DllImport("xinput1_4")] static extern uint XInputGetState(uint i, out State s);
    const string cm="cfgmgr32";
    [DllImport(cm,CharSet=CharSet.Unicode)] static extern int CM_Get_Device_ID_ListW(string filter,[Out] char[] buffer,int size,uint flags);
    [DllImport(cm,CharSet=CharSet.Unicode)] static extern int CM_Locate_DevNodeW(out uint node,string id,uint flags);
    [DllImport(cm)] static extern int CM_Get_Parent(out uint parent,uint node,uint flags);
    [DllImport(cm,CharSet=CharSet.Unicode)] static extern int CM_Get_Device_IDW(uint node,StringBuilder id,int size,uint flags);
    [DllImport(cm,CharSet=CharSet.Unicode)] static extern int CM_Get_DevNode_Registry_PropertyW(uint node,int key,out uint type,[Out] byte[] value,ref int size,int flags);
    [DllImport(cm)] static extern int CM_Get_DevNode_Status(out uint state,out uint problem,uint node,int flags);
    const string prefix=@"USB\VID_054C&PID_09CC\";
    static string Property(uint node,int key) {
        var buf=new byte[4096]; int size=buf.Length; uint type;
        if(CM_Get_DevNode_Registry_PropertyW(node,key,out type,buf,ref size,0)!=0) return "?";
        return Encoding.Unicode.GetString(buf,0,size).TrimEnd('\0').ToUpperInvariant();
    }
    public static void MonitorService(string id,string log,int seconds){
        var worker=new System.Threading.Thread(()=>{
            var clock=System.Diagnostics.Stopwatch.StartNew();
            string previous="";
            while(clock.Elapsed.TotalSeconds<seconds){
                try{
                    uint dev,state,problem;
                    string label="absent";
                    if(CM_Locate_DevNodeW(out dev,id,0)==0 && CM_Get_DevNode_Status(out state,out problem,dev,0)==0)
                        label=Property(dev,5)+" "+(state&8)+" "+problem;
                    if(label!=previous){
                        System.IO.File.AppendAllText(log,System.Diagnostics.Stopwatch.GetTimestamp()+" "+label+"\n");
                        previous=label;
                    }
                }catch(Exception){return;}
                System.Threading.Thread.Sleep(10);
            }
        });
        worker.IsBackground=true;
        worker.Start();
    }
    static string Origin(string id) {
        uint node;
        if(CM_Locate_DevNodeW(out node,id,0)!=0) return "unknown";
        bool ds4=id.StartsWith(prefix),hub=false;
        for(int i=0;i<20;i++){
            uint p;
            var b=new StringBuilder(512);
            if(CM_Get_Parent(out p,node,0)!=0 || CM_Get_Device_IDW(p,b,b.Capacity,0)!=0) break;
            node=p;
            string name=b.ToString().ToUpperInvariant();
            ds4|=name.StartsWith(prefix);
            if(name.StartsWith(@"ROOT\USB\") && Property(node,2).Contains(@"ROOT\USBIP_WIN2\UDE")) return "virtual-usbip";
            if(name.StartsWith(@"ROOT\") || name.StartsWith(@"SWD\") || name.Contains("VIGEM") || name.Contains("VIIPER")) return "virtual-other";
            if(name.StartsWith(@"PCI\")) return ds4 && hub ? "physical-ds4":"physical-other";
            hub|=name.StartsWith(@"USB\ROOT_HUB");
        }
        return "unknown";
    }
    // Try a bounded, shared read of the mapped Xbox only. Never hold the
    // physical HID collection open during a switch.
    static int ReadMapped(string path) {
        try {
            using(var h=System.IO.File.OpenHandle(path,System.IO.FileMode.Open,System.IO.FileAccess.Read,
                  System.IO.FileShare.ReadWrite | System.IO.FileShare.Delete,System.IO.FileOptions.Asynchronous))
            using(var f=new System.IO.FileStream(h,System.IO.FileAccess.Read,4096,true))
            using(var cancel=new System.Threading.CancellationTokenSource(120)) {
                return f.ReadAsync(new byte[1024],0,1024,cancel.Token).GetAwaiter().GetResult();
            }
        } catch(OperationCanceledException) {return -1460;} catch(Exception ex){return -(ex.HResult & 0xffff);}
    }
    static long packets,failed,lastTicks;
    static int ended;
    public static object NativeStats(){
        return new {packets=System.Threading.Interlocked.Read(ref packets),
            failures=System.Threading.Interlocked.Read(ref failed),
            lastUtcTicks=System.Threading.Interlocked.Read(ref lastTicks),
            ended=System.Threading.Volatile.Read(ref ended)};
    }
    // Open the physical HID once. Never reconnect, even after PnP restoration.
    public static async System.Threading.Tasks.Task Hold(string path,int seconds){
        using var handle=System.IO.File.OpenHandle(path,System.IO.FileMode.Open,System.IO.FileAccess.Read,
            System.IO.FileShare.ReadWrite|System.IO.FileShare.Delete,System.IO.FileOptions.Asynchronous);
        using var stream=new System.IO.FileStream(handle,System.IO.FileAccess.Read,1,true);
        using var limit=new System.Threading.CancellationTokenSource(seconds*1000);
        byte[] report=new byte[64];
        try {
            while(!limit.IsCancellationRequested){
                try {
                    int n=await stream.ReadAsync(report,0,64,limit.Token).ConfigureAwait(false);
                    if(n==64 && report[0]==1){
                        System.Threading.Interlocked.Exchange(ref lastTicks,DateTime.UtcNow.Ticks);
                        System.Threading.Interlocked.Increment(ref packets);
                        continue;
                    }
                } catch(System.IO.IOException) {} catch(UnauthorizedAccessException) {}
                System.Threading.Interlocked.Increment(ref failed);
                await System.Threading.Tasks.Task.Delay(100,limit.Token).ConfigureAwait(false);
            }
        } catch(OperationCanceledException) { }
        finally { System.Threading.Volatile.Write(ref ended,1); }
    }
    public static object[] RawPads() {
        var result=new List<object>();
        Raw[] devices=new Raw[4096]; uint size=(uint)devices.Length;
        uint count=GetRawInputDeviceList(devices,ref size,Marshal.SizeOf(typeof(Raw)));
        if(count>size || count>devices.Length) throw new InvalidOperationException("Raw inventory unavailable");
        for(int i=0;i<count;i++){
            if(devices[i].type!=2) continue;
            uint[] info=new uint[8]; uint length=info[0]=32;
            if(Info(devices[i].dev,0x2000000b,info,ref length)==uint.MaxValue) throw new InvalidOperationException("Raw inventory changed");
            if(info[5]!=0x50001 && info[5]!=0x40001)continue;
            StringBuilder path=new StringBuilder(2048); length=2048;
            if(Name(devices[i].dev,0x20000007,path,ref length)>=2048) throw new InvalidOperationException("Raw path unavailable");
            var text=path.ToString(); var parts=text.Split('#');
            string id=parts.Length==4 && parts[0].Length>=4 ? (parts[0].Substring(4)+"\\"+parts[1]+"\\"+parts[2]).ToUpperInvariant():"";
            string origin=Origin(id);
            int? mappedBytes=origin=="virtual-usbip" && ((info[2]==0x54c && info[3]==0x9cc) || (info[2]==0x45e && info[3]==0x28e) || (info[2]==0x57e && info[3]==0x2069)) ? (int?)ReadMapped(text) : null;
            result.Add(new {origin,mappedBytes,path=text,vid=info[2].ToString("X4"),pid=info[3].ToString("X4")});
        }
        return result.ToArray();
    }
    [DllImport(cm,CharSet=CharSet.Unicode,ExactSpelling=true)]
    static extern int CM_Get_Device_Interface_ListW(ref Guid guid,string id,[Out] char[] list,int capacity,uint flags);
    [DllImport("kernel32",CharSet=CharSet.Unicode,SetLastError=true,ExactSpelling=true)]
    static extern Microsoft.Win32.SafeHandles.SafeFileHandle CreateFileW(string path,uint access,uint share,IntPtr sa,uint creation,uint flags,IntPtr template);
    // Test open permissions only. No USB transfers and no control requests.
    static int ProbeOpen(string path,uint access){
        using(var file=CreateFileW(path,access,7,IntPtr.Zero,3,0x40000000,IntPtr.Zero)){
            int error=Marshal.GetLastWin32Error();
            return file.IsInvalid ? error : 0;
        }
    }
    public static object ProbeAccess(string id){
        Guid guid=new Guid("3a054f76-7285-4cf3-a363-320d32ecba18");
        char[] list=new char[65536];
        if(!id.StartsWith(prefix) || CM_Get_Device_Interface_ListW(ref guid,id,list,list.Length,0)!=0)
            throw new InvalidOperationException("Cannot enumerate GIH");
        var paths=new string(list).Split(new[]{'\0'},StringSplitOptions.RemoveEmptyEntries);
        if(paths.Length!=1 || !paths[0].StartsWith(@"\\?\"+id.Replace('\\','#')+"#",StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Missing or ambiguous GIH path");
        return new {read=ProbeOpen(paths[0],0x80000000),readWrite=ProbeOpen(paths[0],0xc0000000)};
    }
    public static object[] Pnp() {
        var result=new List<object>(); char[] ids=new char[524288];
        if(CM_Get_Device_ID_ListW("USB",ids,ids.Length,0x101)!=0)throw new InvalidOperationException("PnP inventory failed");
        foreach(string s in new string(ids).Split(new[]{'\0'},StringSplitOptions.RemoveEmptyEntries)){
            var id=s.ToUpperInvariant();
            if(!id.StartsWith(prefix))continue;
            uint node,state,problem;
            if(CM_Locate_DevNodeW(out node,id,0)!=0 || CM_Get_DevNode_Status(out state,out problem,node,0)!=0)throw new InvalidOperationException("PnP changed");
            result.Add(new {id,origin=Origin(id),service=Property(node,5),started=(state&8)!=0,problem});
        }
        return result.ToArray();
    }
    public static object[] Xinput() {
        var result=new List<object>();
        for(uint i=0;i<4;i++){
            State s;
            uint err=XInputGetState(i,out s);
            if(err==0)result.Add(new {index=i,mask="0x"+s.mask.ToString("X4"),packet=s.packet,lt=s.lt,rt=s.rt,lx=s.lx,ly=s.ly,rx=s.rx,ry=s.ry});
            else if(err!=1167)result.Add(new {index=i,error=err});
        }
        return result.ToArray();
    }
}
'@
}
$principal=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
$isElevated=$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if($HoldNative){
    $physical=@([GihReadOnly]::RawPads() | Where-Object origin -eq 'physical-ds4')
    if($physical.Count -ne 1){throw 'Expected a single physical DS4'}
    $held=[GihReadOnly]::Hold($physical[0].path,$Seconds)
}
$timer=[Diagnostics.Stopwatch]::StartNew()
$utf8=[Text.UTF8Encoding]::new($false)
$path=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Log)
$initial=@([GihReadOnly]::Pnp() | Where-Object origin -eq "physical-ds4")
if($initial.Count -eq 1){[GihReadOnly]::MonitorService($initial[0].id,"$path.service",$Seconds)}
for($i=0;$i -lt $Seconds;$i++) {
    $row=[ordered]@{admin=$isElevated;observerPid=$PID;at=[DateTimeOffset]::Now.ToString('o');elapsedMs=$timer.ElapsedMilliseconds}
    if($HoldNative){
        if($held.IsFaulted){throw $held.Exception}
        $row.held=[GihReadOnly]::NativeStats()
    }
    try {$row.raw=[GihReadOnly]::RawPads(); $row.physicalRaw=@($row.raw | Where-Object origin -eq 'physical-ds4').Count} catch {$row.rawError=$_.Exception.Message}
    try {$row.xinput=[GihReadOnly]::Xinput()} catch {$row.xinputError=$_.Exception.Message}
    try {$row.pnp=[GihReadOnly]::Pnp()} catch {$row.pnpError=$_.Exception.Message}
    $source=@($row.pnp | Where-Object origin -eq "physical-ds4")
    if(($row.xinput.Count -eq 1 -or ($row.raw.Count -eq 1 -and $row.raw[0].origin -eq "virtual-usbip" -and $row.raw[0].pid -in @("2069","09CC"))) -and $source.Count -eq 1 -and $source[0].origin -eq 'physical-ds4' -and $source[0].service -eq 'WINUSB' -and $source[0].started){
        try {$row.external=[GihReadOnly]::ProbeAccess($source[0].id)} catch {$row.externalError=$_.Exception.Message}
    }
    [IO.File]::AppendAllText($path,($row | ConvertTo-Json -Depth 6 -Compress)+[Environment]::NewLine,$utf8)
    $delay=($i+1)*1000-$timer.ElapsedMilliseconds
    if($delay -gt 0){Start-Sleep -Milliseconds $delay}
}
