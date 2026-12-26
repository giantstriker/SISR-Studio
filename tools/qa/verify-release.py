"""Check the shipping portable package, or build the legacy CLI development ZIP."""
import argparse
from pathlib import Path
from hashlib import sha256
import json
import struct
import subprocess
import zipfile

root = Path(__file__).resolve().parents[2]
dist = root / "releases" / "rust"
report = root / "verification" / "rust"
zip_path = dist.parent / "packages" / "SISRStudio-Win64.zip"

def pe_check(data):
    def u32(at):
        return struct.unpack_from("<I",data,at)[0]
    def u16(at):
        return struct.unpack_from("<H",data,at)[0]
    assert data[:2] == b'MZ', 'Invalid executable header'
    pe = u32(60)
    assert data[pe:pe+4]==b'PE\0\0'
    opt = pe+24
    assert (u16(pe+4), u16(opt)) in {(0x8664, 0x20b), (0x14c, 0x10b)}, 'Unsupported PE architecture'
    is64 = u16(opt)==0x20b
    dirs = opt+(112 if is64 else 96)
    sect = opt + u16(pe+20)
    def file_offset(rva):
        for s in range(sect,sect+40*u16(pe+6),40):
            start = u32(s+12)
            if start <= rva < start+u32(s+16):
                return u32(s+20)+rva-start
        raise ValueError(f"Unknown RVA {rva}")
    def names(index,width,field):
        if not u32(dirs+8*index): return
        pos=file_offset(u32(dirs+8*index))
        while u32(pos+field):
            pos2=file_offset(u32(pos+field))
            yield data[pos2:data.index(b'\0',pos2)].decode('ascii').lower()
            pos+=width
    imports=sorted(set(names(1,20,12))|set(names(13,32,4)))
    assert 'gih.dll' not in imports, 'GIH access must use the native driver interface'
    cli=struct.unpack_from("<II",data,dirs+14*8)
    assert cli==(0,0), "managed PE"
    assert not any(x.startswith(('coreclr','clr.','clrjit','hostfxr','hostpolicy','mscoree','wpfgfx','presentationcore','presentationframework','windowsbase','mscorlib')) for x in imports),imports
    return dict(architecture="x64" if is64 else "x86",cli=cli,imports=imports)

def digest(data):
    return sha256(data).hexdigest()

def check_access_client(exe):
    # Optimized comparisons need not contain the complete flag as a string.
    # A non-numeric PID is rejected before opening any process or driver.
    p = subprocess.run([str(exe), '--gih-broker', 'invalid-pid'],
                       capture_output=True, timeout=10, creationflags=subprocess.CREATE_NO_WINDOW)
    assert p.returncode == 1 and '无效进程'.encode() in p.stderr, 'GIH broker did not reject invalid PID'

# The shipping bundle differs from releases/rust (the CLI development tree).
# Keep the explicit list independent of whichever staging tree happens to exist.
APP = 'SISR Studio.exe'
ZIP = 'SISR-Studio-Portable-win-x64.zip'
SETUP = 'SISR-Studio-Setup-win-x64.exe'
DRIVERS = {
    'Drivers/USBip-0.9.8.1-x64.exe': '38cad6d4432b52d5bb9409d9ad03b72fdffc4ada4cd3a48fbeca1a2752a8518a',
    'Drivers/HidHide-1.5.230-x64.exe': 'f4bbbcb82e6258641b887c74bc81c4c5f66e4aa811808dfc304347687b7605f6',
}
PINNED = set(DRIVERS) | {'GIH.Switch.exe', 'GIH.Mapped.exe', 'Engine/sisrcore.dll',
                         'Engine/SDL3.dll', 'Engine/StudioPads.dll',
                         'Engine/vcruntime140.dll', 'Engine/vcruntime140_1.dll'}
ASSETS = {f'assets/{name}.png' for name in """
    app ps switch xbox steam-hero steam-logo steam-portrait steam-wide
    target_actionset target_camera target_gamepad target_keyboard target_mouse target_numpad target_system
    """.split()}
NOTICES = {f'Licenses/{name}.txt' for name in """
    MotionStudio-MIT SDL SISR Studio USBip viiper-licenses VIIPER
    """.split()}
