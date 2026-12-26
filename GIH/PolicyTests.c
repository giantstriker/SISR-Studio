#include "Policy.h"
int mainCRTStartup(void){
    int a,b,c,d;
    if(GihDeny(0,0,&d,0,0,0)) return 1;
    if(!GihDeny(5,10,&a,&a,&b,&c)) return 2;
    if(GihDeny(5,10,&b,&a,&b,&c)) return 3;
    if(GihDeny(5,10,&c,&a,&b,&c)) return 4;
    if(!GihDeny(5,10,&d,&a,&b,&c)) return 5;
    if(!GihDeny(5,10,0,&a,0,0)) return 6;
    if(GihDeny(10,10,&d,&a,&b,&c)) return 7;
    if(!GihValidRoles(&a,&b,&c)) return 8;
    if(GihValidRoles(0,&b,&c) || GihValidRoles(&a,0,&c) || GihValidRoles(&a,&b,0)) return 9;
    if(GihValidRoles(&a,&a,&c) || GihValidRoles(&a,&b,&a) || GihValidRoles(&a,&b,&b)) return 10;
    if(!GihCannotClaim(1,0,4,5) || GihCannotClaim(1,0,5,5)) return 11;
#define PAD L"HID\\VID_054C&PID_09CC\0HID_DEVICE_SYSTEM_GAME\0HID_DEVICE_UP:0001_U:0005\0"
#define CHECK_IDS(x) GihHardware(x,sizeof(x)/2)
    if(!CHECK_IDS(PAD)) return 12;
    if(CHECK_IDS(PAD L"HID_DEVICE_SYSTEM_MOUSE\0")) return 13;
    if(CHECK_IDS(PAD L"HID_DEVICE_SYSTEM_KEYBOARD\0")) return 14;
    if(CHECK_IDS(PAD L"HID_DEVICE_UP:0001_U:0006\0")) return 15;
    if(CHECK_IDS(L"HID\\VID_054C&PID_09CC\0")) return 16;
    if(GihHardware(PAD,sizeof(PAD)/2-1)) return 17;
    if(!GihCannotClaim(0,0,10,0) || !GihCannotClaim(1,1,10,0)) return 18;
    if(GihCannotClaim(1,0,10,0)) return 19;
    if(!GihCanControl(1,0,5,10,&a,&a)) return 20;
    if(GihCanControl(1,0,5,10,&b,&a) || GihCanControl(1,0,5,10,0,0)) return 21;
    if(GihCanControl(1,0,10,10,&a,&a)) return 22;
    if(GihCanControl(0,0,5,10,&a,&a) || GihCanControl(1,1,5,10,&a,&a)) return 23;
    if(GihCanControl(1,0,10,0,&a,&a)) return 24;
    if(CHECK_IDS(PAD L"\0HID_DEVICE_SYSTEM_MOUSE\0")) return 25;
    if(CHECK_IDS(L"HID\\VID_054C&PID_09CC0\0HID_DEVICE_SYSTEM_GAME\0HID_DEVICE_UP:0001_U:0005\0")) return 26;
    return 0;
}

