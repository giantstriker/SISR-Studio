#include <windows.h>
#include <cstdio>
#include <GameInput.h>
static void CALLBACK found(GameInputCallbackToken,void* ctx,IGameInputDevice* device,uint64_t,GameInputDeviceStatus status,GameInputDeviceStatus){
    if(!(status & GameInputDeviceConnected)) return;
    auto info=device->GetDeviceInfo();
    bool readable=false;
    if(info->vendorId==0x045e && info->productId==0x028e){
        IGameInputReading* reading=nullptr;
        if(SUCCEEDED(static_cast<IGameInput*>(ctx)->GetCurrentReading(GameInputKindGamepad,device,&reading))){
            GameInputGamepadState state{};
            readable=reading->GetGamepadState(&state);
            reading->Release();
        }
    }
    if(info->vendorId==0x054c && info->productId==0x09cc){
        IGameInputReading* reading=nullptr;
        if(SUCCEEDED(static_cast<IGameInput*>(ctx)->GetCurrentReading(GameInputKindController,device,&reading))){
            readable=reading->GetControllerAxisCount()>0 || reading->GetControllerButtonCount()>0;
            reading->Release();
        }
        // Correlate only within the local trace, without exporting device IDs.
        unsigned hash=2166136261u;
        auto bytes=reinterpret_cast<const unsigned char*>(&info->deviceId);
        for(size_t i=0;i<sizeof(info->deviceId);++i)hash=(hash^bytes[i])*16777619u;
        printf("054C:09CC kinds=%X readable=%d tag=%08X\n",unsigned(info->supportedInput),int(readable),hash);
        return;
    }
    printf("%04X:%04X kinds=%X readable=%d\n",info->vendorId,info->productId,(unsigned)info->supportedInput,int(readable));
}
int main(){
    auto dll=LoadLibraryExW(L"GameInput.dll",nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);
    auto create=(decltype(&GameInputCreate))GetProcAddress(dll,"GameInputCreate");
    IGameInput* api=nullptr;
    if(!create||FAILED(create(&api)))return 1;
    GameInputCallbackToken token{};
    HRESULT hr=api->RegisterDeviceCallback(nullptr,GameInputKindGamepad|GameInputKindController|GameInputKindRawDeviceReport,GameInputDeviceConnected,GameInputBlockingEnumeration,api,found,&token);
    if(SUCCEEDED(hr))api->UnregisterCallback(token,UINT64_MAX);
    api->Release();
    return FAILED(hr)?2:0;
}
