#pragma once
// Pure state predicates. All identity pointers in the live lease hold object references.
static int GihDeny(unsigned __int64 now,unsigned __int64 until,
                   const void *requestor,const void *owner,const void *first,const void *second) {
    (void)owner; // Management is not a reader.
    return now<until && (!requestor || (requestor!=first && requestor!=second));
}
static int GihValidRoles(const void *owner,const void *studio,const void *steam) {
    return owner && studio && steam && owner!=studio && owner!=steam && studio!=steam;
}
// Active readers are immutable. Even the owner must use RENEW, not CLAIM.
static int GihCannotClaim(int online,int released,unsigned __int64 now,unsigned __int64 until) {
    return !online || released || now<until;
}
static int GihCanControl(int online,int released,unsigned __int64 now,unsigned __int64 until,
                         const void *requestor,const void *required) {
    return online && !released && now<until && requestor && requestor==required;
}
// Exact MULTI_SZ allowlist. Reject extra usages, keyboard/mouse and malformed entries.
static int SameId(const unsigned short *a,const unsigned short *b) {
    while(*a && *a==*b){++a;++b;}
    return *a==*b;
}
static int GihHardware(const unsigned short *ids,unsigned long n) {
    unsigned long i=0,start;
    unsigned int flags=0;
    if(n<2 || ids[n-1] || ids[n-2]) return 0;
    while(i<n-1 && ids[i]) {
        start=i;
        while(i<n && ids[i]) i++;
        if(i>=n) return 0;
        if(SameId(ids+start,L"HID\\VID_054C&PID_09CC")) flags|=1;
        else if(SameId(ids+start,L"HID_DEVICE_SYSTEM_GAME")) flags|=2;
        else if(SameId(ids+start,L"HID_DEVICE_UP:0001_U:0005")) flags|=4;
        else if(!SameId(ids+start,L"HID\\VID_054C&PID_09CC&REV_0100") &&
                !SameId(ids+start,L"HID\\VID_054C&UP:0001_U:0005") &&
                !SameId(ids+start,L"HID_DEVICE")) return 0;
        i++;
    }
    return i==n-1 && flags==7;
}
