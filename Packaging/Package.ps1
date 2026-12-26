[CmdletBinding()]
param([switch]$RepackOnly)
$ErrorActionPreference='Stop'
$base=Split-Path -Parent $PSScriptRoot
$project=Join-Path $base 'Source'
if (!(Test-Path -LiteralPath "$project/Cargo.toml")) { $project=$base }
$release=Join-Path $base 'Release'
$port=Join-Path $project 'dist\SISR-Studio-Portable'
function Invoke-CheckedScript([string]$file,[string[]]$options=@()) {
    & pwsh.exe -NoProfile -File $file @options
    if($LASTEXITCODE -ne 0){throw "Failed: $file"}
}
Push-Location $project
try {
    Invoke-CheckedScript './tools/verify-upstream.ps1'
    if (!(Test-Path -LiteralPath "$port/SISR Studio.exe")) {
        throw 'Prepare dist/SISR-Studio-Portable from the matching clean portable package first. See docs/USER-GUIDE.md.'
    }
    & python ./tools/qa/verify-release.py --stage $port
    if ($LASTEXITCODE) { throw 'Portable staging check failed' }
    New-Item -ItemType Directory -Force -Path $release | Out-Null
    if(!$RepackOnly){
        Invoke-CheckedScript './build-rust.ps1' @('-Tests','-Publish')
        $pub=Join-Path $project 'releases\rust'
        foreach($file in 'SISR Studio.exe','GIH.Switch.exe','GIH.Mapped.exe'){
            Copy-Item -LiteralPath "$pub\$file" -Destination $port -Force
        }
        foreach($dir in 'Engine','assets','Licenses','Drivers','templates'){
            $from=if($dir -in 'Engine','Licenses'){"$pub\$dir"}else{"$project\$dir"}
            Get-ChildItem -LiteralPath "$port\$dir" -File | ForEach-Object {
                $source=Join-Path $from $_.Name
                # The public checkout omits controller art. The stage and
                # final archive checks both verify every carried-over PNG.
                if ($dir -ne 'assets' -or (Test-Path -LiteralPath $source -PathType Leaf)) {
                    Copy-Item -LiteralPath $source -Destination $_.FullName -Force
                }
            }
        }
    }
    Invoke-CheckedScript './installer/build-setup.ps1'
    Invoke-CheckedScript './verify-release.ps1'
    $files=@('SISR-Studio-Setup-win-x64.exe','SISR-Studio-Portable-win-x64.zip')
    $hashes=foreach($name in $files){
        $dest=Join-Path $release $name
        Copy-Item -LiteralPath "$project\dist\$name" -Destination $dest -Force
        "$((Get-FileHash -LiteralPath $dest).Hash)  $name"
    }
    $hashes | Set-Content -LiteralPath "$release\SHA256.txt" -Encoding ascii
    Write-Host "Ready: $release"
} finally {Pop-Location}
