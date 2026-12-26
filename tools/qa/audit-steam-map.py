"""Audit synchronized external captures. Argument is the log prefix, without extension."""
import json
import re
import sys
from datetime import datetime
from pathlib import Path

def require(ok, reason):
    if not ok:
        raise ValueError(reason)

def audit(prefix, dual=False, hold_native=False):
    def read(ext):
        return Path(prefix+ext).read_text(encoding='utf-8-sig').splitlines()
    def time(t):
        return datetime.fromisoformat(re.sub(r'(\.\d{6})\d+',r'\1', t)).timestamp()
    result=json.loads(read('.out')[0])
    require(result.get('ok') and result.get('restored') and result.get('reports',0)>0,'invalid session')
    rows=list(map(json.loads,read('.jsonl')))
    require(rows[0]['physicalRaw']==rows[-1]['physicalRaw']==1 and not rows[-1]['xinput'],'missing baseline or recovery')
    require(len(rows[-1]['raw'])==1 and rows[-1]['raw'][0]['origin']=='physical-ds4','stale virtual HID after recovery')
    require(rows[-1]['pnp'][0]['service'].upper()=='HIDUSB','not restored')
    frames=[s for s in rows if s['xinput']]
    require(len(frames)>6,'too few output samples')
    for s in frames:
        require(len(s['raw'])==len(s['xinput'])==1 and s['xinput'][0]['index']==result['xinput_slot'],'duplicate or unexpected pad')
        require(s['physicalRaw']==0 and s['raw'][0]['origin']=='virtual-usbip','raw physical path')
        require(s['pnp'][0]['service'].upper()=='WINUSB','wrong binding')
    if dual:
        for s in frames:
            probe=s.get('external',{})
            require(all(probe.get(k) in (5,32) for k in ('read','readWrite')),'external WinUSB access available or unverified')
        result['external_denials']=2*len(frames)
    require(len({r['xinput'][0]['packet'] for r in frames})>1,'XInput packet number never advanced')
    lo,hi=time(frames[0]['at']),time(frames[-1]['at'])
    require(hi-lo<len(frames)+1,'output gap')
    configured=[i for i,r in enumerate(rows) if any(p['service'].upper()=='WINUSB' for p in r['pnp'])]
    bound=[i for i in configured if any(p['service'].upper()=='WINUSB' and p['started'] and not p['problem'] for p in rows[i]['pnp'])]
    result['transition_physical_samples']=sum(rows[i]['physicalRaw'] for i in configured if i not in bound)
    require(all(i in bound for i in configured if rows[i]['xinput']),'output during driver transition')
    require(bound and len(bound)==bound[-1]-bound[0]+1,'interrupted WinUSB binding')
    for i in bound:
        r=rows[i]
        require(not r['physicalRaw'] and all(x['origin']=='virtual-usbip' for x in r['raw']),'physical path during takeover')
        if lo<=time(r['at'])<=hi:
            # ReadMapped requests up to 1024 bytes and may receive multiple Xbox reports.
            size=r['raw'][0]['mappedBytes'] if r['raw'] else None
            require(r['xinput'] and isinstance(size,int) and 0<size<=1024 and size%15==0,'missing or partial mapped readback')
    if hold_native:
        baseline=rows[:bound[0]]
        require(len(baseline)>=3 and baseline[-1]['held']['packets']>baseline[0]['held']['packets']+20,'old handle had no real input')
        held=[r['held'] for r in rows[bound[0]:]]
        require(all(h['ended']==0 for h in held),'native probe exited early')
        require(len({(h['packets'],h['lastUtcTicks']) for h in held})==1,'old HID handle received more reports')
        require(held[-1]['failures']>held[0]['failures']+10,'old handle did not attempt further reads')
        result.update(native_before=held[0]['packets'],native_after=held[-1]['packets']-held[0]['packets'],
                      native_read_failures=held[-1]['failures']-held[0]['failures'])
    start,end=time(rows[bound[0]]['at']),time(rows[bound[-1]]['at'])
    def check_edges(ext):
        # Timestamp consecutive source changes on the same monotonic clock.
        edges=[tuple(map(int,line.split())) for line in read(ext+'.edges')]
        xbox=[i for i,e in enumerate(edges) if e[2]==1]
        require(len(xbox)==1,'interleaved or missing Xbox Raw Input stream')
        j=xbox[0]
        require(j>0 and edges[j-1][2]==0,'no native DS4 baseline before Xbox')
        require(j+1<len(edges) and edges[j+1][2]==0,'no native DS4 recovery after Xbox')
        def gap(row):
            last,first,_,hz=row
            require(first>=last>0 and hz>0,'invalid observer clock')
            return round((first-last)*1000/hz,2)
        return dict(before_xbox_ms=gap(edges[j]),after_xbox_ms=gap(edges[j+1]))
    def check_receiver(ext):
        previous=None
        protected=0
        counts=[]
        for line in read(ext):
            ts,*fields=line.split()
            stamp=time(ts)
            if previous is not None and start<=previous and stamp<=end:
                require(0<stamp-previous<1.6,'Raw Input observation gap')
                fields_by_name=dict(item.split('=') for item in fields)
                require(all(int(fields_by_name[k])==0 for k in ('physicalDS4','errors','unknown')),'unexpected Raw Input during takeover')
                require(int(fields_by_name.get('virtualDS4',-1 if dual else 0))==0,'unexpected virtual DS4 or missing source identification')
                protected+=1
            previous=stamp
            if lo+1<=stamp<=hi:
                sample=dict(item.split('=') for item in fields)
                require(all(int(sample[k])==0 for k in ('physicalDS4','errors','unknown')),'WM_INPUT physical message or observer error')
                require(int(sample['xbox360'])>0,'WM_INPUT virtual output missing')
                counts.append(int(sample['xbox360']))
        require(protected>=end-start-2,'incomplete takeover coverage')
        require(len(counts)>=len(frames)-4,'missing WM_INPUT data')
        return protected, counts
    if dual:
        result['raw_source_gaps']=[check_edges(ext) for ext in ('-raw.log','-peer.log')]
        windows,peer=check_receiver('-peer.log')
        result.update(peer_windows=windows,peer_messages=sum(peer))
    protected,counts=check_receiver('-raw.log')
    apis=[r for r in map(json.loads,read('-apis.jsonl')) if lo+2<=time(r['at'])<=hi]
    require(len(apis)>=2,'missing controller API samples')
    for r in apis:
        a=r['api']
        require(a['di_total']==a['di_xbox']==a['winmm_readable']==a['winmm_microsoft']==1 and a['winmm_sony']==a['di_ds4']==0,'DirectInput or WinMM mismatch')
        require(r['wgi']==['045E:028E'] and [x.split()[0] for x in r['gameInput']]==['045E:028E'],'WinRT or GameInput mismatch')
    if dual:
        result['directinput_reads']=sum(r['api'].get('di_readable')==1 for r in apis)
        result['gameinput_reads']=sum('readable=1' in r['gameInput'][0].split() for r in apis)
        require(result['directinput_reads']==len(apis),'DirectInput mapped state unavailable')
        require(result['gameinput_reads']==len(apis),'GameInput mapped state unavailable')
    if Path(prefix+'-raw.log.buttons').exists():
        held=presses=0
        masks=[]
        connected=False
        for line in read('-raw.log.buttons'):
            ts,slot,value=line.split()
            if time(ts)>hi: break
            mask=int(value)
            if int(slot)!=result['xinput_slot']:
                require(not (lo<=time(ts)<=hi and mask>=0),'additional XInput slot')
                continue
            if mask<0:
                require(time(ts)<lo,'XInput disconnected during output')
                held=0
                connected=False
                continue
            connected=True
            if start<=time(ts)<=hi and mask & ~held:
                presses+=1
                masks.append(hex(mask & ~held))
            held=mask
        require(connected,'no high frequency XInput observation')
        result.update(button_presses=presses,pressed_masks=sorted(set(masks)))
    return dict(result, protected_windows=protected, xinput_samples=len(frames),wm_input_windows=len(counts),virtual_messages=sum(counts),api_samples=len(apis))

if __name__=='__main__':
    print(json.dumps(audit(sys.argv[1], '--dual' in sys.argv, '--hold-native' in sys.argv)))
