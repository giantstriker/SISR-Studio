"""Windows live diagnostic. Requires a connected USB DS4 and the GameInput v0 include directory."""
from pathlib import Path
import argparse, subprocess as sp, sys, tempfile, time
qa=Path(__file__).resolve().parent
root=qa.parents[1]
p=argparse.ArgumentParser()
p.add_argument('--confirm-switch',action='store_true',required=True)
p.add_argument('--panel',action='store_true')
p.add_argument('--include',type=Path,required=True)
p.add_argument('--seconds',type=int,default=24)
p.add_argument('--swap-ab',action='store_true')
p.add_argument('--hold-native',action='store_true')
p.add_argument('--elevated-receivers',action='store_true')
p.add_argument('--invert-dpad',action='store_true')
p.add_argument('--ns',action='store_true')
p.add_argument('--cycle',action='store_true')
p.add_argument('--all-models',action='store_true')
args=p.parse_args()
if args.all_models:
    if args.seconds<60: p.error('Expected at least 60 seconds')
    args.cycle=True
if args.cycle and (args.ns or args.hold_native or args.seconds<45):
    p.error('Cycle requires at least 45 seconds without NS or hold-native')
if not 16<=args.seconds<=120:
    p.error('Expected 16 to 120 seconds')
sp.run(['pwsh','-NoProfile','-Command',"if(Get-Process 'SISR Studio','GIH.Switch','GIH.Mapped' -ErrorAction SilentlyContinue){throw 'Exit Studio and finish recovery first'}"],check=True)
import json
status=json.loads(sp.check_output([root/'releases/rust/sisr.exe','status']))
if any(status.get('usbip_'+kind+'_interfaces')!=0 for kind in ('xbox','ps','switch')) or status.get('winusb_attached') is not False:
    raise SystemExit('Expected native HID and no previous USB/IP controller output. Inspect sisr.exe status.')
d=Path(tempfile.mkdtemp(prefix='test-',dir=root/'.build'))
print('Capture directory',d,flush=True)
layout=root/'templates/gamepad.vdf'
if args.swap_ab:
    source=layout.read_text(encoding='utf8')
    a,b='xinput_button A,','xinput_button B,'
    if source.count(a)!=1 or source.count(b)!=1:
        raise ValueError('Expected one A and one B binding')
    layout=d/'swap-ab.vdf'
    layout.write_text(source.replace(a,'__swap_a__').replace(b,a).replace('__swap_a__',b),encoding='utf8')
if args.invert_dpad:
    source=layout.read_text(encoding='utf8')
    for direction in ('dpad','DPAD'):
        a,b=('xinput_button '+name+',' for name in (('dpad_up','dpad_down') if direction=='dpad' else ('DPAD_UP','DPAD_DOWN')))
        if source.count(a)!=1 or source.count(b)!=1:
            raise ValueError('Unexpected D-pad binding count')
        source=source.replace(a,'__swap_up__').replace(b,a).replace('__swap_up__',b)
    layout=d/'inverted.vdf'
    layout.write_text(source,encoding='utf8')
    sp.run([root/'releases/rust/sisr.exe','layout',layout],check=True)
cpp=root/'.build/tools/w64devkit/bin/g++.exe'
sp.run([cpp,qa/'pad-apis.cpp','-static','-ldinput8','-ldxguid','-lwinmm','-lsetupapi','-lhid','-o',d/'pad-apis.exe'],check=True)
sp.run([cpp,'-I'+str(args.include),qa/'game-input.cpp','-static','-o',d/'game-input.exe'],check=True)
sp.run(['dotnet','build',qa/'rawcheck','-c','Release','-o',d/'raw'],check=True)
def start(*cmd,**opts):
    return sp.Popen(cmd,cwd=d,creationflags=sp.CREATE_NO_WINDOW,**opts)
limit=str(args.seconds+70)
def receiver(name,panel=False):
    argv=[limit,name]+(['--panel'] if panel else [])
    if not args.elevated_receivers:
        return start(d/'raw/rawcheck.exe',*argv)
    # Only the built Raw Input observers run at game integrity. Leave all other probes ordinary.
    script = "$ErrorActionPreference='Stop'; $p=Start-Process -FilePath (Resolve-Path 'raw/rawcheck.exe').Path -WorkingDirectory (Get-Location).Path -Verb RunAs -WindowStyle Hidden -PassThru -ArgumentList '"+' '.join(argv)+"'; $p.WaitForExit(); exit $p.ExitCode"
    return start('pwsh','-NoProfile','-Command',script)
raw=receiver('session-raw.log',args.panel)
peer=receiver('session-peer.log')
obs=start('pwsh','-NoProfile','-File',qa/'observe.ps1','-Seconds',limit,'-Log','session.jsonl',*(['-HoldNative'] if args.hold_native else []))
with (d/'session-apis.jsonl').open('wb') as out:
    api=start('powershell.exe','-NoProfile','-File',qa/'pad-apis.ps1','-Probe',d/'pad-apis.exe','-Seconds',str(args.seconds//2+18),stdout=out,stderr=sp.STDOUT)
    deadline=time.monotonic()+35
    while not all((d/name).exists() and len((d/name).read_bytes().splitlines())>=3 for name in ("session.jsonl","session-raw.log","session-peer.log")):
        if time.monotonic()>deadline: raise RuntimeError("missing native baseline")
        time.sleep(.25)
    if not (d/'session.jsonl.service').exists(): raise RuntimeError("no physical service baseline")
    if any(proc.poll() is not None for proc in [api,raw,peer,obs]):
        raise RuntimeError('An observer exited before capture')
    with (d/'session.out').open('wb') as target:
        sp.run([root/'releases/rust/sisr.exe','steam-map-all' if args.all_models else 'steam-map-cycle' if args.cycle else 'steam-map-ns' if args.ns else 'steam-map','--layout',layout,'--seconds',str(args.seconds),'--confirm'],stdout=target,check=True)
    time.sleep(5)
    if not args.ns and not args.cycle:
      with (d/'timeline.json').open('wb') as summary:
        sp.run([sys.executable,qa/'steam-timeline.py',d/'session'],stdout=summary,check=True)
    sp.run([sys.executable,qa/('audit-cycle.py' if args.cycle else 'audit-ns.py' if args.ns else 'audit-steam-map.py'),d/'session','--dual',*(['--hold-native'] if args.hold_native else [])],check=True)
# All read-only monitors have bounded durations and exit on their own.
