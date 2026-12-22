[CmdletBinding()]
param([switch]$Check,[switch]$Tests,[switch]$Format,[switch]$Publish,[switch]$Online)
$ErrorActionPreference = 'Stop'
if ($Check -and $Publish) { throw 'Cannot publish a check-only build' }
$root = $PSScriptRoot
$mapped = $false
# Restore the caller's process environment before unmapping the temporary drive.
$previousEnv = @{}
foreach ($key in 'TEMP','TMP','PATH','RUSTC','CARGO_HOME','CARGO_TARGET_DIR','RUSTFLAGS') {
    $previousEnv[$key] = [Environment]::GetEnvironmentVariable($key,'Process')
}
Push-Location $root
try {
    # GNU resource and linker tools need a short path without spaces.
    $drive = @('R:', 'Q:', 'T:', 'U:', 'V:') | Where-Object { -not (Test-Path "$_\") } | Select-Object -First 1
    if (!$drive) { throw 'No free build drive' }
    subst.exe $drive $root
    if ($LASTEXITCODE) { throw 'Cannot map the build directory' }
    $mapped = $true
    Set-Location "$drive\"
    $rust = "$drive\.build\tools\rust"
    if (!(Test-Path "$rust\bin\rustc.exe")) {
        $compiler = rustup which --toolchain stable-x86_64-pc-windows-gnu rustc
        if ($LASTEXITCODE) { throw 'Install Rust stable-x86_64-pc-windows-gnu' }
        $rust = Split-Path -Parent (Split-Path -Parent $compiler)
    }
    $env:RUSTC = "$rust\bin\rustc.exe"
    if (!(Test-Path $env:RUSTC)) { throw 'Missing local Rust toolchain under .build\tools\rust' }
    $env:CARGO_HOME = "$drive\.build\cargo"
    $env:PATH = "$rust\bin;$drive\.build\tools\w64devkit\bin;$env:PATH"
    $env:TEMP = $env:TMP = "$drive\.build\buildtemp"
    [IO.Directory]::CreateDirectory($env:TEMP) | Out-Null
    $env:RUSTFLAGS = "--sysroot=$rust -Clink-arg=--stack=8388608 -Clinker=rust-lld -Clinker-flavor=ld.lld -Clink-self-contained=yes"
    $env:CARGO_TARGET_DIR = "$drive\target"
    if ($Online) {
        cargo fetch --locked --target x86_64-pc-windows-gnu
        if ($LASTEXITCODE) { throw 'Cargo fetch failed' }
    }
    if ($Format) { cargo fmt; if ($LASTEXITCODE) { throw 'rustfmt failed' } }
    if ($Tests) { cargo test --workspace --offline --locked --release -j 6; if ($LASTEXITCODE) { throw 'Rust tests failed' } }
    if ($Check) { cargo check --offline --locked --release -j 6 }
    else { cargo build --offline --locked --release -j 6 }
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    if ($Publish) {
        foreach ($required in 'Engine\vcruntime140.dll','Engine\vcruntime140_1.dll','Engine\sisrcore.dll','Engine\SDL3.dll','Engine\StudioPads.dll','Licenses\Gamepad-HidHide.txt','Drivers\USBip-0.9.8.1-x64.exe') {
            if (!(Test-Path -LiteralPath $required -PathType Leaf)) { throw "Missing $required. See docs/BUILD.md before publishing." }
        }
        $dist = Join-Path $root 'releases\rust'
        [IO.Directory]::CreateDirectory($dist) | Out-Null
        Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\sisr-studio.exe" -Destination "$dist\SISR Studio.exe" -Force
        [IO.Directory]::CreateDirectory("$dist\Drivers") | Out-Null
        Copy-Item -LiteralPath 'Drivers\USBip-0.9.8.1-x64.exe' -Destination "$dist\Drivers" -Force
        foreach ($folder in 'assets','Engine','Licenses') {
            $dest = Join-Path $dist $folder
            [IO.Directory]::CreateDirectory($dest) | Out-Null
            Get-ChildItem -File -LiteralPath (Join-Path $root $folder) | Copy-Item -Destination $dest -Force
        }
        Copy-Item -LiteralPath 'tools/installer/USBip.txt' -Destination "$dist/Licenses" -Force
        Write-Host "Published $dist\SISR Studio.exe"
    }
} finally {
    foreach ($key in $previousEnv.Keys) {
        [Environment]::SetEnvironmentVariable($key,$previousEnv[$key],'Process')
    }
    Pop-Location
    if ($mapped) { subst.exe $drive /D }
}
