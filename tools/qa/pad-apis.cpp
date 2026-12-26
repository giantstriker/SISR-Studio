// Independent client: no injection, no hooks, no input generation.
#define DIRECTINPUT_VERSION 0x0800
#include <windows.h>
#include <dinput.h>
#include <mmsystem.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <cstdio>
#include <cwctype>
#include <string>

struct Counts { int total, ds4, xbox; GUID mapped; GUID ds4Guid; };
static BOOL CALLBACK found(const DIDEVICEINSTANCEW* dev, void* ptr) {
    Counts& c=*static_cast<Counts*>(ptr);
    ++c.total;
    if(dev->guidProduct.Data1==0x09cc054c){
        ++c.ds4;
        if(c.ds4==1) c.ds4Guid=dev->guidInstance;
    }
    if(dev->guidProduct.Data1==0x028e045e){
        ++c.xbox;
        c.mapped=dev->guidInstance;
    }
    return DIENUM_CONTINUE;
}
static bool probe_di_device(IDirectInput8W* input, const GUID& guid){
    bool readable=false;
    IDirectInputDevice8W* pad=nullptr;
    if(SUCCEEDED(input->CreateDevice(guid,&pad,nullptr))){
        DIJOYSTATE2 state{};
        if(SUCCEEDED(pad->SetDataFormat(&c_dfDIJoystick2)) &&
           SUCCEEDED(pad->SetCooperativeLevel(GetDesktopWindow(),DISCL_NONEXCLUSIVE|DISCL_BACKGROUND)) &&
           SUCCEEDED(pad->Acquire())){
            pad->Poll();
            readable=SUCCEEDED(pad->GetDeviceState(sizeof(state),&state));
            pad->Unacquire();
        }
        pad->Release();
    }
    return readable;
}
static void probe_hid_ds4(int& hid_enum, int& hid_openable, unsigned long& last_err){
    hid_enum=0; hid_openable=0; last_err=0;
    GUID hidGuid{};
    HidD_GetHidGuid(&hidGuid);
    HDEVINFO info=SetupDiGetClassDevsW(&hidGuid,nullptr,nullptr,DIGCF_PRESENT|DIGCF_DEVICEINTERFACE);
    if(info==INVALID_HANDLE_VALUE) return;
    SP_DEVICE_INTERFACE_DATA iface{};
    iface.cbSize=sizeof(iface);
    for(DWORD idx=0; SetupDiEnumDeviceInterfaces(info,nullptr,&hidGuid,idx,&iface); ++idx){
        DWORD needed=0;
        SetupDiGetDeviceInterfaceDetailW(info,&iface,nullptr,0,&needed,nullptr);
        if(needed==0) continue;
        std::string buf(needed,'\0');
        auto* detail=reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W*>(buf.data());
        detail->cbSize=sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_W);
        if(!SetupDiGetDeviceInterfaceDetailW(info,&iface,detail,needed,nullptr,nullptr)) continue;
        std::wstring path(detail->DevicePath);
        std::wstring lower=path;
        for(auto& ch:lower) ch=static_cast<wchar_t>(std::towlower(ch));
        if(lower.find(L"vid_054c&pid_09cc")==std::wstring::npos) continue;
        ++hid_enum;
        HANDLE h=CreateFileW(path.c_str(),GENERIC_READ,FILE_SHARE_READ|FILE_SHARE_WRITE,nullptr,OPEN_EXISTING,0,nullptr);
        if(h!=INVALID_HANDLE_VALUE){
            ++hid_openable;
            CloseHandle(h);
        }else{
            last_err=GetLastError();
        }
    }
    SetupDiDestroyDeviceInfoList(info);
}
int main(){
    IDirectInput8W* input=nullptr;
    if(FAILED(DirectInput8Create(GetModuleHandleW(nullptr),DIRECTINPUT_VERSION,IID_IDirectInput8W,(void**)&input,nullptr))) return 1;
    Counts c{};
    HRESULT hr=input->EnumDevices(DI8DEVCLASS_GAMECTRL,found,&c,DIEDFL_ATTACHEDONLY);
    bool readable=(c.xbox==1) ? probe_di_device(input,c.mapped) : false;
    bool ds4_readable=(c.ds4>=1) ? probe_di_device(input,c.ds4Guid) : false;
    input->Release();
    if(FAILED(hr))return 2;
    int winmm=0, sony=0, xbox=0;
    for(UINT i=0;i<joyGetNumDevs();++i){
        JOYINFOEX state{};
        state.dwSize=sizeof(state);
        state.dwFlags=JOY_RETURNALL;
        if(joyGetPosEx(i,&state)==JOYERR_NOERROR) {
            ++winmm;
            JOYCAPSW caps{};
            if(joyGetDevCapsW(i,&caps,sizeof(caps))!=JOYERR_NOERROR)return 3;
            sony+=caps.wMid==0x054c;
            xbox+=caps.wMid==0x045e;
        }
    }
    int hid_ds4_enum=0, hid_ds4_openable=0;
    unsigned long hid_ds4_last_err=0;
    probe_hid_ds4(hid_ds4_enum,hid_ds4_openable,hid_ds4_last_err);
    printf("{\"di_readable\":%d,\"di_ds4_readable\":%d,\"di_total\":%d,\"di_ds4\":%d,\"di_xbox\":%d,\"winmm_readable\":%d,\"winmm_sony\":%d,\"winmm_microsoft\":%d,\"hid_ds4_enum\":%d,\"hid_ds4_openable\":%d,\"hid_ds4_last_err\":%lu}\n",
        int(readable),int(ds4_readable),c.total,c.ds4,c.xbox,winmm,sony,xbox,hid_ds4_enum,hid_ds4_openable,hid_ds4_last_err);
}
