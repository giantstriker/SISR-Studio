using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

sealed class Receiver:NativeWindow {
    [StructLayout(LayoutKind.Sequential)]
    struct Registration { public ushort page,usage; public uint flags; public nint target; }
    [StructLayout(LayoutKind.Sequential)]
    struct Header { public uint type,size; public nint source, param; }
    [DllImport("user32",SetLastError=true)] static extern bool RegisterRawInputDevices(Registration[] d,uint count,int stride);
    [DllImport("user32")] static extern uint GetRawInputData(nint input,uint command,out Header header,ref uint size,uint headerSize);
    [DllImport("user32",EntryPoint="GetRawInputDeviceInfoW",CharSet=CharSet.Unicode)] static extern uint Info(nint dev,uint cmd,StringBuilder path,ref uint n);
    [DllImport("cfgmgr32",CharSet=CharSet.Unicode)] static extern int CM_Locate_DevNodeW(out uint node,string id,uint flags);
    [DllImport("cfgmgr32")] static extern int CM_Get_Parent(out uint parent,uint node,uint flags);
    [DllImport("cfgmgr32",CharSet=CharSet.Unicode)] static extern int CM_Get_Device_IDW(uint node,StringBuilder id,int size,uint flags);
    readonly Dictionary<nint,int> cache=new();
    readonly HashSet<string> loggedDevices=new(StringComparer.OrdinalIgnoreCase);
    readonly string devicesLogPath;
    readonly int[] bins=new int[5];
    [DllImport("cfgmgr32",CharSet=CharSet.Unicode)]
    static extern int CM_Get_DevNode_Registry_PropertyW(uint node,int key,out uint type,[Out] byte[] value,ref int size,int flags);
    static bool UsbIp(uint node){
        byte[] data=new byte[4096];
        int size=data.Length;
        return CM_Get_DevNode_Registry_PropertyW(node,2,out _,data,ref size,0)==0 &&
            Encoding.Unicode.GetString(data,0,size).Split('\0').Any(id=>id.Equals(@"ROOT\USBIP_WIN2\UDE",StringComparison.OrdinalIgnoreCase));
    }
    int errors;
    readonly StringBuilder edges=new();
    int source=-1;
    long lastTick;
    void Track(int bin){
        long tick=Stopwatch.GetTimestamp();
        if(bin!=source){
            edges.AppendLine($"{lastTick} {tick} {bin} {Stopwatch.Frequency}");
            source=bin;
        }
        lastTick=tick;
    }
    static string JsonEsc(string s)=>s.Replace("\\","\\\\").Replace("\"","\\\"");
    void LogDevice(nint dev, string path, List<string> ancestors, int bin){
        string key=$"{dev:X}|{path}";
        if(!loggedDevices.Add(key)) return;
        string anc=string.Join(",",ancestors.Select(a=>$"\"{JsonEsc(a)}\""));
        File.AppendAllText(devicesLogPath,$"{{\"utc\":\"{DateTimeOffset.Now:O}\",\"qpc\":{Stopwatch.GetTimestamp()},\"handle\":\"0x{dev:X}\",\"bin\":{bin},\"path\":\"{JsonEsc(path)}\",\"ancestors\":[{anc}]}}\n");
    }
    int Identify(nint dev){
        StringBuilder buf=new(2048);
        uint length=2048;
        if(Info(dev,0x20000007,buf,ref length)>=2048){
            LogDevice(dev,"<error>",new List<string>(),2);
            return 2;
        }
        string rawPath=buf.ToString();
        var ancestors=new List<string>();
        int bin=2;
        var p=rawPath.ToUpperInvariant().Split('#');
        if(p.Length==4 && p[0]==@"\\?\HID"){
            bool xbox=(p[1]+"&").StartsWith("VID_045E&PID_028E&");
            bool ns=(p[1]+"&").StartsWith("VID_057E&PID_2069&");
            bool ds4=(p[1]+"&").StartsWith("VID_054C&PID_09CC&");
            if((xbox || ns || ds4) && CM_Locate_DevNodeW(out uint node,@"HID\"+p[1]+@"\"+p[2],0)==0){
                bool hub=false, matchingUsb=false;
                string vid=ns ? @"USB\VID_057E&PID_2069\" : xbox ? @"USB\VID_045E&PID_028E\" : @"USB\VID_054C&PID_09CC\";
                for(int i=0;i<20;i++){
                    if(CM_Get_Parent(out var parent,node,0)!=0 || CM_Get_Device_IDW(parent,buf,2048,0)!=0) break;
                    node=parent;
                    var id=buf.ToString().ToUpperInvariant();
                    ancestors.Add(id);
                    matchingUsb|=id.StartsWith(vid);
                    if(id.StartsWith(@"ROOT\")){
                        bin=matchingUsb && id.StartsWith(@"ROOT\USB\") && UsbIp(node) ? (xbox?1:ns?4:3) : 2;
                        break;
                    }
                    if(id.StartsWith(@"PCI\")){
                        bin=matchingUsb && !xbox && !ns && hub ? 0 : 2;
                        break;
                    }
                    hub|=id.StartsWith(@"USB\ROOT_HUB");
                }
            }
        }
        LogDevice(dev,rawPath,ancestors,bin);
        return bin;
    }
    Receiver(string devicesPath){
        devicesLogPath=devicesPath;
        CreateHandle(new CreateParams{Parent=-3});
        var regs=new ushort[]{4,5}.Select(u=>new Registration{page=1,usage=u,flags=0x2100,target=Handle}).ToArray();
        if(!RegisterRawInputDevices(regs,2,Marshal.SizeOf<Registration>()))throw new System.ComponentModel.Win32Exception();
    }
    protected override void WndProc(ref Message m) {
        if(m.Msg==0xfe) cache.Clear();
        if(m.Msg==0xff){
            uint bytes=24;
            if(GetRawInputData(m.LParam,0x10000005,out var h,ref bytes,24)==24 && h.type==2){
                if(!cache.TryGetValue(h.source,out var bin))cache[h.source]=bin=Identify(h.source);
                Track(bin);
                bins[bin]++;
            }else errors++;
        }
        base.WndProc(ref m);
    }
    [StructLayout(LayoutKind.Sequential, Size=16)]
    struct PadState { public uint packet; public ushort buttons; }
    [DllImport("xinput1_4.dll")] static extern uint XInputGetState(uint slot,out PadState state);
    readonly int[] last={-1,-1,-1,-1};
    readonly long[] retry=new long[4];
    void PollButtons(long ms, string path){
        for(uint i=0;i<4;i++){
            if(ms<retry[i])continue;
            int mask=XInputGetState(i,out var state)==0?state.buttons:-1;
            if(mask<0)retry[i]=ms+5;
            if(mask==last[i])continue;
            File.AppendAllText(path,$"{DateTimeOffset.Now:O} {i} {mask}\n");
            last[i]=mask;
        }
    }
    [DllImport("user32")] static extern nint GetForegroundWindow();
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(nint hwnd,out uint pid);
    [DllImport("kernel32",SetLastError=true)] static extern nint OpenProcess(uint access,bool inherit,uint pid);
    [DllImport("kernel32",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool QueryFullProcessImageNameW(nint proc,uint flags,StringBuilder buf,ref uint size);
    [DllImport("kernel32")] static extern bool CloseHandle(nint h);
    static string ProcessExeName(uint pid){
        if(pid==0) return "";
        nint h=OpenProcess(0x1000,false,pid);
        if(h==0) return "";
        try{
            var sb=new StringBuilder(512);
            uint len=(uint)sb.Capacity;
            if(QueryFullProcessImageNameW(h,0,sb,ref len)) return Path.GetFileName(sb.ToString());
            return "";
        }finally{CloseHandle(h);}
    }
    [STAThread] static void Main(string[] args){
        if((args.Length!=2 && args.Length!=3) || !int.TryParse(args[0],out var seconds) || seconds<1 || seconds>240)return;
        using var panel=new Form{Text="SISR Studio • Raw Input 诊断",Width=480,Height=175,StartPosition=FormStartPosition.CenterScreen};
        var label=new Label{Dock=DockStyle.Fill,TextAlign=System.Drawing.ContentAlignment.MiddleCenter,Font=new System.Drawing.Font("Microsoft YaHei UI",12),Text="等待手柄报告…"};
        panel.Controls.Add(label);
        if(args.Length==3 && args[2]=="--panel") {panel.Show();panel.Activate();}
        using var identity=System.Security.Principal.WindowsIdentity.GetCurrent();
        bool elevated=new System.Security.Principal.WindowsPrincipal(identity).IsInRole(System.Security.Principal.WindowsBuiltInRole.Administrator);
        File.WriteAllText(args[1]+".role",$"{Environment.ProcessId} {elevated}");
        long qpcAnchor=Stopwatch.GetTimestamp();
        string utcAnchor=DateTimeOffset.Now.ToString("O");
        File.WriteAllText(args[1]+".meta",$"{{\"pid\":{Environment.ProcessId},\"elevated\":{(elevated?"true":"false")},\"qpc_anchor\":{qpcAnchor},\"qpc_freq\":{Stopwatch.Frequency},\"utc_anchor\":\"{utcAnchor}\"}}\n");
        var devicesPath=args[1]+".devices";
        File.WriteAllText(devicesPath,"");
        var reader=new Receiver(devicesPath);
        var buttons=args[1]+".buttons";
        File.WriteAllText(buttons,"");
        var sw=Stopwatch.StartNew();
        using var timeout=new System.Threading.Timer(_=>Environment.Exit(2),null,seconds*1000+1000,Timeout.Infinite);
        try{
            for(int i=1;i<=seconds;i++){
                while(sw.ElapsedMilliseconds<i*1000){
                    Application.DoEvents();
                    reader.PollButtons(sw.ElapsedMilliseconds,buttons);
                    Thread.Sleep(1);
                }
                File.AppendAllText(args[1],$"{DateTimeOffset.Now:O} physicalDS4={reader.bins[0]} xbox360={reader.bins[1]} ns={reader.bins[4]} virtualDS4={reader.bins[3]} unknown={reader.bins[2]} errors={reader.errors}\n");
                if(panel.Visible)label.Text=$"每秒 Raw Input 消息   ·   剩余 {seconds-i} 秒\n实体 DS4    {reader.bins[0]}     虚拟 Xbox    {reader.bins[1]}\n可操作摇杆或按键。关闭窗口隐藏面板。";
                GetWindowThreadProcessId(GetForegroundWindow(),out uint pid);
                string exe=ProcessExeName(pid);
                File.AppendAllText(args[1]+".focus",$"{DateTimeOffset.Now:O} focus={panel.ContainsFocus} pid={pid} exe={exe}\n");
                if(reader.edges.Length>0){
                    File.AppendAllText(args[1]+".edges",reader.edges.ToString());
                    reader.edges.Clear();
                }
                reader.cache.Clear(); Array.Clear(reader.bins); reader.errors=0;
            }
        }finally{reader.DestroyHandle();}
    }
}
