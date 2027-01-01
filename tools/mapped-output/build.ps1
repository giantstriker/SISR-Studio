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
    # Reserve IN requests in wire order, before scheduling workers. Only
    # Studio's private DS4 source participates. OUT and unlink never queue.
    $hooks = [ordered]@{
        'var writeMu sync.Mutex' = "var studioReads usbip.InputOrder`n`tvar writeMu sync.Mutex"
        'interval := endpointInterval(dev.GetDescriptor(), ep)' = 'interval, turn := studioInputWait(dev, ep, &studioReads)'
        'defer urbCancel()' = @'
defer urbCancel()
				if turn != nil {
				    defer turn.Finish()
				    if !turn.Wait(urbCtx) { return }
				}
'@
        # A private DS4 timeout with a pending update must retry the read,
        # not replay cached rotation while a fresh frame is waiting.
        'if expired {' = "if expired && turn != nil { continue }`n`t`t`t`t`tif expired {"
        'delete(pending, seq)' = @'
if _, active := pending[seq]; turn != nil && !active {
				    pendingMu.Unlock()
				    return
				}
				delete(pending, seq)
'@
    }
    $at = $body.IndexOf('func (s *Server) handleUrbStream(')
    if ($at -lt 0) { throw 'Review USB/IP request handler' }
    foreach ($hook in $hooks.Keys) {
        $next = $body.IndexOf($hook)
        if ($next -le $at -or $next -ne $body.LastIndexOf($hook)) {
            throw "Review USB/IP request order at $hook"
        }
        $at = $next
        $body = $body.Replace($hook, $hooks[$hook])
    }
    # Keep a short IN reply and its header together. No flush timer or
    # cross-report batching. Larger descriptors keep the original write path.
    $headerWrite = 'if _, err := writer.Write(retOut.Bytes()); err != nil {'
    $at = $body.IndexOf($headerWrite)
    $start = $body.IndexOf('writeRet := func(')
    if ($start -lt 0 -or $at -le $start -or $at -ne $body.LastIndexOf($headerWrite) -or
        $body.IndexOf('writer.Write(respData)', $at) -lt 0) { throw 'Review USB/IP response writer' }
    $pack = @'
if len(respData) > 0 && len(respData) <= 64 {
			retOut.Write(respData)
			respData = nil
		}
'@
    $body = $body.Replace($headerWrite, $pack + [char]10 + "`t`t" + $headerWrite)
    $body += [IO.File]::ReadAllText("$PSScriptRoot/import.go.inc")
    $single = "$build\rust-ui\go\mapped_usb_server.go"
    [IO.File]::WriteAllText($single,$body)
    $source[0].Value = $single
    # Only the private helper understands the extra DS4 clock bytes.
    $handler = "$build\rust-ui\go\sources\VIIPER\device\dualshock4\handler.go"
    $wire = [IO.File]::ReadAllText($handler)
    foreach ($pair in @(
        @('buf := make([]byte, 31)', 'buf := make([]byte, ds4.studioPacketSize())'),
        @('ds4.UpdateInputState(&state)', 'ds4.updateStudioPacket(&state, buf)')
    )) {
        if ($wire.IndexOf($pair[0]) -lt 0 -or $wire.IndexOf($pair[0]) -ne $wire.LastIndexOf($pair[0])) {
            throw 'Review DS4 relay input framing'
        }
        $wire = $wire.Replace($pair[0], $pair[1])
    }
    $reader = "$build\rust-ui\go\mapped_ds4_handler.go"
    [IO.File]::WriteAllText($reader, $wire)
    $overlay.Replace | Add-Member -NotePropertyName $handler -NotePropertyValue $reader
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
