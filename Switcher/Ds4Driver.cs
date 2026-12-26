using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.IO;
#nullable disable
internal static class Ds4Driver {
 [StructLayout(LayoutKind.Sequential)] struct Node {public int size; public Guid cls; public int dev; public IntPtr reserved;}
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] struct Driver {
  public int size,type;public IntPtr reserved;
  [MarshalAs(UnmanagedType.ByValTStr,SizeConst=256)] public string description;
  [MarshalAs(UnmanagedType.ByValTStr,SizeConst=256)] public string manufacturer;
  [MarshalAs(UnmanagedType.ByValTStr,SizeConst=256)] public string provider;
  public long date,version;
 }
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] struct Detail {
  public int size;public System.Runtime.InteropServices.ComTypes.FILETIME date; public int offset,len;public IntPtr reserved;
  [MarshalAs(UnmanagedType.ByValTStr,SizeConst=256)] public string section;
  [MarshalAs(UnmanagedType.ByValTStr,SizeConst=260)] public string inf;
  [MarshalAs(UnmanagedType.ByValTStr,SizeConst=256)] public string description;
  public ushort first;
 }
 const string lib="setupapi.dll";
 [DllImport(lib,SetLastError=true)] static extern IntPtr SetupDiCreateDeviceInfoList(IntPtr cls,IntPtr hwnd);
 [DllImport(lib,SetLastError=true,CharSet=CharSet.Unicode)] static extern bool SetupDiOpenDeviceInfoW(IntPtr h,string id,IntPtr hwnd,int flags,ref Node node);
 [DllImport(lib,SetLastError=true)] static extern bool SetupDiBuildDriverInfoList(IntPtr h,ref Node n,int kind);
 [DllImport(lib,SetLastError=true,CharSet=CharSet.Unicode)] static extern bool SetupDiEnumDriverInfoW(IntPtr h,ref Node n,int kind,int index,ref Driver d);
 [DllImport(lib,SetLastError=true,CharSet=CharSet.Unicode)] static extern bool SetupDiGetDriverInfoDetailW(IntPtr h,ref Node n,ref Driver d,IntPtr detail,int bytes,out int needed);
 [DllImport(lib)] static extern bool SetupDiDestroyDeviceInfoList(IntPtr h);
 [DllImport("newdev.dll",SetLastError=true)] static extern bool DiInstallDevice(IntPtr hwnd,IntPtr h,ref Node n,ref Driver d,int flags,out bool reboot);
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] struct Options {
  public int Size,Flags,Ex; public IntPtr Parent,Handler,Context,Queue,Reserved;public int Reserved2;
  [MarshalAs(UnmanagedType.ByValTStr,SizeConst=260)] public string Path;
 }
 [DllImport(lib,SetLastError=true)] static extern bool SetupDiGetDeviceInstallParamsW(IntPtr h,ref Node n,ref Options o);
 [DllImport(lib,SetLastError=true)] static extern bool SetupDiSetDeviceInstallParamsW(IntPtr h,ref Node n,ref Options o);
 [DllImport(lib,SetLastError=true)] static extern bool SetupDiGetDeviceInstallParamsW(IntPtr h,IntPtr n,ref Options o);
 [DllImport(lib,SetLastError=true)] static extern bool SetupDiSetDeviceInstallParamsW(IntPtr h,IntPtr n,ref Options o);
 [DllImport(lib,SetLastError=true)] static extern bool SetupDiBuildDriverInfoList(IntPtr h,IntPtr n,int kind);
 [DllImport(lib,SetLastError=true)] static extern bool SetupDiEnumDriverInfoW(IntPtr h,IntPtr n,int kind,int index,ref Driver d);
 public static string Find(Target target,bool win,bool install=false){
  string id=target.Id;
  string wantInf=win?"winusb.inf":(string.IsNullOrWhiteSpace(target.NativeInf)?"input.inf":target.NativeInf);
  string file=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),@"INF",wantInf);
  bool useInputInf=!win && wantInf.Equals("input.inf",StringComparison.OrdinalIgnoreCase);
  int kind=win?1:2;
  if(IntPtr.Size!=8 || !Physical.IsSupportedUsb(id)) throw new ArgumentException();
  var h=SetupDiCreateDeviceInfoList(IntPtr.Zero,IntPtr.Zero);
  if(h==new IntPtr(-1))throw new Win32Exception();
  try{
   var n=new Node{size=Marshal.SizeOf(typeof(Node))};
   var o=new Options{Size=Marshal.SizeOf<Options>()};
   if(win){
    if(!SetupDiGetDeviceInstallParamsW(h,0,ref o))throw new Win32Exception();
    o.Flags|=0x10000; if(win)o.Ex|=0x800;
    o.Path=file;
    if(!SetupDiSetDeviceInstallParamsW(h,0,ref o)||!SetupDiBuildDriverInfoList(h,0,kind))throw new Win32Exception();
   }

   if(!SetupDiOpenDeviceInfoW(h,id,0,win?2:0,ref n)) throw new Win32Exception();
   int initial=n.dev;
   if(!win){
    if(useInputInf){
     if(!SetupDiGetDeviceInstallParamsW(h,ref n,ref o))throw new Win32Exception();
     o.Flags|=0x10000;
     o.Path=file;
     if(!SetupDiSetDeviceInstallParamsW(h,ref n,ref o))throw new Win32Exception();
    }
    if(!SetupDiBuildDriverInfoList(h,ref n,kind))throw new Win32Exception();
   }
   for(int i=0;;i++){
    var d=new Driver{size=Marshal.SizeOf(typeof(Driver))};
    if(!SetupDiEnumDriverInfoW(h,ref n,kind,i,ref d))throw new Win32Exception();

    int bytes;
    SetupDiGetDriverInfoDetailW(h,ref n,ref d,IntPtr.Zero,0,out bytes);
    if(bytes<=0)throw new Win32Exception();
    bytes=Math.Max(bytes,Marshal.SizeOf(typeof(Detail)));
    var ptr=Marshal.AllocHGlobal(bytes);
    try{
     Marshal.WriteInt32(ptr,Marshal.SizeOf(typeof(Detail)));
     if(!SetupDiGetDriverInfoDetailW(h,ref n,ref d,ptr,bytes,out bytes))throw new Win32Exception();
     var info=(Detail)Marshal.PtrToStructure(ptr,typeof(Detail));
     if(d.provider!="Microsoft")continue;
     if(win){
      if(!String.Equals(info.inf,file,StringComparison.OrdinalIgnoreCase)||!info.section.Equals("WINUSB",StringComparison.OrdinalIgnoreCase))continue;
     }else if(useInputInf){
      if(!String.Equals(info.inf,file,StringComparison.OrdinalIgnoreCase)||!info.section.Equals("HID_Inst",StringComparison.OrdinalIgnoreCase))continue;
     }else{
      if(!String.Equals(Path.GetFileName(info.inf),wantInf,StringComparison.OrdinalIgnoreCase))continue;
     }
     if(!install)return info.inf+" "+info.section;
     if(n.dev!=initial || !Ds4.MayInstall(target,initial,win)) throw new IOException("Device changed");
     bool reboot;
     const int DIIRFLAG_FORCE_INF = 0x00000002;
     if(!DiInstallDevice(IntPtr.Zero,h,ref n,ref d,DIIRFLAG_FORCE_INF,out reboot))throw new Win32Exception();
     return reboot?"Reboot required":"Installed";
    }finally{Marshal.FreeHGlobal(ptr);}
   }
  }finally{SetupDiDestroyDeviceInfoList(h);}
 }

 public static string InstallWinUsbPhantom(Target target){
  string id=target.Id;
  string file=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),@"INF","winusb.inf");
  if(IntPtr.Size!=8 || !Physical.IsSupportedUsb(id)) throw new ArgumentException();
  var h=SetupDiCreateDeviceInfoList(IntPtr.Zero,IntPtr.Zero);
  if(h==new IntPtr(-1))throw new Win32Exception();
  try{
   var o=new Options{Size=Marshal.SizeOf<Options>()};
   if(!SetupDiGetDeviceInstallParamsW(h,0,ref o))throw new Win32Exception();
   o.Flags|=0x10000; o.Ex|=0x800;
   o.Path=file;
   if(!SetupDiSetDeviceInstallParamsW(h,0,ref o)||!SetupDiBuildDriverInfoList(h,0,1))throw new Win32Exception();
   var n=new Node{size=Marshal.SizeOf(typeof(Node))};
   if(!SetupDiOpenDeviceInfoW(h,id,0,2,ref n)) throw new Win32Exception();
   int initial=n.dev;
   for(int i=0;;i++){
    var d=new Driver{size=Marshal.SizeOf(typeof(Driver))};
    if(!SetupDiEnumDriverInfoW(h,ref n,1,i,ref d))throw new Win32Exception();
    int bytes;
    SetupDiGetDriverInfoDetailW(h,ref n,ref d,IntPtr.Zero,0,out bytes);
    if(bytes<=0)throw new Win32Exception();
    bytes=Math.Max(bytes,Marshal.SizeOf(typeof(Detail)));
    var ptr=Marshal.AllocHGlobal(bytes);
    try{
     Marshal.WriteInt32(ptr,Marshal.SizeOf(typeof(Detail)));
     if(!SetupDiGetDriverInfoDetailW(h,ref n,ref d,ptr,bytes,out bytes))throw new Win32Exception();
     var info=(Detail)Marshal.PtrToStructure(ptr,typeof(Detail));
     if(d.provider!="Microsoft")continue;
     if(!String.Equals(info.inf,file,StringComparison.OrdinalIgnoreCase)||!info.section.Equals("WINUSB",StringComparison.OrdinalIgnoreCase))continue;
     bool reboot;
     const int DIIRFLAG_FORCE_INF = 0x00000002;
     if(n.dev!=initial) throw new IOException("Device changed");
     Ds4.VerifyPhantomInstall(target,initial);
     if(!DiInstallDevice(IntPtr.Zero,h,ref n,ref d,DIIRFLAG_FORCE_INF,out reboot))throw new Win32Exception();
     return reboot?"Reboot required":"Installed";
    }finally{Marshal.FreeHGlobal(ptr);}
   }
  }finally{SetupDiDestroyDeviceInfoList(h);}
 }
}









