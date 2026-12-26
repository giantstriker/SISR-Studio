param(
  [string]$Tools=$PSScriptRoot,
  [string]$Source = "$PSScriptRoot\Gih.c",
  [string]$OutDir = "$PSScriptRoot\build"
)
$ErrorActionPreference='Stop'
$Source=(Resolve-Path -LiteralPath $Source).Path
$OutDir=(New-Item -ItemType Directory -Force -Path $OutDir).FullName
$stem=Join-Path $OutDir ([IO.Path]::GetFileNameWithoutExtension($Source))
$vc="$Tools\Contents\VC\Tools\MSVC\14.44.35207"
$bin="$vc\bin\Hostx64\x64"
$wdk="$Tools\microsoft.windows.wdk.x64\c"
$sdk="$Tools\microsoft.windows.sdk.cpp\c"
$ver='10.0.26100.0'
$inc=@("$wdk\Include\$ver\km","$wdk\Include\$ver\km\crt","$wdk\Include\wdf\kmdf\1.31","$sdk\Include\$ver\shared","$vc\include","$sdk\Include\$ver\ucrt","$sdk\Include\$ver\um") | ForEach-Object {"/external:I$_"}
$defines=@('_AMD64_','AMD64','WIN64','_WIN64','_WIN32_WINNT=0x0A00','WINVER=0x0A00','NTDDI_VERSION=0x0A000008','KMDF_VERSION_MAJOR=1','KMDF_VERSION_MINOR=31','KMDF_MINIMUM_VERSION_REQUIRED=31','DEPRECATE_DDK_FUNCTIONS=1') | ForEach-Object {"/D$_"}
& "$bin\cl.exe" /nologo /c /TC /kernel /Zp8 /W4 /GS /Oi /O2 /Gy /Zl /utf-8 /X /external:W0 @defines @inc "/Fo$stem.obj" "$Source"
if ($LASTEXITCODE) {throw "cl.exe exit $LASTEXITCODE"}
& "$bin\link.exe" /nologo /DRIVER /MACHINE:X64 /NODEFAULTLIB /SUBSYSTEM:NATIVE,10.00 /ENTRY:FxDriverEntry /INCREMENTAL:NO /OPT:REF /OPT:ICF /NXCOMPAT /DYNAMICBASE /RELEASE "/OUT:$stem.sys" "/LIBPATH:$wdk\Lib\$ver\km\x64" "/LIBPATH:$wdk\Lib\wdf\kmdf\x64\1.31" "$stem.obj" WdfDriverEntry.lib WdfLdr.lib ntoskrnl.lib hal.lib wmilib.lib BufferOverflowFastFailK.lib
if ($LASTEXITCODE) {throw "link.exe exit $LASTEXITCODE"}
& "$bin\dumpbin.exe" /nologo /headers /imports "$stem.sys" | Set-Content "$stem.pe.txt"
if ($LASTEXITCODE) {throw "dumpbin.exe exit $LASTEXITCODE"}
Get-FileHash -Algorithm SHA256 "$stem.sys" | Format-List



