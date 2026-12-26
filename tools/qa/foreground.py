"""Summarize foreground samples for the selected game PID during mapped output."""
import json,sys,runpy
from pathlib import Path
from datetime import datetime
def ts(s): return datetime.fromisoformat(s[:26]+s[-6:]).timestamp()
def report(prefix,pid):
    audit=runpy.run_path(str(Path(__file__).with_name('audit-steam-map.py')))['audit']
    result=audit(prefix,True)
    rows=[json.loads(line) for line in Path(prefix+'.jsonl').read_text(encoding='utf-8-sig').splitlines()]
    frames=[r for r in rows if r.get('xinput')]
    start,end=ts(frames[0]['at']),ts(frames[-1]['at'])
    listeners={}
    for ext in ('-raw.log','-peer.log'):
        p=prefix+ext
        observer,elevated=Path(p+'.role').read_text().split()
        focus=Path(p+'.focus').read_text().splitlines()
        data=Path(p).read_text().splitlines()
        windows=[]
        for i in range(1,min(len(focus),len(data))):
            if not all(focus[j].endswith('pid='+pid) for j in (i-1,i)): continue
            t,*fields=data[i].split()
            if start+1<=ts(t)<=end and abs(ts(focus[i].split()[0])-ts(t))<0.1:
                windows.append(int(dict(k.split('=') for k in fields)['xbox360']))
        if len(windows)<5 or min(windows)<=0: raise ValueError('insufficient game foreground evidence')
        times=[ts(line.split()[0]) for line in focus if line.endswith('pid='+pid)]
        active=[r['xinput'][0] for r in frames if any(abs(ts(r['at'])-t)<0.55 for t in times)]
        peaks={axis:max((abs(sample[axis]) for sample in active),default=0) for axis in ('lx','ly','rx','ry','lt','rt')}
        buttons=[]
        for line in Path(p+'.buttons').read_text().splitlines():
            when,slot,value=line.split()
            if int(value)>0 and start<=ts(when)<=end and any(abs(ts(when)-t)<0.55 for t in times):
                buttons.append(hex(int(value)))
        listeners[observer]=dict(peak_abs=peaks,button_masks=buttons,elevated=elevated=='True',foreground_windows=len(windows),messages=sum(windows))
    if len(listeners)!=2: raise ValueError('duplicate observer')
    result.update(foreground_pid=pid,observers=listeners)
    return result
if __name__=='__main__': print(json.dumps(report(*sys.argv[1:]),indent=2))
