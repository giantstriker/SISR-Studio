# Build native Rust Uninstall.exe and the versioned self-extracting installer.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$port = Join-Path $root 'dist\SISR-Studio-Portable'
. "$PSScriptRoot/release-info.ps1"
$info = Get-StudioReleaseInfo $root
$zipPath = Join-Path $root "dist/$($info.Portable)"
$setupExe = Join-Path $root "dist/$($info.Setup)"
Assert-StudioBinaryVersion (Join-Path $port 'SISR Studio.exe') $info 'SISR Studio.exe'

function New-StudioResources([string]$Kind, [string]$OriginalName) {
    $description = if ($Kind -eq 'setup') { 'SISR Studio Setup' } else { 'SISR Studio Uninstall' }
    $template = Get-Content -LiteralPath "$root/resources.rc" -Raw
    $resource = $template.Replace('@NUMERIC@', $info.FileVersion.Replace('.', ',')).
        Replace('@FILE_VERSION@', $info.FileVersion).Replace('@DISPLAY_VERSION@', $info.Display).
        Replace('@FLAGS@', $info.Flags).Replace('@DESCRIPTION@', $description).
        Replace('@INTERNAL@', "sisr-studio-$Kind").Replace('@FILENAME@', $OriginalName)
    $tmp = "studio-$([guid]::NewGuid().ToString('N'))"
    $manifest = (Get-Content -LiteralPath 'app.manifest' -Raw).Replace('version="1.0.0.0"', ('version="' + $info.FileVersion + '"'))
    $source = (Get-Content -LiteralPath "$Kind.rc" -Raw).Replace('app.manifest', "$tmp.manifest")
    try {
        $manifest | Set-Content -LiteralPath "$tmp.manifest" -Encoding utf8NoBOM
        @($source, $resource) | Set-Content -LiteralPath "$tmp.rc" -Encoding utf8NoBOM
        windres -i "$tmp.rc" -O coff -o "$($Kind)_res.o"
        if ($LASTEXITCODE) { throw "windres $Kind failed" }
    } finally {
        Remove-Item -LiteralPath "$tmp.manifest","$tmp.rc" -Force -ErrorAction SilentlyContinue
    }
}

# A legacy helper rejects --restore-if-idle. Refuse to mix it with a new
# installer even when invoked directly or using Package.ps1 -RepackOnly.
$helper = Get-Item -LiteralPath (Join-Path $port 'GIH.Switch.exe')
if ($helper.VersionInfo.ProductVersion -notmatch '\+restore-if-idle(?:\.|$)') {
    throw 'The staged GIH.Switch.exe lacks idle-only recovery. Run Packaging/Package.ps1 without -RepackOnly first.'
}

$drive = @('R:', 'Q:', 'T:', 'U:', 'V:') | Where-Object { -not (Test-Path "$_\") } | Select-Object -First 1
if (-not $drive) { throw 'No free build drive' }
subst.exe $drive $root
if ($LASTEXITCODE) { throw 'subst failed' }
try {
    $rust = "$drive\.build\tools\rust"
    $env:PATH = "$rust\bin;$drive\.build\tools\w64devkit\bin;$env:PATH"

    . "$root/installer/json-args.ps1"
    $jsonArgs = Get-StudioJsonArgs $drive

    # 1. Build native Rust Uninstall.exe (~1 MB)
    Set-Location "$drive\uninstaller"
    New-StudioResources 'uninstall' 'Uninstall.exe'
    rustc --edition=2024 -C opt-level=s -C codegen-units=1 -C lto=thin -C strip=symbols "--sysroot=$rust" -C linker=rust-lld -C linker-flavor=ld.lld -C link-self-contained=yes @jsonArgs -C link-arg=uninstall_res.o -o "$drive\dist\SISR-Studio-Portable\Uninstall.exe" uninstall.rs
    if ($LASTEXITCODE) { throw 'rustc uninstall failed' }
    Remove-Item -Force uninstall_res.o -ErrorAction SilentlyContinue
    Assert-StudioBinaryVersion (Join-Path $port 'Uninstall.exe') $info 'Uninstall.exe'

    # 2. Use maximum lossless ZIP compression when supported by this runtime.
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $level = [System.IO.Compression.CompressionLevel]::Optimal
    if ([Enum]::IsDefined([System.IO.Compression.CompressionLevel], 'SmallestSize')) {
        $level = [System.IO.Compression.CompressionLevel]::SmallestSize
    }
    [System.IO.Compression.ZipFile]::CreateFromDirectory($port, $zipPath, $level, $false)

    # 3. Build native Rust Setup stub (~1 MB) with setup.ico + requireAdministrator manifest
    Set-Location "$drive\installer"
    New-StudioResources 'setup' $info.Setup
    $stubExe = "$drive\installer\setup_stub.exe"
    $previousHash = $env:SISR_SETUP_ZIP_SHA256
    try {
        $env:SISR_SETUP_ZIP_SHA256 = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash
        rustc --edition=2024 -C opt-level=s -C codegen-units=1 -C lto=thin -C strip=symbols "--sysroot=$rust" -C linker=rust-lld -C linker-flavor=ld.lld -C link-self-contained=yes @jsonArgs -C link-arg=setup_res.o -o $stubExe setup.rs
        if ($LASTEXITCODE) { throw 'rustc setup failed' }
    } finally {
        $env:SISR_SETUP_ZIP_SHA256 = $previousHash
    }
    Remove-Item -Force setup_res.o -ErrorAction SilentlyContinue
    Assert-StudioBinaryVersion $stubExe $info $info.Setup

    # 4. Append payload.zip + 16-byte footer [magic="SISRPAYL", offset: u64 LE]
    $outStream = [System.IO.File]::Create($setupExe)
    try {
        $stubBytes = [System.IO.File]::ReadAllBytes($stubExe)
        $outStream.Write($stubBytes, 0, $stubBytes.Length)
        $offset = [uint64]$stubBytes.LongLength
        $zipStream = [System.IO.File]::OpenRead($zipPath)
        try {
            $zipStream.CopyTo($outStream)
        } finally {
            $zipStream.Dispose()
        }
        $magic = [System.Text.Encoding]::ASCII.GetBytes('SISRPAYL')
        $offBytes = [System.BitConverter]::GetBytes($offset)
        $outStream.Write($magic, 0, 8)
        $outStream.Write($offBytes, 0, 8)
    } finally {
        $outStream.Dispose()
    }
    Remove-Item -Force $stubExe -ErrorAction SilentlyContinue
    Assert-StudioBinaryVersion $setupExe $info $info.Setup
} finally {
    Set-Location $root
    subst.exe $drive /D
}

$uSize = [math]::Round((Get-Item (Join-Path $port 'Uninstall.exe')).Length / 1MB, 2)
$zSize = [math]::Round((Get-Item $zipPath).Length / 1MB, 2)
$sSize = [math]::Round((Get-Item $setupExe).Length / 1MB, 2)
Write-Output "BUILT $($info.Display): Uninstall.exe=${uSize}MB | Portable.zip=${zSize}MB | Setup.exe=${sSize}MB"
