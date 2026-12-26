using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;
using GIH.SDK;

record Node(string Id,string Class,string Service,string Hardware,string Compatible,Guid Container,string Parent)
{
    public string Kind => Class=="KEYBOARD" || Service=="KBDHID" || Hardware.Contains("SYSTEM_KEYBOARD") || Hardware.Contains("UP:0001_U:0006") ? "Keyboard" :
        Class=="MOUSE" || Service=="MOUHID" || Hardware.Contains("SYSTEM_MOUSE") || Hardware.Contains("UP:0001_U:0002") ? "Mouse" :
        Hardware.Contains("SYSTEM_GAME") || Hardware.Contains("UP:0001_U:0005") || Hardware.Contains("UP:0001_U:0004") ? "Game" : "Other";
}
record Decision(string Id,string Kind,string Reason,Snapshot? Candidate=null,string? Path=null);
static class Devices
{
    const string C="cfgmgr32.dll";
    [DllImport(C,CharSet=CharSet.Unicode)] static extern int CM_Get_Device_ID_ListW(string? filter,[Out] char[] ids,int size,uint flags);
    [DllImport(C,CharSet=CharSet.Unicode)] static extern int CM_Locate_DevNodeW(out uint node,string id,uint flags);
    [DllImport(C)] static extern int CM_Get_Parent(out uint parent,uint node,uint flags);
    [DllImport(C,CharSet=CharSet.Unicode)] static extern int CM_Get_DevNode_Registry_PropertyW(uint node,int key,out uint type,byte[] data,ref int len,int flags);
    [StructLayout(LayoutKind.Sequential)] struct Key { public Guid Category; public uint Id; }
    [DllImport(C)] static extern int CM_Get_DevNode_PropertyW(uint node,ref Key key,out uint type,byte[] data,ref int len,int flags);
    [DllImport(C,CharSet=CharSet.Unicode)] static extern int CM_Get_Device_Interface_ListW(ref Guid guid,string device,[Out] char[] list,int size,int flags);
    [DllImport("kernel32",CharSet=CharSet.Unicode,SetLastError=true)] static extern SafeFileHandle CreateFileW(string path,uint access,uint share,nint security,uint mode,uint flags,nint template);
    [DllImport("hid")] static extern bool HidD_GetPreparsedData(SafeFileHandle handle,out nint data);
    [DllImport("hid")] static extern bool HidD_FreePreparsedData(nint data);
    [DllImport("hid")] static extern int HidP_GetCaps(nint data,[Out] ushort[] caps);

    internal static Dictionary<string,Node> Inventory()
    {
        char[] ids=new char[524288];
        if(CM_Get_Device_ID_ListW(null,ids,ids.Length,0x100)!=0) throw new IOException("Incomplete PnP list");
        var map=new Dictionary<uint,string>();
        foreach(var id in new string(ids).Split('\0',StringSplitOptions.RemoveEmptyEntries))
        {
            if(CM_Locate_DevNodeW(out uint dev,id,0)!=0) continue;
            map[dev]=id.ToUpperInvariant();
        }
        var nodes=new Dictionary<string,Node>();
        byte[] buf=new byte[16384];
        Key key=new(){Category=new("8c7ed206-3f8a-4827-b3ab-ae9e1faefc6c"),Id=2};
        foreach(var (dev,id) in map)
        {
            string Read(int k)
            {
                int n=buf.Length;
                return CM_Get_DevNode_Registry_PropertyW(dev,k,out _,buf,ref n,0)==0 ?
                    Encoding.Unicode.GetString(buf,0,n).TrimEnd('\0').ToUpperInvariant() : "";
            }
            int len=16;
            Guid container=CM_Get_DevNode_PropertyW(dev,ref key,out var type,buf,ref len,0)==0 && len==16 && type==13 ?
                new Guid(buf.AsSpan(0,16)) : Guid.Empty;
            string parent=CM_Get_Parent(out uint p,dev,0)==0 ? map.GetValueOrDefault(p,"") : "";
            nodes.Add(id,new(id,Read(8),Read(5),Read(2),Read(3),container,parent));
        }
        return nodes;
    }

