[CmdletBinding()]
param([switch]$Check,[switch]$Tests,[switch]$DebugTests,[switch]$Format,[switch]$Publish,[switch]$Online)
$ErrorActionPreference = 'Stop'
if ($Check -and $Publish) { throw 'Cannot publish a check-only build' }
$root = $PSScriptRoot
$mapped = $false
# Restore the caller's process environment before unmapping the temporary drive.
$previousEnv = @{}
foreach ($key in 'TEMP','TMP','PATH','RUSTC','CARGO_HOME','CARGO_TARGET_DIR','RUSTFLAGS','CARGO_PROFILE_TEST_DEBUG','CARGO_PROFILE_TEST_INCREMENTAL','GIH_SWITCH_SHA256','GIH_MAPPED_SHA256','SISR_BUILD_INPUT_SHA256') {
    $previousEnv[$key] = [Environment]::GetEnvironmentVariable($key,'Process')
}
# Cargo's timestamp check can miss older files copied from another checkout.
# Track the content of all application inputs without invalidating dependencies.
function Get-StudioInputDigest {
    $paths = [System.Collections.Generic.List[string]]::new()
    foreach ($folder in 'src','examples','templates') {
        foreach ($file in Get-ChildItem -LiteralPath (Join-Path $root $folder) -File -Recurse) {
            $paths.Add([IO.Path]::GetRelativePath($root,$file.FullName))
        }
    }
    foreach ($file in 'Cargo.toml','Cargo.lock','resources.rc','installer/version.rs','assets/app.ico','build.rs') {
        $paths.Add($file)
    }
    $paths.Sort([StringComparer]::Ordinal)
    $inputs = foreach ($relative in $paths) {
        $hash = (Get-FileHash -LiteralPath (Join-Path $root $relative) -Algorithm SHA256).Hash
        "$relative $hash"
    }
    $bytes = [Text.Encoding]::UTF8.GetBytes(($inputs -join "`n"))
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
}
Push-Location $root
try {
    $helper = Join-Path $root 'Switcher/out/GIH.Switch.exe'
    if ($Publish -or !(Test-Path $helper) -or (Get-ChildItem Switcher -File -Include *.cs,*.csproj -Recurse | Where-Object { $_.DirectoryName -eq (Join-Path $root 'Switcher') -and $_.LastWriteTimeUtc -gt (Get-Item $helper).LastWriteTimeUtc })) { & ./Switcher/build.ps1 }
    $env:GIH_SWITCH_SHA256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $helper).Hash
    & ./tools/cli/build.ps1
    $outputHelper = Join-Path $root 'tools/mapped-output/GIH.Mapped.exe'
    $mappedSources = Get-Item tools/mapped-output/*.go, tools/mapped-output/import.go.inc, tools/mapped-output/build.ps1, relay/build-engine.ps1
    $mappedSources += Get-ChildItem -LiteralPath relay/overlay/VIIPER -Recurse -File
    # Stale or missing overlays are invisible to the mapped binary hash check.
    # Refresh both the map and the output helper on every publishing build.
    if ($Publish -or !(Test-Path $outputHelper) -or !(Test-Path '.build/rust-ui/go/overlay.json') -or
        ($mappedSources | Where-Object { $_.LastWriteTimeUtc -gt (Get-Item $outputHelper).LastWriteTimeUtc })) {
        $stageArgs = @('-NoProfile', '-File', "$root/relay/build-engine.ps1", '-StageOnly')
        if ($Online) { $stageArgs += '-Online' }
        & pwsh.exe @stageArgs
        if ($LASTEXITCODE) { throw 'Engine staging or validation failed' }
        & ./tools/mapped-output/build.ps1
    }
    $env:GIH_MAPPED_SHA256=(Get-FileHash -Algorithm SHA256 -LiteralPath $outputHelper).Hash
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
    $env:SISR_BUILD_INPUT_SHA256 = Get-StudioInputDigest
    if ($DebugTests) {
        # Keep overflow and debug assertions enabled without shipping symbols or incremental caches.
        $env:CARGO_PROFILE_TEST_DEBUG = '0'
        $env:CARGO_PROFILE_TEST_INCREMENTAL = 'false'
        cargo test --workspace --offline --locked -j 5
        if ($LASTEXITCODE) { throw 'Rust debug tests failed' }
    }
    if ($Tests) { cargo test --workspace --offline --locked --release -j 6; if ($LASTEXITCODE) { throw 'Rust tests failed' } }
    if ($Check) { cargo check --offline --locked --release -j 6 }
    else { cargo build --offline --locked --release -j 6 }
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    if ($env:SISR_BUILD_INPUT_SHA256 -ne (Get-StudioInputDigest)) {
        throw 'Studio source changed during compilation. Rerun the build before publishing.'
    }
    if ($Publish) {
        foreach ($required in 'Engine\vcruntime140.dll','Engine\vcruntime140_1.dll','Engine\sisrcore.dll','Engine\SDL3.dll','Engine\StudioPads.dll','Drivers\USBip-0.9.8.1-x64.exe') {
            if (!(Test-Path -LiteralPath $required -PathType Leaf)) { throw "Missing $required. See docs/USER-GUIDE.md before publishing." }
        }
        # Keep the existing local runtime intact while publishing the pinned overlay build.
        $expectedCore = [regex]::Match([IO.File]::ReadAllText("$root\src\engine.rs"),'const CORE: &str = "([A-Fa-f0-9]{64})"').Groups[1].Value
        $releaseCore = "$root\.build\rust-ui\go\sisrcore.dll"
        if (!(Test-Path -LiteralPath $releaseCore -PathType Leaf) -or
            (Get-FileHash -LiteralPath $releaseCore -Algorithm SHA256).Hash -ne $expectedCore) {
            throw 'Freshly staged engine differs from src/engine.rs CORE. Verify the build before publishing.'
        }
        $dist = Join-Path $root 'releases\rust'
        [IO.Directory]::CreateDirectory($dist) | Out-Null
        Copy-Item -LiteralPath "$root/tools/cli/sisr.exe" -Destination "$dist/sisr.exe" -Force
        foreach ($asset in @('README.md', 'README.zh-CN.md', 'docs/USER-GUIDE.md', 'docs/USER-GUIDE.zh-CN.md','templates/gamepad.vdf')) {
            New-Item -ItemType Directory -Force -Path (Split-Path "$dist/$asset") | Out-Null
            Copy-Item -LiteralPath "$root/$asset" -Destination "$dist/$asset" -Force
        }
        Copy-Item -LiteralPath $outputHelper -Destination "$dist\GIH.Mapped.exe" -Force
        Copy-Item -LiteralPath $helper -Destination "$dist\GIH.Switch.exe" -Force
        Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\sisr-studio.exe" -Destination "$dist\SISR Studio.exe" -Force
        [IO.Directory]::CreateDirectory("$dist\Drivers") | Out-Null
        Copy-Item -LiteralPath 'Drivers\USBip-0.9.8.1-x64.exe' -Destination "$dist\Drivers" -Force
        foreach ($folder in 'assets','Engine','Licenses') {
            $dest = Join-Path $dist $folder
            [IO.Directory]::CreateDirectory($dest) | Out-Null
            Get-ChildItem -File -LiteralPath (Join-Path $root $folder) | Copy-Item -Destination $dest -Force
        }
        Copy-Item -LiteralPath $releaseCore -Destination "$dist/Engine/sisrcore.dll" -Force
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
