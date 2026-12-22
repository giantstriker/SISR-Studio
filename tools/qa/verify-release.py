"""Build and inspect an allowlisted standalone Windows package. Python is only used for release QA."""
from pathlib import Path
from hashlib import sha256
import json
import struct
import zipfile

root = Path(__file__).resolve().parents[2]
dist = root / "releases" / "rust"
report = root / "verification" / "rust"
report.mkdir(exist_ok=True,parents=True)
zip_path = dist.parent / "packages" / "SteamInputStudio-Rust-Win64.zip"
zip_path.parent.mkdir(parents=True, exist_ok=True)

def pe_check(data):
    def u32(at):
        return struct.unpack_from("<I",data,at)[0]
    def u16(at):
        return struct.unpack_from("<H",data,at)[0]
    pe = u32(60)
    assert data[pe:pe+4]==b'PE\0\0'
    opt = pe+24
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
    cli=struct.unpack_from("<II",data,dirs+14*8)
    assert cli==(0,0), "managed PE"
    assert not any(x.startswith(('coreclr','clr.','clrjit','hostfxr','hostpolicy','mscoree','wpfgfx','presentationcore','presentationframework','windowsbase','mscorlib')) for x in imports),imports
    return dict(architecture="x64" if is64 else "x86",cli=cli,imports=imports)

def digest(data):
    return sha256(data).hexdigest()

def package():
    files=['SteamInputStudio.exe','Engine/sisrcore.dll','Engine/SDL3.dll','Engine/StudioPads.dll',
           'Drivers/HidHide_1.5.230_x64.exe','Drivers/USBip-0.9.8.1-x64.exe']
    for folder,exts in [('assets',{'.ico','.png'}),('Licenses',{'.txt'})]:
        files.extend(sorted(f.relative_to(dist).as_posix() for f in (dist/folder).iterdir() if f.suffix.lower() in exts))
    records={}
    for name in files:
        item=dist/name
        assert item.resolve().is_relative_to(dist.resolve()) and item.is_file()
        data=item.read_bytes()
        records[name]=dict(sha256=digest(data),size=len(data))
        if item.suffix.lower() in {'.exe','.dll'}:
            records[name]['pe']=pe_check(data)
    assert records['SteamInputStudio.exe']['sha256']==digest((root/'target/release/steam-input-studio.exe').read_bytes())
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
    package()
