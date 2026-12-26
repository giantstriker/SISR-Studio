"""Correlate local Steam controller events with observer samples. No raw log export."""
import json
import re
import sys
import winreg
from datetime import datetime
from pathlib import Path

def stamp(text):
    return datetime.fromisoformat(re.sub(r'(\.\d{6})\d+', r'\1', text)).timestamp()

def timeline(prefix):
    def lines(ext):
        return Path(prefix+ext).read_text(encoding='utf-8-sig').splitlines()
    rows=[s for s in map(json.loads,lines('.jsonl')) if s.get('xinput')]
    if len(rows)<2:
        raise ValueError('No mapped session')
    start,end=stamp(rows[0]['at']),stamp(rows[-1]['at'])
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER,r'Software\Valve\Steam') as key:
        log=Path(winreg.QueryValueEx(key,'SteamPath')[0])/'logs/controller.txt'
    categories={
        'hid_closed':'Controller device closed after hid_read failure',
        'ps4_hid':'Controller using HIDAPI driver, vid=0x054c, pid=0x09cc',
        'xbox_found':r'Product:\s+Xbox 360 Controller',
        'xinput_slot_reserved':'Steam Controller reserving XInput slot',
        'controller_mask_checked':'Opted-in Controller Mask for AppId',
        'activation_queued':'Queueing activation for controller',
    }
    events=[]
    with log.open(encoding='utf8',errors='replace') as f:
        for line in f:
            if not line.startswith('[') or line[20:22]!='] ': continue
            try: t=stamp(line[1:20])
            except ValueError: continue
            if not start-6<=t<=end+6: continue
            for name,pattern in categories.items():
                if re.search(pattern,line):
                    events.append(dict(at=line[1:20],event=name))
                    break
    gaps=[]
    for suffix in ('-raw.log','-peer.log'):
        if not Path(prefix+suffix).is_file(): continue
        for line in lines(suffix):
            when,*fields=line.split()
            t=stamp(when)
            if not start+1<=t<=end or int(dict(f.split('=') for f in fields)['xbox360']): continue
            before=max((s for s in rows if stamp(s['at'])<=t-1),key=lambda s:s['at'],default=None)
            after=min((s for s in rows if stamp(s['at'])>=t),key=lambda s:s['at'],default=None)
            around=[s for s in rows if t-1<=stamp(s['at'])<=t]
            delta=None
            if before and after and stamp(after['at'])-stamp(before['at'])<=3.1:
                delta=(after['xinput'][0]['packet']-before['xinput'][0]['packet'])%2**32
            gaps.append(dict(observer=suffix,window_end=when,bracketing_packet_delta=delta,
                hid_bytes=[p.get('mappedBytes') for s in around for p in s.get('raw',[]) if p['origin']=='virtual-usbip']))
    return dict(mapping=json.loads(lines('.out')[0]).get('mapping'),first_output=rows[0]['at'],
        last_output=rows[-1]['at'],steam_events=events,wm_input_gaps=gaps)

if __name__=='__main__':
    print(json.dumps(timeline(sys.argv[1]),indent=2))
