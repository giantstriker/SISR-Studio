// Laboratory device upper filter, DS4 USB HID gamepad collection only.
// No class filter. No registry persistence. Inactive without an elevated lease.
#include <ntifs.h>
#include <wdf.h>
#include <hidclass.h>
#include <initguid.h>
#include <devpkey.h>
#include "Policy.h"
DEFINE_GUID(GUID_GIH_RECOVERY,0x47e9f044,0x698e,0x4c38,0x9b,0x0f,0x46,0x01,0x2c,0xc2,0xde,0xc1);
#define GIH_RELEASE CTL_CODE(FILE_DEVICE_UNKNOWN,0xB12,METHOD_BUFFERED,FILE_READ_DATA)
#define GIH_PROCESS_QUERY_LIMITED 0x1000u
#define GIH_CLAIM CTL_CODE(FILE_DEVICE_UNKNOWN,0xB20,METHOD_BUFFERED,FILE_READ_DATA)
#define GIH_STOP  CTL_CODE(FILE_DEVICE_UNKNOWN,0xB21,METHOD_BUFFERED,FILE_READ_DATA)
#define GIH_QUERY CTL_CODE(FILE_DEVICE_UNKNOWN,0xB22,METHOD_BUFFERED,FILE_READ_DATA)
#define GIH_RENEW CTL_CODE(FILE_DEVICE_UNKNOWN,0xB23,METHOD_BUFFERED,FILE_READ_DATA)
#define TTL (3000ULL * 10000)
typedef struct {
    KSPIN_LOCK Lock;
    WDFQUEUE Main;
    PEPROCESS Trusted[3]; // referenced to prevent PID reuse
    ULONGLONG Until; BOOLEAN Online, Released;
} STATE;
WDF_DECLARE_CONTEXT_TYPE_WITH_NAME(STATE, StateOf)
DRIVER_INITIALIZE DriverEntry;
EVT_WDF_DRIVER_DEVICE_ADD Add;
EVT_WDF_IO_IN_CALLER_CONTEXT Caller;
EVT_WDF_IO_QUEUE_IO_READ ReadPad;
EVT_WDF_IO_QUEUE_IO_DEVICE_CONTROL Ioctl;
EVT_WDF_TIMER Tick;
EVT_WDF_OBJECT_CONTEXT_CLEANUP Cleanup;
EVT_WDF_REQUEST_COMPLETION_ROUTINE ReadDone;

