# Keep release asset names separate from the installed program and Steam shortcut.
function Get-StudioReleaseInfo([string]$ProjectRoot) {
    $manifest = Get-Content -LiteralPath (Join-Path $ProjectRoot 'Cargo.toml') -Raw -Encoding utf8
    $package = [regex]::Match($manifest, '(?ms)^\[package\][^\r\n]*\r?\n(.*?)(?=^\[|\z)').Groups[1].Value
    $match = [regex]::Match($package, '(?m)^\s*version\s*=\s*"((\d+\.\d+\.\d+)(?:-([A-Za-z0-9-]+)(?:\.([A-Za-z0-9.-]+))?)?)"')
    if (!$match.Success) { throw 'Missing or invalid Cargo package version.' }
    $version = $match.Groups[1].Value
    $base = $match.Groups[2].Value
    $channel = $match.Groups[3].Value
    $number = $match.Groups[4].Value
    $display = $base
    if ($channel) {
        $label = switch -CaseSensitive ($channel) {
            'alpha' { 'Alpha' }
            'beta' { 'Beta' }
            'rc' { 'RC' }
            default { $channel }
        }
        $display += " $label"
        if ($number) { $display += " $number" }
    }
    $prefix = "SISR-Studio-$version"
    [pscustomobject]@{
        Version = $version
        Display = $display
        FileVersion = "$base.0"
        Flags = if ($channel) { '2' } else { '0' }
        Setup = "$prefix-Setup-win-x64.exe"
        Portable = "$prefix-Portable-win-x64.zip"
        Checksums = "$prefix-SHA256.txt"
    }
}

function Assert-StudioBinaryVersion([string]$Path, $Info, [string]$OriginalName) {
    $actual = [Diagnostics.FileVersionInfo]::GetVersionInfo($Path)
    $fixedFile = @($actual.FileMajorPart, $actual.FileMinorPart, $actual.FileBuildPart, $actual.FilePrivatePart) -join '.'
    $fixedProduct = @($actual.ProductMajorPart, $actual.ProductMinorPart, $actual.ProductBuildPart, $actual.ProductPrivatePart) -join '.'
    if ($actual.ProductVersion -cne $Info.Display -or $actual.FileVersion -cne $Info.FileVersion -or
        $fixedFile -ne $Info.FileVersion -or $fixedProduct -ne $Info.FileVersion -or
        $actual.IsPreRelease -ne ($Info.Flags -eq '2') -or
        $actual.OriginalFilename -cne $OriginalName -or $actual.ProductName -cne 'SISR Studio') {
        throw "Version mismatch for $Path. Expected $OriginalName ($($Info.Display)), found $($actual.OriginalFilename) ($($actual.ProductVersion)). Rebuild before packaging."
    }
}
