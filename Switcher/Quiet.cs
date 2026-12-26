using System.Runtime.InteropServices;
using System.Diagnostics;

// Temporary stop only. Never persist a disable, force a veto, or touch the parent hub.
internal static class Quiet
{
    [DllImport("cfgmgr32",CharSet=CharSet.Unicode)]
    static extern int CM_Locate_DevNodeW(out int node,string id,int flags);
    [DllImport("cfgmgr32")] static extern int CM_Disable_DevNode(int node,int flags);
    [DllImport("cfgmgr32")] static extern int CM_Enable_DevNode(int node,int flags);
    [DllImport("cfgmgr32")] static extern int CM_Get_DevNode_Status(out uint status,out uint problem,int dev,int flags);
    [StructLayout(LayoutKind.Sequential)] struct Entry { public nint handle; public uint kind; }
    [DllImport("user32")] static extern uint GetRawInputDeviceList([Out] Entry[] list,ref uint count,uint stride);
    [DllImport("user32")] static extern uint GetRawInputDeviceInfoW(nint handle,uint command,[In,Out] uint[] info,ref uint size);
    static (uint Vid, uint Pid) ParseVidPid(string id)
    {
        var up = id.ToUpperInvariant();
        int v = up.IndexOf("VID_"), p = up.IndexOf("PID_");
        if (v >= 0 && p >= 0 && v + 8 <= up.Length && p + 8 <= up.Length &&
            uint.TryParse(up.Substring(v + 4, 4), System.Globalization.NumberStyles.HexNumber, null, out uint vid) &&
            uint.TryParse(up.Substring(p + 4, 4), System.Globalization.NumberStyles.HexNumber, null, out uint pid))
            return (vid, pid);
        return (0x054c, 0x09cc);
    }
    static bool NoTarget(uint vid, uint pid)
    {
        var list=new Entry[512];
        uint n=(uint)list.Length;
        uint count=GetRawInputDeviceList(list,ref n,(uint)Marshal.SizeOf<Entry>());
        if(count>list.Length)return false;
        for(int i=0;i<count;i++){
            if(list[i].kind!=2)continue;
            uint size=32;
            var info=new uint[8];
            info[0]=size;
            if(GetRawInputDeviceInfoW(list[i].handle,0x2000000b,info,ref size)!=32 ||
                info[1]!=2)return false;
            uint usagePage = info[5] & 0xFFFF;
            uint usage = info[5] >> 16;
            if(info[2]==vid && info[3]==pid && usagePage==1 && (usage==4 || usage==5))return false;
        }
        return true;
    }
    internal static bool Stop(int dev,Target target)
    {
        if(CM_Locate_DevNodeW(out int current,target.Id,0)!=0 || current!=dev)
            throw new IOException("设备已变化");
        int cr=CM_Disable_DevNode(dev,0);
        if(cr==23) return false; // CR_REMOVE_VETOED: handle held by Steam/GameInput; proceed with forced DiInstallDevice.
        if(cr!=0)throw new IOException($"不能停止实体手柄 CR={cr}，已取消接管");
        return true;
    }
    internal static void Verify(int dev,Target target)
    {
        var (vid, pid) = ParseVidPid(target.Id);
        var watch=Stopwatch.StartNew();
        int consecutive=0;
        do{
            if(CM_Locate_DevNodeW(out int current,target.Id,0)!=0 || current!=dev)
                throw new IOException("设备已断开");
            if(CM_Get_DevNode_Status(out var status,out var problem,dev,0)==0 &&
                (status&8)==0 && problem==22 && NoTarget(vid, pid)){
                if(++consecutive>=5)return;
            }else consecutive=0;
            Thread.Sleep(40);
        }while(watch.ElapsedMilliseconds<4000);
        throw new IOException("未确认原生 HID 已停止，取消接管");
    }
    internal static void Resume(int dev,Target target)
    {
        for(int attempt=0;attempt<5;attempt++){
            if(CM_Locate_DevNodeW(out int current,target.Id,0)==0 && current==dev){
                if(CM_Get_DevNode_Status(out var status,out _,dev,0)==0 && (status&8)!=0)return;
                if(CM_Enable_DevNode(dev,0)==0)return;
            }
            Thread.Sleep(100);
        }
        throw new IOException("无法重启原设备，请重新连接手柄并恢复 HID");
    }
}