PORTABLE = PINNED | ASSETS | NOTICES | {APP, 'Uninstall.exe', 'assets/app.ico',
                                       'templates/gamepad.vdf', 'templates/keyboard-mouse-fps.vdf'}


def check_members(names):
    if len(names) != len({n.casefold() for n in names}):
        raise ValueError('Duplicate archive entries')
    files = set(n for n in names if not n.endswith('/'))
    dirs = set(names) - files
    extra_dirs = dirs - {'Data/', 'Drivers/', 'assets/', 'Licenses/', 'Engine/', 'templates/'}
    if files != PORTABLE or extra_dirs:
        raise ValueError(f'Missing: {sorted(PORTABLE-files)} unexpected: {sorted((files-PORTABLE)|extra_dirs)}')


def check_payload(setup, payload):
    offset = int.from_bytes(setup[-8:], 'little')
    if (setup[-16:-8] != b'SISRPAYL' or offset < 64 or offset+len(payload)+16 != len(setup)
            or setup[offset:-16] != payload):
        raise ValueError('Setup payload differs from portable ZIP')
    if pe_check(setup[:offset])['architecture'] != 'x64':
        raise ValueError('Invalid setup architecture')


def check_portable(directory, require_staging=False):
    """Read-only shipping validation, without launching the installer or drivers."""
    if not __debug__:
        raise RuntimeError('Run without -O')
    release = directory/ZIP
    setup = (directory/SETUP).read_bytes()
    payload = release.read_bytes()
    check_payload(setup, payload)
    result = {'zip': release.name, 'bytes': len(payload), 'sha256': digest(payload),
              'setup_sha256': digest(setup), 'files': {}}
    del payload, setup
    stage = directory/'SISR-Studio-Portable'
    if require_staging or stage.exists():
        if not stage.is_dir():
            raise FileNotFoundError(stage)
        check_members([p.relative_to(stage).as_posix() for p in stage.rglob('*') if p.is_file()])
        result['staging_checked'] = True
    else:
        result['staging_checked'] = False
    with zipfile.ZipFile(release) as archive:
        check_members(archive.namelist())
        exe = archive.read(APP)
        for name in sorted(PORTABLE):
            data = archive.read(name)
            record = {'sha256': digest(data), 'size': len(data)}
            result['files'][name] = record
            assert data, name
            if result['staging_checked']:
                path = stage/name
                assert path.resolve().is_relative_to(stage.resolve()) and path.read_bytes() == data, name
            if name.endswith(('.dll', '.exe')):
                record['pe'] = pe_check(data)
                # The vendor x64 driver bundles use x86 bootstrap executables.
                if name not in DRIVERS:
                    assert record['pe']['architecture'] == 'x64', name
            if name in PINNED:
                assert record['sha256'].upper().encode() in exe, f'Unpinned binary: {name}'
            if name in DRIVERS:
                assert record['sha256'] == DRIVERS[name], name
            if name.startswith(('Licenses/', 'templates/')) or name.startswith(('assets/steam-', 'assets/app.')):
                source = root/('tools/installer/USBip.txt' if name == 'Licenses/USBip.txt' else name)
                assert source.read_bytes() == data, f'Stale package asset: {name}'
        check_embedded_icons(archive.read('assets/app.ico'), exe)
    return result


def check_embedded_icons(ico, exe):
    count = struct.unpack_from('<H', ico, 4)[0]
    assert count > 0
    for i in range(count):
        size, start = struct.unpack_from('<II', ico, 14+16*i)
        assert size and start+size <= len(ico) and ico[start:start+size] in exe, 'Stale SISR icon resource'


