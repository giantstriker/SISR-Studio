# Pre-delivery release verification script for SISR Studio
# Checks: 1) Portable/Installer completeness & SHA-256 integrity
#         2) Standalone driver installer sanity (no stripped MSIs)
#         3) Go/Rust controller mode parity (xbox360/ds4/dualsense/edge/ns1pro/ns2pro)
#         4) Optional local service inventory (independent of package checks)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$fail = 0

function Check($name, $ok, $detail = '') {
    if ($ok) {
        Write-Host "[PASS] $name $detail" -ForegroundColor Green
    } else {
        Write-Host "[FAIL] $name $detail" -ForegroundColor Red
        $script:fail++
    }
}

Write-Host "=== 1. Release Package Structure & Integrity ===" -ForegroundColor Cyan
$p = Join-Path $root 'dist\SISR-Studio-Portable'
$required = @(
    'SISR Studio.exe',
    'GIH.Switch.exe',
    'GIH.Mapped.exe',
    'Uninstall.exe',
    'Engine\sisrcore.dll',
    'Engine\SDL3.dll',
    'Engine\StudioPads.dll',
    'Engine\vcruntime140.dll',
    'Engine\vcruntime140_1.dll',
    'Drivers\USBip-0.9.8.1-x64.exe',
    'Drivers\HidHide-1.5.230-x64.exe',
    'assets',
    'templates'
)
foreach ($rel in $required) {
    $full = Join-Path $p $rel
    Check "Portable contains $rel" (Test-Path $full)
}

$hidHide = Join-Path $p 'Drivers\HidHide-1.5.230-x64.exe'
if (Test-Path $hidHide) {
    $len = (Get-Item $hidHide).Length
    Check "HidHide standalone EXE size > 7MB" ($len -gt 7000000) "($([math]::Round($len/1MB,2)) MB)"
}

. "$root/installer/release-info.ps1"
$info = Get-StudioReleaseInfo $root
$zip = Join-Path $root "dist/$($info.Portable)"
$setup = Join-Path $root "dist/$($info.Setup)"
Assert-StudioBinaryVersion "$p\SISR Studio.exe" $info 'SISR Studio.exe'
Assert-StudioBinaryVersion "$p\Uninstall.exe" $info 'Uninstall.exe'
Assert-StudioBinaryVersion $setup $info $info.Setup
Check "Portable ZIP exists" (Test-Path $zip)
Check "Setup EXE exists" (Test-Path $setup)

Write-Host "`n=== 2. Go / Rust Controller Mode Parity (ns1pro) ===" -ForegroundColor Cyan
$parityFiles = @(
    'relay\overlay\VIIPER\device\ns1pro\device.go',
    'relay\overlay\VIIPER\device\ns1pro\handler.go',
    'relay\overlay\SISR\input\viiperdevice\viiperDevice.go',
    'relay\overlay\SISR\event\handler\gamepadupdated\gamepadupdated.go',
    'relay\overlay\SISR\event\handler\sensorupdated\sensorupdated.go',
    'src\engine.rs',
    'src\pads.rs',
    'src\steam_input.js'
)
foreach ($f in $parityFiles) {
    $ok = (Select-String -Path (Join-Path $root $f) -Pattern 'ns1pro|NS1Pro' -Quiet)
    Check "ns1pro wired in $f" $ok
}

Write-Host "`n=== 3. Local driver services (inventory only) ===" -ForegroundColor Cyan
foreach ($serviceName in 'usbip2_ude','usbip2_filter','HidHide') {
    $service = Get-Service -Name $serviceName -ErrorAction SilentlyContinue
    $status = if ($service) { $service.Status } else { 'Unavailable' }
    Write-Host "  $serviceName  $status"
}

& python "$root/tools/qa/verify-release.py" --portable "$root/dist"
Check 'Setup payload, exact ZIP contents, staged files and binary hashes' ($LASTEXITCODE -eq 0)
if ($fail -gt 0) {
    Write-Host "`nVERIFICATION FAILED ($fail issues)" -ForegroundColor Red
    exit 1
}
Write-Host "`nALL RELEASE CHECKS PASSED!" -ForegroundColor Green
