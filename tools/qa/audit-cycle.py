"""Verify WinUSB capture with a Steam-hosted Xbox / DS4 changeover."""
from pathlib import Path
import json,sys
from datetime import datetime
p=sys.argv[1]
def read(ext): return Path(p+ext).read_text(encoding='utf-8-sig').splitlines()
def check(x,m):
    if not x: raise ValueError(m)
def ts(t):return datetime.fromisoformat(t[:26]+t[-6:]).timestamp()
result=json.loads(read('.out')[0])

from itertools import groupby
check(result.get("ok") and result.get("restored") and result.get("cycle_complete"),"incomplete cycle")
rows=list(map(json.loads,read(".jsonl")))
for r in (rows[0],rows[-1]):
    check(r["physicalRaw"]==1 and len(r["raw"])==1 and not r["xinput"],"baseline or restoration")
active=[r for r in rows if any(d["service"]=="WINUSB" and d["origin"]=="physical-ds4" for d in r["pnp"])]
transition=[r["at"] for r in active if r["physicalRaw"] or len(r["raw"])>1]
if "--mapped-period" in sys.argv:
    indices=[i for i,r in enumerate(active) if any(d["origin"]=="virtual-usbip" for d in r["raw"])]
    active=active[min(indices):max(indices)+1]
    check(all(any(d["service"]=="WINUSB" and d["started"] and d["origin"]=="physical-ds4" for d in r["pnp"]) for r in active),"driver inactive")
check(all(r["physicalRaw"]==0 and len(r["raw"])<=1 for r in active),"physical or duplicate Raw Input")
frames=[r for r in active if r["raw"]]
for r in frames:
    pad=r["raw"][0]
    check(pad["origin"]=="virtual-usbip" and pad["mappedBytes"]>0,"virtual read failed")
    check(len(r["xinput"])==int(pad["pid"]=="028E"),"wrong XInput count")
    check(all(r["external"][k] in (5,32) for k in ("read","readWrite")),"physical handle accessible")
stages=[(pid,list(g)) for pid,g in groupby(frames,lambda r:r["raw"][0]["pid"])]
check([x[0] for x in stages]==(["09CC","028E","2069","09CC"] if result["model"]=="dualshock4" else ["028E","09CC","028E"]),"unexpected order")
lo,hi=ts(frames[0]["at"]),ts(frames[-1]["at"])
check(all(0<ts(b["at"])-ts(a["at"])<1.6 for a,b in zip(active,active[1:])),"WinUSB gap")
receivers={}
service=[x.split() for x in read(".jsonl.service")]
check(service[0][1:]==["HIDUSB","8","0"] and service[-1][1:]==["HIDUSB","8","0"],"missing native service baseline or restore")
switch=next(int(r[0]) for r in service if r[1]=="WINUSB")
start=next(int(r[0]) for r in service if r[1:]==["WINUSB","8","0"])
stop=next(int(r[0]) for r in service if int(r[0])>start and r[1:]!=["WINUSB","8","0"])
check(any(r[1:]==["HIDUSB","0","22"] and int(r[0])<switch for r in service),"no verified stop before binding")
for ext in ("-raw.log","-peer.log"):
    pid,elevated=read(ext+".role")[0].split()
    check(pid not in receivers,"duplicate observer")
    bins=[]
    for line in read(ext):
        t,*parts=line.split()
        if lo+1<=ts(t)<=hi:
            d={k:int(v) for k,v in (x.split("=") for x in parts)}
            check(not any(d[k] for k in ("physicalDS4","unknown","errors")),"unexpected input "+line)
            bins.append((ts(t),d))
    check(len(bins)>=hi-lo-2,"observer gap")
    counts=[]
    foreground=[]
    game=sys.argv[sys.argv.index("--game")+1] if "--game" in sys.argv else None
    focus=[(ts(line.split()[0]),line.split()[-1]) for line in read(ext+".focus")] if game else []
    for model,group in stages:
        key={"028E":"xbox360","09CC":"virtualDS4","2069":"ns"}[model]
        check(all(not any(d[k] for k in ("virtualDS4","xbox360","ns") if k!=key) for t,d in bins if ts(group[0]["at"])+1<=t<=ts(group[-1]["at"])),"mixed inputs")
        values=[d[key] for t,d in bins if ts(group[0]["at"])+1<=t<=ts(group[-1]["at"])]
        check(len(values)>=max(5,len(group)-3) and min(values)>0,"missing "+key)
        counts.append(sum(values))
        if game:
            seen=sum(1 for t,d in bins if ts(group[0]["at"])+1<=t<=ts(group[-1]["at"]) and d[key]>0 and any(abs(u-t)<0.15 and name=="pid="+game for u,name in focus))
            foreground.append(seen)
    edges=[list(map(int,l.split())) for l in read(ext+".edges")]
    expected=[0]+[{"09CC":3,"028E":1,"2069":4}[m] for m,_ in stages]+[0]
    check([e[2] for e in edges]==expected,"unexpected source transition")
    hz=edges[0][3]
    check(all(e[3]==hz and e[0]<=e[1] for e in edges),"invalid clock")
    check(edges[1][0]<switch<=start<=edges[1][1] and edges[-1][0]<=stop<=edges[-1][1],"native or virtual input outside driver interval")
    receivers[pid]=dict(last_native_before_winusb_ms=round(1000*(switch-edges[1][0])/hz,2),first_native_after_stop_ms=round(1000*(edges[-1][1]-stop)/hz,2),elevated=elevated,received=counts,game_pid=game,foreground_samples=foreground)
print(json.dumps(dict(result,transition_anomalies=transition,scope="mapped" if "--mapped-period" in sys.argv else "full",receivers=receivers,denied=2*len(frames),samples=len(active))))