def package():
    report.mkdir(exist_ok=True, parents=True)
    zip_path.parent.mkdir(parents=True, exist_ok=True)
    files=['README.md', 'README.zh-CN.md', 'docs/USER-GUIDE.md', 'docs/USER-GUIDE.zh-CN.md', 'templates/gamepad.vdf']+['SISR Studio.exe','sisr.exe','GIH.Switch.exe','GIH.Mapped.exe','Engine/vcruntime140.dll','Engine/vcruntime140_1.dll','Engine/sisrcore.dll','Engine/SDL3.dll','Engine/StudioPads.dll',
           'Drivers/USBip-0.9.8.1-x64.exe']
    for folder,exts in [('assets',{'.ico','.png'}),('Licenses',{'.txt'})]:
        # Only include notices distributed in this source tree.
        files.extend(sorted(f.relative_to(dist).as_posix() for f in (dist/folder).iterdir()
                            if f.suffix.lower() in exts and (folder != 'Licenses' or f.name == 'USBip.txt' or (root/folder/f.name).is_file())))
    assert [n for n in files if '/' not in n and n.lower().endswith('.exe')] == ['SISR Studio.exe','sisr.exe','GIH.Switch.exe','GIH.Mapped.exe']
    for role in ('portrait','wide','hero','logo'):
        asset=f'assets/steam-{role}.png'
        assert asset in files and (dist/asset).read_bytes()==(root/asset).read_bytes(), asset
    records={}
    for name in files:
        item=dist/name
        assert item.resolve().is_relative_to(dist.resolve()) and item.is_file()
        data=item.read_bytes()
        records[name]=dict(sha256=digest(data),size=len(data))
        if item.suffix.lower() in {'.exe','.dll'}:
            records[name]['pe']=pe_check(data)
    assert records['sisr.exe']['sha256']==digest((root/'tools/cli/sisr.exe').read_bytes())
    assert records['GIH.Mapped.exe']['sha256']==digest((root/'tools/mapped-output/GIH.Mapped.exe').read_bytes())
    assert records['GIH.Switch.exe']['sha256']==digest((root/'Switcher/out/GIH.Switch.exe').read_bytes())
    assert records['SISR Studio.exe']['sha256']==digest((root/'target/release/sisr-studio.exe').read_bytes())
    assert records['Drivers/USBip-0.9.8.1-x64.exe']['sha256']=='38cad6d4432b52d5bb9409d9ad03b72fdffc4ada4cd3a48fbeca1a2752a8518a'
    assert records['Licenses/USBip.txt']['sha256']==digest((root/'tools/installer/USBip.txt').read_bytes())
    # Copied assets can retain an old mtime and leave a stale windres object.
    for ext in ('png','ico'):
        assert records['assets/app.'+ext]['sha256']==digest((root/('assets/app.'+ext)).read_bytes())
    ico=(dist/'assets/app.ico').read_bytes()
    exe=(dist/'SISR Studio.exe').read_bytes()
    check_embedded_icons(ico, exe)
    for part in ('Engine/sisrcore.dll', 'GIH.Switch.exe', 'GIH.Mapped.exe'):
        assert records[part]['sha256'].upper().encode() in exe, f'Unpinned binary: {part}'
    check_access_client(dist/'SISR Studio.exe')
    tmp=zip_path.with_suffix('.tmp.zip')
    with zipfile.ZipFile(tmp,'w',zipfile.ZIP_DEFLATED,compresslevel=6) as z:
        for name in files:
            z.write(dist/name,name)
    with zipfile.ZipFile(tmp) as z:
        assert z.testzip() is None and z.namelist()==files
        for name in files:
            assert digest(z.read(name))==records[name]['sha256']
    tmp.replace(zip_path)
    result={'zip':zip_path.name,'bytes':zip_path.stat().st_size,'sha256':digest(zip_path.read_bytes()),'files':records}
    (report/'artifacts.json').write_text(json.dumps(result,indent=2),encoding='utf-8')
    print(zip_path.name,len(records),'files',result['bytes'],'bytes',result['sha256'])
    for name,entry in records.items():
        if 'pe' in entry:
            print(name,entry['pe']['architecture'],'CLI',entry['pe']['cli'],[n for n in entry['pe']['imports'] if 'vcruntime' in n])
if __name__=='__main__':
    if not __debug__: raise RuntimeError('Run without -O')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--portable', type=Path, metavar='DIR',
                        help='Check packaged ZIP and Setup in DIR. Without this option build the legacy CLI ZIP.')
    parser.add_argument('--report', type=Path, help='JSON report path for --portable')
    args = parser.parse_args()
    if args.portable is not None:
        info = check_portable(args.portable.resolve())
        dest = args.report or report/'portable-artifacts.json'
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(json.dumps(info, indent=2), encoding='utf-8')
        print(f"Verified {info['zip']}, {len(info['files'])} files and matching Setup payload")
    elif args.report:
        parser.error('--report requires --portable')
    else:
        package()
