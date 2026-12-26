"""Verify WinUSB capture with a single USB/IP Switch 2 Pro."""
from pathlib import Path
import json,sys
from datetime import datetime
p=sys.argv[1]
def read(ext): return Path(p+ext).read_text(encoding='utf-8-sig').splitlines()
def check(x,m):
    if not x: raise ValueError(m)
def ts(t):return datetime.fromisoformat(t[:26]+t[-6:]).timestamp()
result=json.loads(read('.out')[0])
check(result.get('ok') and result.get('restored') and result.get('model')=='ns2pro','NS session incomplete')
rows=list(map(json.loads,read('.jsonl')))
for r in (rows[0],rows[-1]):
    check(r['physicalRaw']==1 and len(r['raw'])==1 and not r['xinput'],'invalid baseline or recovery')
frames=[r for r in rows if any(pad['pid']=='2069' for pad in r.get('raw',[]))]
check(len(frames)>8,'too few NS samples')
lo,hi=ts(frames[0]['at']),ts(frames[-1]['at'])
check(hi-lo<len(frames)+1,'NS gap')
for r in frames:
    check(len(r['raw'])==1 and not r['physicalRaw'] and not r['xinput'],'unexpected device')
    pad=r['raw'][0]
    check(pad['origin']=='virtual-usbip' and pad['vid']=='057E' and pad['mappedBytes']>0,'NS HID read failed')
    check(all(r['external'][key] in (5,32) for key in ('read','readWrite')),'external access not denied')
counts=[]
for ext in ['-raw.log','-peer.log']:
    samples=[]
    for line in read(ext):
        t,*fields=line.split()
        if lo+1<=ts(t)<=hi:
            s=dict(f.split('=') for f in fields)
            check(all(int(s[k])==0 for k in ['physicalDS4','virtualDS4','xbox360','unknown','errors']),'unexpected message')
            samples.append(int(s['ns']))
    check(len(samples)>=len(frames)-4 and min(samples)>0,'NS messages missing')
    counts.append(sum(samples))
apis=[r for r in map(json.loads,read('-apis.jsonl')) if lo+2<=ts(r['at'])<=hi]
check(len(apis)>=2,'API samples missing')
for r in apis:
    check(not r['api']['di_ds4'] and not r['api']['winmm_sony'] and all('054C:09CC' not in x for x in r['gameInput']+r['wgi']),'physical DS4 present')
print(json.dumps(dict(result,ns_samples=len(frames),external_denials=len(frames)*2,raw_counts=counts,api_samples=len(apis))))
