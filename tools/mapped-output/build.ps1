# Requires the staged modules and overlay from relay/build-engine.ps1.
$ErrorActionPreference = 'Stop'
$build = (Resolve-Path "$PSScriptRoot/../../.build").Path
$map = "$build\rust-ui\go\overlay.json"
if (!(Test-Path -LiteralPath $map)) { throw 'Stage the local engine with relay/build-engine.ps1 -StageOnly first.' }
$old = @{}
foreach ($k in 'PATH','GOROOT','GOPATH','GOCACHE','GOMODCACHE','GOWORK','GOPROXY','GOENV','GOTOOLCHAIN','GOFLAGS','CGO_ENABLED','TEMP','TMP') {
    $old[$k] = [Environment]::GetEnvironmentVariable($k,'Process')
}
Push-Location $PSScriptRoot
try {
    $env:GOROOT = "$build\tools\go"
    $env:PATH = "$env:GOROOT\bin;$build\tools\w64devkit\bin;$env:PATH"
    $env:GOPATH = "$build\go"
    $env:GOCACHE = "$build\go-cache"
    $env:GOMODCACHE = "$env:GOPATH\pkg\mod"
    $env:GOWORK = "$PSScriptRoot\go.work"
    $env:TEMP = $env:TMP = "$build\buildtemp"
    $env:GOPROXY = $env:GOENV = 'off'
    $env:GOTOOLCHAIN = 'local'
    $env:GOFLAGS = '-buildvcs=false'
    $env:CGO_ENABLED = '0'
    # Restrict imports in the single-device helper only.
    $overlay = Get-Content -Raw -LiteralPath $map | ConvertFrom-Json
    $source = @($overlay.Replace.PSObject.Properties | Where-Object { $_.Value -like '*\studio_usb_server.go' })
    if ($source.Count -ne 1) { throw 'Missing staged USB server' }
    $body = [IO.File]::ReadAllText($source[0].Value)
    $needle = 'dev, err := s.handleImport(conn)'
    if ($body.IndexOf($needle) -lt 0 -or $body.IndexOf($needle) -ne $body.LastIndexOf($needle)) { throw 'Review USB/IP import handler' }
    $body = $body.Replace($needle, 'if !studioClaimImport() { return fmt.Errorf("mapped controller already imported") }' + [char]10 + $needle)
    $body += [IO.File]::ReadAllText("$PSScriptRoot/import.go.inc")
    $single = "$build\rust-ui\go\mapped_usb_server.go"
    [IO.File]::WriteAllText($single,$body)
    $source[0].Value = $single
    $map = "$build\rust-ui\go\mapped-overlay.json"
    [IO.File]::WriteAllText($map, ($overlay | ConvertTo-Json -Depth 4))
    $opts = @("-overlay=$map", '-tags=studio', '-trimpath')
    go test @opts -count=1 -v .
    if ($LASTEXITCODE) { throw 'Mapped output tests failed' }
    go build @opts -ldflags '-s -w -buildid=' -o "$PSScriptRoot\GIH.Mapped.exe" .
    if ($LASTEXITCODE) { throw 'Mapped output build failed' }
    Get-FileHash -LiteralPath "$PSScriptRoot\GIH.Mapped.exe"
} finally {
    Pop-Location
    foreach ($k in $old.Keys) { [Environment]::SetEnvironmentVariable($k,$old[$k],'Process') }
}
