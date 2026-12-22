$ErrorActionPreference = 'Stop'
$expected = [ordered]@{
    'SISR' = '09075398aa38b1bfd98fcbd6750db6f1bc4c1f14'
    'VIIPER' = '678e3845e4c199005e7f0dc7c41f375c54c05ace'
}
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    foreach ($key in $expected.Keys) {
        $path = "upstream/$key"
        $tree = git write-tree "--prefix=$path/"
        if ($LASTEXITCODE -or $tree -ne $expected[$key]) { throw "Unexpected Git tree for $path ($tree)" }
        git diff --quiet --ignore-submodules=none -- $path
        if ($LASTEXITCODE) { throw "Changed files under $path" }
        $untracked = git ls-files --others -- $path
        if ($LASTEXITCODE -or $untracked) { throw "Unexpected files under $path. Build outputs belong under .build" }
        Write-Host "$key upstream tree verified $tree"
    }
} finally { Pop-Location }
