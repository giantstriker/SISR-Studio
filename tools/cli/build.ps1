# Compile a console program without Cargo or changes to the Studio build tree.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../..").Path
$rust = "$root\.build\tools\rust"
$oldPath = $env:PATH
$oldTemp = $env:TEMP
$oldTmp = $env:TMP
Push-Location $PSScriptRoot
try {
    $env:PATH = "$rust\bin;$root\.build\tools\w64devkit\bin;$oldPath"
    $env:TEMP = $env:TMP = $PSScriptRoot
    & "$rust\bin\rustc.exe" --edition=2024 --target x86_64-pc-windows-gnu --sysroot "$rust" -Clinker=rust-lld '-Clinker-flavor=ld.lld' -Clink-self-contained=yes -Clink-arg=--stack=8388608 -Copt-level=s -Cstrip=symbols -Cpanic=abort main.rs -o sisr.exe
    if ($LASTEXITCODE) { throw "CLI build failed ($LASTEXITCODE)" }
    Get-FileHash -LiteralPath "$PSScriptRoot/sisr.exe" -Algorithm SHA256
} finally {
    $env:PATH = $oldPath
    $env:TEMP = $oldTemp
    $env:TMP = $oldTmp
    Pop-Location
}