static void Drop(PEPROCESS *a) {
    ULONG i;
    for(i=0;i<3;i++) if(a[i]) ObDereferenceObjectDeferDelete(a[i]);
}
static BOOLEAN Expire(STATE *s,BOOLEAN force) {
    BOOLEAN idle=FALSE; PEPROCESS old[3]={0};
    KIRQL savedIrql; KeAcquireSpinLock(&s->Lock,&savedIrql);
    if(force || KeQueryInterruptTime()>=s->Until) {
        RtlCopyMemory(old,s->Trusted,sizeof(old));
        RtlZeroMemory(s->Trusted,sizeof(old));
        s->Until=0;idle=TRUE;
    }
    KeReleaseSpinLock(&s->Lock,savedIrql);
    Drop(old);return idle;
}
void Cleanup(WDFOBJECT obj) {
    STATE *s=StateOf((WDFDEVICE)obj);
    Expire(s,TRUE);
}
static BOOLEAN Denied(STATE *s,WDFREQUEST r) {
    PEPROCESS p=IoGetRequestorProcess(WdfRequestWdmGetIrp(r));
    BOOLEAN deny;
    KIRQL savedIrql; KeAcquireSpinLock(&s->Lock,&savedIrql);
    deny=(BOOLEAN)GihDeny(KeQueryInterruptTime(),s->Until,p,s->Trusted[0],s->Trusted[1],s->Trusted[2]);
    KeReleaseSpinLock(&s->Lock,savedIrql);
    return deny;
}
// Control packets contain exactly two required process handles in the calling process.
// PEPROCESS comparisons never rely on a name, numeric PID or a user-supplied pointer.
static void EmergencyRelease(STATE *s) {
    KIRQL irql;
    KeAcquireSpinLock(&s->Lock,&irql);
    s->Released=TRUE;
    s->Until=0;
    KeReleaseSpinLock(&s->Lock,irql);
    Expire(s,TRUE);
}
// D0 exit revokes the lease. Only an explicit emergency release sets the
// permanent inhibit for this device object. Resume never restores old readers.
EVT_WDF_DEVICE_D0_ENTRY PowerEntry;
NTSTATUS PowerEntry(WDFDEVICE device,WDF_POWER_DEVICE_STATE previous) {
    STATE *s=StateOf(device);
    KIRQL irql;
    UNREFERENCED_PARAMETER(previous);
    KeAcquireSpinLock(&s->Lock,&irql);
    s->Online=TRUE;
    KeReleaseSpinLock(&s->Lock,irql);
    return STATUS_SUCCESS;
}
EVT_WDF_DEVICE_D0_EXIT PowerExit;
NTSTATUS PowerExit(WDFDEVICE device,WDF_POWER_DEVICE_STATE target) {
    STATE *s=StateOf(device);
    KIRQL irql;
    UNREFERENCED_PARAMETER(target);
    KeAcquireSpinLock(&s->Lock,&irql);
    s->Online=FALSE;
    s->Until=0;
    KeReleaseSpinLock(&s->Lock,irql);
    Expire(s,TRUE);
    return STATUS_SUCCESS;
}
static NTSTATUS Policy(STATE *s,WDFREQUEST r,ULONG code) {
    PEPROCESS fresh[3]={0},old[3]={0};
    SECURITY_SUBJECT_CONTEXT subject;
    BOOLEAN admin;
    NTSTATUS st=STATUS_SUCCESS;
    HANDLE *handles;
    ULONG i;
    if(KeGetCurrentIrql()!=PASSIVE_LEVEL || WdfRequestGetRequestorMode(r)!=UserMode ||
       IoGetRequestorProcess(WdfRequestWdmGetIrp(r))!=PsGetCurrentProcess())
        return STATUS_ACCESS_DENIED;
    // Only Studio may query/stop its own lease. Only the owner may renew it.
    if(code==GIH_QUERY || code==GIH_STOP || code==GIH_RENEW) {
        KIRQL irql;
        KeAcquireSpinLock(&s->Lock,&irql);
        if(!GihCanControl(s->Online,s->Released,KeQueryInterruptTime(),s->Until,
                          PsGetCurrentProcess(),s->Trusted[code==GIH_RENEW?0:1]))
            st=STATUS_ACCESS_DENIED;
        else if(code==GIH_RENEW) s->Until=KeQueryInterruptTime()+TTL;
        else if(code==GIH_STOP) s->Until=0;
        KeReleaseSpinLock(&s->Lock,irql);
        return st;
    }
    SeCaptureSubjectContext(&subject);
    admin=SeTokenIsAdmin(SeQuerySubjectContextToken(&subject));
    SeReleaseSubjectContext(&subject);
    if(!admin) return STATUS_ACCESS_DENIED;
    if(code==GIH_RELEASE) { EmergencyRelease(s);return STATUS_SUCCESS; }
    if(code==GIH_CLAIM) {
        st=WdfRequestRetrieveInputBuffer(r,2*sizeof(HANDLE),(PVOID*)&handles,NULL);
        if(!NT_SUCCESS(st)) return st;
        if(!handles[0] || !handles[1]) return STATUS_INVALID_PARAMETER;
        fresh[0]=PsGetCurrentProcess();
        ObReferenceObject(fresh[0]);
        for(i=0;i<2;i++) if(handles[i]) {
            st=ObReferenceObjectByHandle(handles[i],GIH_PROCESS_QUERY_LIMITED,
               *PsProcessType,UserMode,(PVOID*)&fresh[i+1],NULL);
            if(!NT_SUCCESS(st)) {Drop(fresh);return st;}
        }
    }
    if(!GihValidRoles(fresh[0],fresh[1],fresh[2])) {
        Drop(fresh);return STATUS_INVALID_PARAMETER;
    }
    KIRQL savedIrql; KeAcquireSpinLock(&s->Lock,&savedIrql);
    if(GihCannotClaim(s->Online,s->Released,KeQueryInterruptTime(),s->Until))
        st=STATUS_DEVICE_BUSY;
    else {
        RtlCopyMemory(old,s->Trusted,sizeof(old));
        RtlCopyMemory(s->Trusted,fresh,sizeof(fresh));
        s->Until=KeQueryInterruptTime()+TTL;
    }
    KeReleaseSpinLock(&s->Lock,savedIrql);
    if(NT_SUCCESS(st)) Drop(old);else Drop(fresh);
    return st;
}
void Caller(WDFDEVICE d,WDFREQUEST r) {
    WDF_REQUEST_PARAMETERS p;
    NTSTATUS st;
    WDF_REQUEST_PARAMETERS_INIT(&p);
    WdfRequestGetParameters(r,&p);
    if(p.Type==WdfRequestTypeDeviceControl) {
        ULONG code=p.Parameters.DeviceIoControl.IoControlCode;
        if(code==GIH_CLAIM || code==GIH_STOP || code==GIH_QUERY || code==GIH_RENEW || code==GIH_RELEASE) {
            ULONG *answer;
            if(p.Parameters.DeviceIoControl.InputBufferLength!=(code==GIH_CLAIM?2*sizeof(HANDLE):0)) {
                WdfRequestComplete(r,STATUS_INVALID_BUFFER_SIZE);return;
            }
            st=WdfRequestRetrieveOutputBuffer(r,sizeof(ULONG),(PVOID*)&answer,NULL);
            if(NT_SUCCESS(st)) {
                st=Policy(StateOf(d),r,code);
            }
            if(NT_SUCCESS(st)) *answer=(code==GIH_RELEASE)?0x32524947u:0x33484947u;
            WdfRequestCompleteWithInformation(r,st,NT_SUCCESS(st)?sizeof(ULONG):0);return;
        }
    }
    st=WdfDeviceEnqueueRequest(d,r);
    if(!NT_SUCCESS(st)) WdfRequestComplete(r,st);
}
static void Pass(WDFDEVICE d,WDFREQUEST r,BOOLEAN watch) {
    WDF_REQUEST_SEND_OPTIONS opt;
    WDF_REQUEST_SEND_OPTIONS_INIT(&opt,watch?0:WDF_REQUEST_SEND_OPTION_SEND_AND_FORGET);
    if(watch) {
        WdfRequestFormatRequestUsingCurrentType(r);
        WdfRequestSetCompletionRoutine(r,ReadDone,StateOf(d));
    }
    if(!WdfRequestSend(r,WdfDeviceGetIoTarget(d),&opt))
        WdfRequestComplete(r,WdfRequestGetStatus(r));
}
void ReadDone(WDFREQUEST r,WDFIOTARGET t,PWDF_REQUEST_COMPLETION_PARAMS p,WDFCONTEXT ctx) {
    UNREFERENCED_PARAMETER(t);
    // A lease may have started during a read. Do not return an input packet then.
    if(NT_SUCCESS(p->IoStatus.Status) && Denied((STATE*)ctx,r)) {
        PVOID b;size_t len;
        if(NT_SUCCESS(WdfRequestRetrieveOutputBuffer(r,1,&b,&len)))
            RtlZeroMemory(b,min(len,p->IoStatus.Information));
        WdfRequestCompleteWithInformation(r,STATUS_CANCELLED,0);
    } else WdfRequestCompleteWithInformation(r,p->IoStatus.Status,p->IoStatus.Information);
}
void ReadPad(WDFQUEUE q,WDFREQUEST r,size_t n) {
    WDFDEVICE d=WdfIoQueueGetDevice(q);
    STATE *s=StateOf(d);
    UNREFERENCED_PARAMETER(n);
    if(Denied(s,r)) {
        WdfRequestComplete(r,STATUS_ACCESS_DENIED);
    } else Pass(d,r,TRUE);
}
void Ioctl(WDFQUEUE q,WDFREQUEST r,size_t outLen,size_t inLen,ULONG code) {
    WDFDEVICE d=WdfIoQueueGetDevice(q);
    UNREFERENCED_PARAMETER(outLen);UNREFERENCED_PARAMETER(inLen);
    if(code==GIH_CLAIM || code==GIH_STOP || code==GIH_QUERY || code==GIH_RENEW || code==GIH_RELEASE) {WdfRequestComplete(r,STATUS_ACCESS_DENIED);return;}
    if((code==IOCTL_HID_GET_INPUT_REPORT || code==IOCTL_HID_GET_FEATURE) && Denied(StateOf(d),r)) {
        WdfRequestComplete(r,STATUS_ACCESS_DENIED);return;
    }
    Pass(d,r,code==IOCTL_HID_GET_INPUT_REPORT || code==IOCTL_HID_GET_FEATURE);
}
void Tick(WDFTIMER timer) {
    STATE *s=StateOf((WDFDEVICE)WdfTimerGetParentObject(timer));
    Expire(s,FALSE);
}
NTSTATUS Add(WDFDRIVER drv,PWDFDEVICE_INIT init) {
    WDF_OBJECT_ATTRIBUTES attr;
    WDF_IO_QUEUE_CONFIG q;
    WDF_TIMER_CONFIG tc;
    WDFTIMER timer;
    WDFDEVICE d;
    STATE *s;
    NTSTATUS st;
    WCHAR id[256]={0};
    ULONG bytes=0;
    UNICODE_STRING prefix=RTL_CONSTANT_STRING(L"HID\\VID_054C&PID_09CC\\");
    UNICODE_STRING instance;
    UNREFERENCED_PARAMETER(drv);
    WdfFdoInitSetFilter(init);
    {
        DEVPROPTYPE kind;
        WDF_DEVICE_PROPERTY_DATA prop;
        WDF_DEVICE_PROPERTY_DATA_INIT(&prop,&DEVPKEY_Device_InstanceId);
        st=WdfFdoInitQueryPropertyEx(init,&prop,sizeof(id),id,&bytes,&kind);
        if(!NT_SUCCESS(st) || kind!=DEVPROP_TYPE_STRING || bytes<sizeof(WCHAR) || bytes%sizeof(WCHAR) ||
           bytes>sizeof(id) || id[bytes/sizeof(WCHAR)-1]!=0) return STATUS_SUCCESS;
        RtlInitUnicodeString(&instance,id);
        if(!RtlPrefixUnicodeString(&prefix,&instance,TRUE)) return STATUS_SUCCESS;
    }
    {
        WCHAR ids[512]={0};
        DEVPROPTYPE kind;
        WDF_DEVICE_PROPERTY_DATA prop;
        WDF_DEVICE_PROPERTY_DATA_INIT(&prop,&DEVPKEY_Device_HardwareIds);
        st=WdfFdoInitQueryPropertyEx(init,&prop,sizeof(ids),ids,&bytes,&kind);
        if(!NT_SUCCESS(st) || kind!=DEVPROP_TYPE_STRING_LIST || bytes>sizeof(ids) ||
           bytes%sizeof(WCHAR) || !GihHardware(ids,bytes/sizeof(WCHAR))) return STATUS_SUCCESS;
    }
    {
        WDF_PNPPOWER_EVENT_CALLBACKS power;
        WDF_PNPPOWER_EVENT_CALLBACKS_INIT(&power);
        power.EvtDeviceD0Entry=PowerEntry;
        power.EvtDeviceD0Exit=PowerExit;
        WdfDeviceInitSetPnpPowerEventCallbacks(init,&power);
    }
    WdfDeviceInitSetIoInCallerContextCallback(init,Caller);
    WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE(&attr,STATE);
    attr.EvtCleanupCallback=Cleanup;
    st=WdfDeviceCreate(&init,&attr,&d);if(!NT_SUCCESS(st)) return st;
    s=StateOf(d);
    WDF_OBJECT_ATTRIBUTES_INIT(&attr);attr.ParentObject=d;
    KeInitializeSpinLock(&s->Lock);
    st=WdfDeviceCreateDeviceInterface(d,&GUID_GIH_RECOVERY,NULL);
    if(!NT_SUCCESS(st)) return st;
    WDF_IO_QUEUE_CONFIG_INIT_DEFAULT_QUEUE(&q,WdfIoQueueDispatchParallel);
    q.PowerManaged=WdfFalse;
    q.EvtIoRead=ReadPad;q.EvtIoDeviceControl=Ioctl;
    st=WdfIoQueueCreate(d,&q,NULL,&s->Main);if(!NT_SUCCESS(st)) return st;
    WDF_TIMER_CONFIG_INIT_PERIODIC(&tc,Tick,100);tc.AutomaticSerialization=FALSE;
    st=WdfTimerCreate(&tc,&attr,&timer);if(!NT_SUCCESS(st)) return st;
    WdfTimerStart(timer,WDF_REL_TIMEOUT_IN_MS(100));
    return STATUS_SUCCESS;
}
NTSTATUS DriverEntry(PDRIVER_OBJECT obj,PUNICODE_STRING path) {
    WDF_DRIVER_CONFIG cfg;
    WDF_DRIVER_CONFIG_INIT(&cfg,Add);
    return WdfDriverCreate(obj,path,WDF_NO_OBJECT_ATTRIBUTES,&cfg,WDF_NO_HANDLE);
}




