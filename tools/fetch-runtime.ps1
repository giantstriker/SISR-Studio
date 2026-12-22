# Download pinned runtime inputs without running an installer.
[CmdletBinding()]
param([switch]$Drivers, [string]$CrtDirectory)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$cache = Join-Path $root '.build\downloads'
[IO.Directory]::CreateDirectory($cache) | Out-Null

function Test-StudioFile([string]$File, [string]$Hash) {
    if (!(Test-Path -LiteralPath $File -PathType Leaf)) { return $false }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash -ne $Hash) {
        throw "Unexpected SHA256 for $File. Inspect the file before replacing it."
    }
    return $true
}

function Get-StudioArtifact([string]$Url, [string]$Hash) {
    $file = Join-Path $cache ([IO.Path]::GetFileName($Url))
    if (!(Test-StudioFile $file $Hash)) {
        $pending = "$file.download"
        Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $pending
        if (!(Test-StudioFile $pending $Hash)) { throw "Missing download for $Url" }
        Move-Item -LiteralPath $pending -Destination $file
    }
    return $file
}

$engine = Join-Path $root 'Engine'
[IO.Directory]::CreateDirectory($engine) | Out-Null
$sdl = Join-Path $engine 'SDL3.dll'
$hash = '8B2FA39BB73EB72431AFE9DD3599D1E36CCB95973CDB9DBBA8450464CC6DA9D1'
if (!(Test-StudioFile $sdl $hash)) {
    $archive = Get-StudioArtifact 'https://github.com/Alia5/SISR/releases/download/v0.6.2/SISR-windows_x64-Release.zip' '2fe3a386d85ca62daef6815a2144dd9b2f539389f5035e23628f9490510c3fa1'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        $tmp = Join-Path $cache 'SDL3.dll'
        [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry('SDL3.dll'), $tmp, $true)
        if (Test-StudioFile $tmp $hash) { Copy-Item -LiteralPath $tmp -Destination $sdl }
    } finally { $zip.Dispose() }
}
$pads = Join-Path $engine 'StudioPads.dll'
if (!(Test-StudioFile $pads $hash)) { Copy-Item -LiteralPath $sdl -Destination $pads }
# Use the x64 Microsoft VC redistributable at build time only.
$crt = @{
    'vcruntime140.dll' = '79FFF492268D30DD8A9B0D36AD40F9FB1128FE9C94F3B1FB5059F31A38584055'
    'vcruntime140_1.dll' = '6355AE86DA8AA1AE02ABD22DEC90EF1CF84157EB208312380674DFE056912A47'
}
foreach ($name in $crt.Keys) {
    $output = Join-Path $engine $name
    if (Test-StudioFile $output $crt[$name]) { continue }
    if (!$CrtDirectory) {
        $cab = Join-Path $env:ProgramData 'Package Cache\{CE16724D-0E59-47A4-9E10-6C836A8C069D}v14.52.37025\packages\vcRuntimeMinimum_amd64\cab1.cab'
        if (!(Test-Path -LiteralPath $cab)) { throw 'Supply -CrtDirectory with the x64 Microsoft VC 14.52.37025 redist DLLs.' }
        $CrtDirectory = Join-Path $cache 'crt-14.52.37025'
        [IO.Directory]::CreateDirectory($CrtDirectory) | Out-Null
        & "$env:SystemRoot\System32\expand.exe" $cab '-F:vcruntime140*.dll_amd64' $CrtDirectory | Out-Null
        if ($LASTEXITCODE) { throw 'Unable to extract the VC redist' }
    }
    $inputFile = Join-Path $CrtDirectory $name
    if (!(Test-Path -LiteralPath $inputFile)) { $inputFile += '_amd64' }
    if (!(Test-StudioFile $inputFile $crt[$name])) { throw "Missing $name in $CrtDirectory" }
    Copy-Item -LiteralPath $inputFile -Destination $output
}
Write-Host 'SDL and app-local VC runtimes verified'
if ($Drivers) {
    $folder = Join-Path $root 'Drivers'
    [IO.Directory]::CreateDirectory($folder) | Out-Null
    # Gamepad access is a Rust path dependency. The optional, independently
    # signed kernel driver is outside Studio's runtime distribution.
    $url = 'https://github.com/vadimgrn/usbip-win2/releases/download/v.0.9.8.1/USBip-0.9.8.1-x64.exe'
    $installerHash = '38CAD6D4432B52D5BB9409D9AD03B72FDFFC4ADA4CD3A48FBECA1A2752A8518A'
    $dest = Join-Path $folder ([IO.Path]::GetFileName($url))
    if (!(Test-StudioFile $dest $installerHash)) {
        $file = Get-StudioArtifact $url $installerHash
        Copy-Item -LiteralPath $file -Destination $dest
    }
    Write-Host 'USB/IP installer verified. No drivers were installed.'
}
