param([string]$Tools = (Join-Path $PSScriptRoot 'tools'))
$ErrorActionPreference="Stop"
$tools=(Resolve-Path $Tools).Path
$bin=Join-Path $tools 'Contents\VC\Tools\MSVC\14.44.35207\bin\Hostx64\x64'
$out=Join-Path $PSScriptRoot 'build'
New-Item -ItemType Directory -Force $out | Out-Null
& "$bin\cl.exe" /nologo /TC /W4 /GS- /Zl /O2 "$PSScriptRoot\PolicyTests.c" "/Fo$out\PolicyTests.obj" "/Fe$out\PolicyTests.exe" /link /NODEFAULTLIB /SUBSYSTEM:CONSOLE /ENTRY:mainCRTStartup
if($LASTEXITCODE){throw "policy compile"}
& "$out\PolicyTests.exe"
if($LASTEXITCODE){throw "policy test $LASTEXITCODE"}
"PASS policy"
& "$PSScriptRoot\build.ps1" -Tools $tools
