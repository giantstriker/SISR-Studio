"""Compare simultaneous ordinary and elevated observe.ps1 captures."""
import json, sys
from datetime import datetime
from pathlib import Path

def read(path):
    return [json.loads(line) for line in Path(path).read_text(encoding='utf-8-sig').splitlines()]

def require(ok, msg):
    if not ok:
        raise SystemExit(msg)

def check(rows, admin):
    frames=[r for r in rows if r.get('xinput')]
    require(len(frames)>=10,'insufficient active samples')
    require(len({r['observerPid'] for r in frames})==1,'mixed capture')
    codes=[]
    for r in frames:
        require(r['admin'] is admin and len(r['xinput'])==1,'incorrect role or duplicate output')
        require(r['physicalRaw']==0 and len(r['raw'])==1 and r['raw'][0]['origin']=='virtual-usbip','unexpected Raw Input device')
        require(len(r['pnp'])==1 and r['pnp'][0]['started'] and r['pnp'][0]['service'].upper()=='WINUSB','binding changed')
        for k in ('read','readWrite'):
            code=r.get('external',{}).get(k)
            require(code in (5,32),'external access succeeded or unconfirmed')
            codes.append(code)
    return frames,dict(samples=len(frames),access_denied=codes.count(5),sharing_violation=codes.count(32))

def stamp(r):
    return datetime.fromisoformat(r['at'][:26]+r['at'][-6:]).timestamp()

a,ordinary=check(read(sys.argv[1]),False)
b,elevated=check(read(sys.argv[2]),True)
require(a[0]['observerPid']!=b[0]['observerPid'],'expected independent processes')
for r in a[1:-1]:
    s=min(b,key=lambda x:abs(stamp(r)-stamp(x)))
    require(abs(stamp(r)-stamp(s))<0.8 and r['pnp'][0]['id']==s['pnp'][0]['id'],'unmatched time or device')
print(json.dumps(dict(ordinary=ordinary,elevated=elevated)))