    public static Decision Inspect(Node n, Dictionary<string, Node> all, bool staged=false) => Review(n, all, staged);
    public static Decision[] Scan()
    {
        var all=Inventory();
        return all.Values.Where(n=>n.Kind!="Other" || n.Id.StartsWith(@"HID\")).OrderBy(n=>n.Id)
            .Select(n=>Review(n,all)).ToArray();
    }
    static Decision Review(Node n,Dictionary<string,Node> all,bool staged=false)
    {
        Decision No(string why)=>new(n.Id,n.Kind,why);
        if(n.Kind is "Keyboard" or "Mouse") return No("Protected");
        if(n.Kind!="Game" || n.Class!="HIDCLASS" || !Physical.IsSupportedHid(n.Id) ||
           (!n.Hardware.Split('\0').Contains("HID_DEVICE_UP:0001_U:0005") &&
            !n.Hardware.Split('\0').Contains("HID_DEVICE_UP:0001_U:0004"))) return No("Not verified gamepad");
        if(n.Container==Guid.Empty || !all.TryGetValue(n.Parent,out var usb) || usb.Container!=n.Container ||
           usb.Class!=(staged?"USBDEVICE":"HIDCLASS") || usb.Service!=(staged?"WINUSB":"HIDUSB") || !Physical.IsSupportedUsb(usb.Id)) return No("Identity incomplete");
        if(all.Values.Any(x=>x!=n && x!=usb && (x.Parent==usb.Id || x.Parent==n.Id) && (x.Kind is "Keyboard" or "Mouse")))
            return No("Keyboard or mouse on same USB interface");
        Guid hid=new("4d1e55b2-f16f-11cf-88cb-001111000030");
        char[] paths=new char[8192];
        if(CM_Get_Device_Interface_ListW(ref hid,n.Id,paths,paths.Length,0)!=0) return No("Interface query failed");
        var list=new string(paths).Split('\0',StringSplitOptions.RemoveEmptyEntries);
        if(list.Length!=1) return No("Ambiguous HID interface");
        string path=list[0];
        try { Physical.Require(path); } catch(IOException) { return No("USB topology"); }
        int usagePage = 1;
        int usage = n.Hardware.Split('\0').Contains("HID_DEVICE_UP:0001_U:0004") ? 4 : 5;
        int inputBytes = 64;
        using var h=CreateFileW(path,0,3,0,3,0,0);
        if(!h.IsInvalid && HidD_GetPreparsedData(h,out var data))
        {
            ushort[] caps=new ushort[32];
            try { if(HidP_GetCaps(data,caps)==0x110000) { usagePage=caps[1]; usage=caps[0]; inputBytes=caps[2]; } }
            finally { HidD_FreePreparsedData(data); }
        }
        var s=new Snapshot(usb.Id,n.Id,n.Container,true,true,list.Length,1,usagePage,usage,false,"HidUsb",inputBytes);
        return Safety.ReviewCandidate(s,s) ? new(n.Id,n.Kind,"ReadOnlyCandidate",s,path) : No("Caps rejected");
    }
    public static Decision WinUsb(Snapshot saved)
    {
        if(!Safety.ReviewCandidate(saved,saved)) throw new IOException("Missing trusted HID baseline");
        var all=Inventory();
        if(!all.TryGetValue(saved.Instance.ToUpperInvariant(),out var usb) || usb.Container!=saved.Container ||
            usb.Service!="WINUSB" || usb.Class!="USBDEVICE" ||
            !Physical.IsSupportedUsb(usb.Id) ||
            all.Values.Any(x=>x!=usb && x.Parent==usb.Id))
            throw new IOException("WinUSB service, identity or single-device verification failed");
        var parent=usb.Parent;
        for(int depth=0;depth<10 && parent.StartsWith(@"USB\") && !parent.StartsWith(@"USB\ROOT_HUB");depth++)
        {
            if(!all.TryGetValue(parent,out var pNode)) throw new IOException("Unverified USB topology");
            parent=pNode.Parent;
        }
        if(!all.TryGetValue(parent,out var hub) || !Physical.Matches(usb.Id,hub.Id,hub.Parent))
            throw new IOException("Unverified USB topology");
        Guid guid=Ds4.Interface;
        char[] buf=new char[8192];
        if(CM_Get_Device_Interface_ListW(ref guid,usb.Id,buf,buf.Length,0)!=0) throw new IOException("WinUSB enumeration failed");
        var paths=new string(buf).Split('\0',StringSplitOptions.RemoveEmptyEntries);
        if(paths.Length!=1 || !paths[0].Equals(@"\\?\"+usb.Id.Replace('\\','#')+"#"+guid.ToString("B"),StringComparison.OrdinalIgnoreCase))
            throw new IOException("Unique GIH WinUSB interface missing");
        return new(usb.Id,"Game","WinUSB",saved,paths[0]);
    }
}



