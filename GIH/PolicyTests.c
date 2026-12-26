#include "Policy.h"

// No WDF, IOCTLs, administrator privileges or attached devices. Keep the
// entry point usable with Verify.ps1's /NODEFAULTLIB build.
#define COUNT_OF(a) ((unsigned long)(sizeof(a)/sizeof((a)[0])))
#define DS4 L"HID\\VID_054C&PID_09CC\0"
#define GAME L"HID_DEVICE_SYSTEM_GAME\0"
#define USAGE L"HID_DEVICE_UP:0001_U:0005\0"
#define PAD DS4 GAME USAGE
#define CHECK_IDS(x) GihHardware((x),COUNT_OF(x))

static int HardwareTests(void) {
    static const unsigned short pad[]=PAD;
    unsigned short changed[COUNT_OF(pad)];
    unsigned long n;
    if(sizeof(pad[0])!=2 || sizeof(L'a')!=2) return 27;
    // All three required properties, in any order, with the optional
    // descriptors accepted by GihHardware.
    if(!CHECK_IDS(GAME USAGE DS4) || !CHECK_IDS(GAME DS4 USAGE) ||
       !CHECK_IDS(DS4 USAGE GAME) || !CHECK_IDS(USAGE GAME DS4) ||
       !CHECK_IDS(USAGE DS4 GAME)) return 28;
    if(!CHECK_IDS(L"HID\\VID_054C&PID_09CC&REV_0100\0" GAME
                  L"HID_DEVICE\0" DS4 L"HID\\VID_054C&UP:0001_U:0005\0" USAGE)) return 29;
    if(CHECK_IDS(GAME USAGE) || CHECK_IDS(DS4 USAGE) || CHECK_IDS(DS4 GAME) ||
       CHECK_IDS(DS4 DS4 USAGE) || CHECK_IDS(L"\0") || CHECK_IDS(L"")) return 30;
    if(CHECK_IDS(L"HID\\VID_054C&PID_05C4\0" GAME USAGE) ||
       CHECK_IDS(L"HID\\VID_054C&PID_09CC&MI_00\0" GAME USAGE) ||
       CHECK_IDS(DS4 GAME L"HID_DEVICE_UP:0001_U:0004\0") ||
       CHECK_IDS(PAD L"HID\\VID_054C&PID_09CC&REV_0200\0")) return 31;
    if(CHECK_IDS(L"\0" PAD) || CHECK_IDS(DS4 L"\0" GAME USAGE) ||
       CHECK_IDS(PAD L"\0")) return 32;
    // MULTI_SZ length is counted in WCHARs including the final double NUL.
    // Even a one-character edit in a required ID or a terminator must fail.
    for(n=0;n<COUNT_OF(pad);++n) {
        if(GihHardware(pad,n)) return 33;
        changed[n]=pad[n];
    }
    for(n=0;n<COUNT_OF(pad);++n) {
        changed[n]='?';
        if(GihHardware(changed,COUNT_OF(changed))) return 34;
        changed[n]=pad[n];
    }
    return GihHardware(changed,COUNT_OF(changed)) ? 0 : 35;
}

static int LeaseTests(void) {
    // The policy compares referenced process objects. A distinct object
    // with the same contents is not the same reader or lease holder.
    static int objects[4];
    const void *roles[]={0, &objects[0], &objects[1], &objects[2], &objects[3]};
    static const struct {
        unsigned __int64 now,until;
        int live;
    } times[]={
        {0,0,0}, {0,1,1}, {1,0,0},
        {29999999,30000000,1}, {30000000,30000000,0}, {30000001,30000000,0},
        {0xffffffffULL,0x100000000ULL,1}, {0x100000000ULL,0xffffffffULL,0},
        {0x7fffffffffffffffULL,0x8000000000000000ULL,1},
        {0xfffffffffffffffeULL,0xffffffffffffffffULL,1},
        {0xffffffffffffffffULL,0xffffffffffffffffULL,0}
    };
    unsigned long a,b,c,i;
    int online,released;
    for(a=0;a<COUNT_OF(roles);++a)
        for(b=0;b<COUNT_OF(roles);++b)
            for(c=0;c<COUNT_OF(roles);++c) {
                int valid=a && b && c && a!=b && b!=c && a!=c;
                if(GihValidRoles(roles[a],roles[b],roles[c])!=valid) return 36;
            }
    for(i=0;i<COUNT_OF(times);++i) {
        unsigned __int64 now=times[i].now,until=times[i].until;
        int live=times[i].live;
        for(a=0;a<COUNT_OF(roles);++a) {
            // Only Studio and Steam may read, never the management broker.
            int denied=live && a!=2 && a!=3;
            if(GihDeny(now,until,roles[a],roles[1],roles[2],roles[3])!=denied) return 37;
        }
        for(online=0;online<=1;++online) for(released=0;released<=1;++released) {
            int available=online && !released;
            if(GihCannotClaim(online,released,now,until)!=(!available || live)) return 38;
            for(a=0;a<COUNT_OF(roles);++a) for(b=0;b<COUNT_OF(roles);++b) {
                int allowed=available && live && a!=0 && a==b;
                if(GihCanControl(online,released,now,until,roles[a],roles[b])!=allowed) return 39;
            }
        }
    }
    // D0 exit, resume and emergency release all clear Until. Only resume
    // without the inhibit can start a fresh lease. Old readers confer no rights.
    if(GihDeny(45,0,roles[4],roles[1],roles[2],roles[3]) ||
       GihCanControl(1,0,45,0,roles[1],roles[1]) ||
       !GihCannotClaim(0,0,45,0) || GihCannotClaim(1,0,45,0) ||
       !GihCannotClaim(1,1,45,0)) return 40;
    return 0;
}

int mainCRTStartup(void){
    int a=0,b=0,c=0,d=0,status;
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
    if(!CHECK_IDS(PAD)) return 12;
    if(CHECK_IDS(PAD L"HID_DEVICE_SYSTEM_MOUSE\0")) return 13;
    if(CHECK_IDS(PAD L"HID_DEVICE_SYSTEM_KEYBOARD\0")) return 14;
    if(CHECK_IDS(PAD L"HID_DEVICE_UP:0001_U:0006\0")) return 15;
    if(CHECK_IDS(L"HID\\VID_054C&PID_09CC\0")) return 16;
    if(GihHardware(PAD,COUNT_OF(PAD)-1)) return 17;
    if(!GihCannotClaim(0,0,10,0) || !GihCannotClaim(1,1,10,0)) return 18;
    if(GihCannotClaim(1,0,10,0)) return 19;
    if(!GihCanControl(1,0,5,10,&a,&a)) return 20;
    if(GihCanControl(1,0,5,10,&b,&a) || GihCanControl(1,0,5,10,0,0)) return 21;
    if(GihCanControl(1,0,10,10,&a,&a)) return 22;
    if(GihCanControl(0,0,5,10,&a,&a) || GihCanControl(1,1,5,10,&a,&a)) return 23;
    if(GihCanControl(1,0,10,0,&a,&a)) return 24;
    if(CHECK_IDS(PAD L"\0HID_DEVICE_SYSTEM_MOUSE\0")) return 25;
    if(CHECK_IDS(L"HID\\VID_054C&PID_09CC0\0HID_DEVICE_SYSTEM_GAME\0HID_DEVICE_UP:0001_U:0005\0")) return 26;
    status=HardwareTests();
    return status ? status : LeaseTests();
}
