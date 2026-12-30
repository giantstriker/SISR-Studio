"""Check the shipping portable package, or build the legacy CLI development ZIP."""
import argparse
from pathlib import Path
from hashlib import sha256
import json
import struct
import re
import subprocess
import zipfile
import tempfile

root = Path(__file__).resolve().parents[2]
dist = root / "releases" / "rust"
report = root / "verification" / "rust"
zip_path = dist.parent / "packages" / "SISRStudio-Win64.zip"

def check_ui_hints(log, required=()):
    """Check every visible non-binding control, including different views of the same action."""
    seen = set()
    missing = []
    for line in log.read_text(encoding="utf-8").splitlines():
        screen, controls = json.loads(line)
        for action, label, found in controls:
            seen.add(action)
            if not found:
                missing.append((screen, action, label))
    assert seen and not missing, missing[:32]
    assert not set(required) - seen, sorted(set(required) - seen)
    return len(seen)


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
    with tempfile.TemporaryDirectory(prefix='SISR-broker-check-') as tmp:
        image = Path(tmp)/'SISR.Studio.QA.exe'
        expected = digest(exe.read_bytes())
        image.write_bytes(exe.read_bytes())
        assert digest(image.read_bytes()) == expected
        p = subprocess.run([str(image), '--gih-broker', 'invalid-pid'], cwd=tmp,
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
# Public sources intentionally exclude ten controller PNGs. Only carry a
# missing PNG forward from the known, clean 0.2.1 Alpha portable package.
LEGACY_ASSETS = {
    'assets/ps.png': '049b6bc006413da2d19382629d9d0a7ad98ef7b2e8fcdc0f8a1302868077721e',
    'assets/switch.png': '448534ed084c52a928e93a4d782f37c6a1a6d13a997d2e8642d3e5fdce6837fc',
    'assets/target_actionset.png': 'd31d057a036de748aa1f56d54155b1ad01426602e7aac291688b4518a1bd93f5',
    'assets/target_camera.png': '4825ec99694f00120ec730f56caa31736e72179fcd3a44363fbabd5e5a9a204e',
    'assets/target_gamepad.png': '6e7f5413e9f81a697ae7e01e42742b5a48a85edbd47890d18a17fba6c250ab25',
    'assets/target_keyboard.png': 'cd2030fc6daaa8dcc4845f8ee75cb4a0952122b1f8814331e65b8d516164e3df',
    'assets/target_mouse.png': '9b286f6d7515a8a34376186f5c0b574c942ebc766e3ebde1247e5536a08b6087',
    'assets/target_numpad.png': '18da8ded53904583dc8df202cb0fe2568c142db01421b096357ed9808d16308e',
    'assets/target_system.png': 'bbe721f792c0b64650adb959fc2d3c1730157e7a16df73f52a44d578e4f02e11',
    'assets/xbox.png': '18c65fe6870622cbd58ee221a3dd842ce77082420503990b56a309950fcb322b',
}
NOTICES = {f'Licenses/{name}.txt' for name in """
    MotionStudio-MIT SDL SISR Studio USBip viiper-licenses VIIPER
    """.split()}
PORTABLE = PINNED | ASSETS | NOTICES | {APP, 'Uninstall.exe', 'assets/app.ico',
                                       'templates/gamepad.vdf', 'templates/keyboard-mouse-fps.vdf'}


def check_install_manifest():
    source = (root/'installer/payload.rs').read_text(encoding='utf-8')
    block = source.split('pub const FILES:', 1)[-1].split('];', 1)[0]
    entries = re.findall(r'^\s*"([^"]+)",\s*$', block, flags=re.M)
    if len(entries) != len(PORTABLE) or set(entries) != PORTABLE:
        raise ValueError('Installer file list does not match the portable manifest')


def check_members(names):
    if len(names) != len({n.casefold() for n in names}):
        raise ValueError('Duplicate archive entries')
    files = set(n for n in names if not n.endswith('/'))
    dirs = set(names) - files
    extra_dirs = dirs - {'Data/', 'Drivers/', 'assets/', 'Licenses/', 'Engine/', 'templates/'}
    if files != PORTABLE or extra_dirs:
        raise ValueError(f'Missing: {sorted(PORTABLE-files)} unexpected: {sorted((files-PORTABLE)|extra_dirs)}')


def check_asset(name, data):
    if name not in LEGACY_ASSETS:
        raise ValueError(f'Unknown carried-over asset: {name}')
    source = root/name
    if source.is_file():
        if data != source.read_bytes():
            raise ValueError(f'Stale package asset: {name}')
    elif digest(data) != LEGACY_ASSETS[name]:
        raise ValueError(f'Unverified legacy asset: {name}')


def check_stage(stage, preparing=False):
    # Reject junctions and links before either copying or zipping. Never walk
    # through an unrecognized folder to discover its contents.
    check_install_manifest()
    names = []
    allowed = {name.split('/')[0] for name in PORTABLE if '/' in name} | {'Data'}
    def scan(folder):
        if getattr(folder.lstat(), 'st_file_attributes', 0) & 0x400 or folder.is_symlink():
            raise ValueError(f'Unexpected linked folder: {folder.name}')
        for path in folder.iterdir():
            name = path.relative_to(stage).as_posix()
            meta = path.lstat()
            if getattr(meta, 'st_file_attributes', 0) & 0x400 or path.is_symlink():
                raise ValueError(f'Unexpected link: {name}')
            if path.is_dir() and name in allowed:
                names.append(name+'/')
                scan(path)
            elif path.is_file() and name in PORTABLE and meta.st_nlink == 1:
                names.append(name)
                if name in LEGACY_ASSETS and (not preparing or not (root/name).is_file()):
                    check_asset(name, path.read_bytes())
            else:
                raise ValueError(f'Unexpected portable entry: {name}')
    scan(stage)
    check_members(names)


def check_payload(setup, payload, *, require_digest=False, original_name=None):
    offset = int.from_bytes(setup[-8:], 'little')
    if (setup[-16:-8] != b'SISRPAYL' or offset < 64 or offset+len(payload)+16 != len(setup)
            or setup[offset:-16] != payload):
        raise ValueError('Setup payload differs from portable ZIP')
    stub = setup[:offset]
    if pe_check(stub)['architecture'] != 'x64':
        raise ValueError('Invalid setup architecture')
    # Older published packages can still be inspected. New staged builds must
    # embed the digest that setup checks before it closes Studio.
    if original_name and original_name.encode('utf-16-le') not in stub:
        raise ValueError('Setup original filename does not match the release version')
    checksum = digest(payload)
    if require_digest and checksum.upper().encode('ascii') not in stub:
        raise ValueError('Setup is missing the matching embedded ZIP digest')
    return checksum


def release_names(directory):
    """Select one exact pair, even when several releases share a directory."""
    manifest = (root/'Cargo.toml').read_text(encoding='utf-8')
    package = re.search(r'(?ms)^\[package\][^\r\n]*\r?\n(.*?)(?=^\[|\Z)', manifest)
    match = package and re.search(r'(?m)^\s*version\s*=\s*"([\w.-]+)"', package[1])
    if not match:
        raise ValueError('Missing Cargo package version')
    expected = f'SISR-Studio-{match[1]}-'
    candidates = set()
    for path in directory.iterdir():
        m = re.fullmatch(r'(SISR-Studio-(?:\d+\.\d+\.\d+(?:-[\w.-]+)?-)?)'
                         r'(?:Portable-win-x64\.zip|Setup-win-x64\.exe)', path.name)
        if m:
            candidates.add(m[1])
    if expected in candidates:
        prefix = expected
    elif len(candidates) == 1:
        prefix = candidates.pop()
    elif not candidates:
        raise FileNotFoundError(f'No Studio package in {directory}')
    else:
        raise ValueError(f'Multiple Studio releases in {directory}, none matching {match[1]}')
    return prefix + 'Portable-win-x64.zip', prefix + 'Setup-win-x64.exe'


def check_portable(directory, require_staging=False):
    """Read-only shipping validation, without launching the installer or drivers."""
    if not __debug__:
        raise RuntimeError('Run without -O')
    check_install_manifest()
    zip_name, setup_name = release_names(directory)
    release = directory/zip_name
    setup = (directory/setup_name).read_bytes()
    payload = release.read_bytes()
    stage = directory/'SISR-Studio-Portable'
    staged = require_staging or stage.exists()
    checksum = check_payload(setup, payload, require_digest=staged or zip_name != ZIP,
                             original_name=setup_name if setup_name != SETUP else None)
    result = {'zip': release.name, 'setup': setup_name, 'bytes': len(payload), 'sha256': checksum,
              'setup_sha256': digest(setup), 'files': {}}
    del payload, setup
    if setup_name != SETUP:
        listing = directory / (setup_name.removesuffix('Setup-win-x64.exe') + 'SHA256.txt')
        if listing.exists():
            expected = [f"{result['setup_sha256'].upper()}  {setup_name}", f"{checksum.upper()}  {zip_name}"]
            if listing.read_text('ascii').splitlines() != expected:
                raise ValueError(f'Mismatched release checksums: {listing.name}')
    if staged:
        if not stage.is_dir():
            raise FileNotFoundError(stage)
        check_stage(stage)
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
            if name in LEGACY_ASSETS:
                check_asset(name, data)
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
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument('--stage', type=Path, metavar='DIR',
                        help='Check the clean portable staging tree before the packaging build')
    modes.add_argument('--portable', type=Path, metavar='DIR',
                        help='Check packaged ZIP and Setup in DIR. Without this option build the legacy CLI ZIP.')
    parser.add_argument('--report', type=Path, help='JSON report path for --portable')
    args = parser.parse_args()
    if args.stage is not None:
        if args.report:
            parser.error('--report requires --portable')
        check_stage(args.stage.absolute(), preparing=True)
        print('Verified staging contents and required legacy assets')
    elif args.portable is not None:
        info = check_portable(args.portable.resolve())
        dest = args.report or report/'portable-artifacts.json'
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(json.dumps(info, indent=2), encoding='utf-8')
        print(f"Verified {info['zip']}, {len(info['files'])} files and matching Setup payload")
    elif args.report:
        parser.error('--report requires --portable')
    else:
        package()
