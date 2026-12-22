# Download pinned runtime inputs without running an installer.
[CmdletBinding()]
param([switch]$Drivers)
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
Write-Host 'SDL runtime verified'
if ($Drivers) {
    $folder = Join-Path $root 'Drivers'
    [IO.Directory]::CreateDirectory($folder) | Out-Null
    $artifacts = [ordered]@{
        'https://github.com/nefarius/HidHide/releases/download/v1.5.230.0/HidHide_1.5.230_x64.exe' = 'F4BBBCB82E6258641B887C74BC81C4C5F66E4AA811808DFC304347687B7605F6'
        'https://github.com/vadimgrn/usbip-win2/releases/download/v.0.9.8.1/USBip-0.9.8.1-x64.exe' = '38CAD6D4432B52D5BB9409D9AD03B72FDFFC4ADA4CD3A48FBECA1A2752A8518A'
    }
    foreach ($url in $artifacts.Keys) {
        $dest = Join-Path $folder ([IO.Path]::GetFileName($url))
        if (!(Test-StudioFile $dest $artifacts[$url])) {
            $file = Get-StudioArtifact $url $artifacts[$url]
            Copy-Item -LiteralPath $file -Destination $dest
        }
    }
    Write-Host 'Both installer hashes verified. No drivers were installed.'
}
