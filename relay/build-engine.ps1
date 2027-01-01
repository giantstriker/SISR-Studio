[CmdletBinding()]
param([switch]$Online, [switch]$StageOnly, [switch]$BuildRumbleProbe)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$build = Join-Path $project '.build'
$target = Join-Path $build 'rust-ui\go'
$env:PATH = "$build\tools\go\bin;$build\tools\w64devkit\bin;$project\Engine;$env:PATH"
$env:TEMP = $env:TMP = Join-Path $build 'buildtemp'
$env:GOPATH = Join-Path $build 'go'
$env:GOCACHE = Join-Path $build 'go-cache'
$env:GOMODCACHE = Join-Path $env:GOPATH 'pkg\mod'
$env:CGO_ENABLED = '1'
$env:GOENV = 'off'
$env:GOTOOLCHAIN = 'local'
$env:GOFLAGS = '-buildvcs=false'
if (Test-Path "$build\tools\go\bin\go.exe") { $env:GOROOT = Join-Path $build 'tools\go' }
if (!$Online) { $env:GOPROXY = 'off' }
$verify = Join-Path $project 'tools\verify-upstream.ps1'
& $verify
$headers = Join-Path $project 'upstream\SISR\deps\SDL\include'
if (!(Test-Path "$headers\SDL3\SDL.h")) { throw 'Run git submodule update --init --depth 1 upstream/SISR/deps/SDL' }
$sdl = Join-Path $project 'Engine\SDL3.dll'
if ((Get-FileHash -LiteralPath $sdl).Hash -ne '8B2FA39BB73EB72431AFE9DD3599D1E36CCB95973CDB9DBBA8450464CC6DA9D1') { throw 'Unexpected SDL3.dll' }
[IO.Directory]::CreateDirectory($target) | Out-Null
[IO.Directory]::CreateDirectory($env:TEMP) | Out-Null
# Only materialize Git blobs in the staging area. The compiler never runs inside upstream.
$stage = Join-Path $target 'sources'
[IO.Directory]::CreateDirectory($stage) | Out-Null
Push-Location $project
try {
    foreach ($module in 'SISR','VIIPER') {
        $id = git write-tree "--prefix=upstream/$module/"
        if ($LASTEXITCODE) { throw 'Missing upstream source' }
        $dir = Join-Path $stage $module
        [IO.Directory]::CreateDirectory($dir) | Out-Null
        # cgo derives export names from source bytes. Ignore the checkout CRLF policy.
        git -c core.autocrlf=false archive --format=tar "--output=$target\$module.tar" $id
        if ($LASTEXITCODE) { throw "Cannot export $module" }
        tar.exe -xf "$target\$module.tar" -C $dir
        if ($LASTEXITCODE) { throw "Cannot extract $module" }
    }
    Copy-Item -LiteralPath 'upstream\go.work' -Destination $stage -Force
    $env:GOWORK = Join-Path $stage 'go.work'
    $sdlRoot = Join-Path $stage 'SISR\deps\SDL'
    [IO.Directory]::CreateDirectory("$sdlRoot\build\lib") | Out-Null
    Copy-Item -LiteralPath $headers -Destination $sdlRoot -Recurse -Force
    Copy-Item -LiteralPath $sdl -Destination "$sdlRoot\build\lib" -Force
    $files = [ordered]@{}
    $overlay = Join-Path $PSScriptRoot 'overlay'
    foreach ($entry in Get-ChildItem -LiteralPath $overlay -Recurse -File | Sort-Object FullName) {
        $relative = $entry.FullName.Substring($overlay.Length + 1)
        $virtual = Join-Path $stage $relative
        # go test needs a physical working directory even for new packages.
        [IO.Directory]::CreateDirectory((Split-Path -Parent $virtual)) | Out-Null
        if ($entry.Extension -eq '.go') { $files[$virtual] = $entry.FullName }
        else { Copy-Item -LiteralPath $entry.FullName -Destination $virtual -Force }
    }
    # Studio attaches directly to the Windows driver. Never search PATH for usbip.exe.
    $attach = Join-Path $stage 'VIIPER\internal\server\api\autoattach_windows.go'
    $src = [IO.File]::ReadAllText($attach)
    $begin = $src.IndexOf('if useNativeIOCTL {', $src.IndexOf('func attachLocalhostClientImpl('))
    $end = $src.IndexOf(([string][char]10 + '}'), $begin)
    if ($begin -lt 0 -or $end -lt 0 -or !$src.Substring($begin,$end-$begin).Contains('return attachViaCommand(')) { throw 'Review updated VIIPER attachment code' }
    $native = Join-Path $target 'studio_autoattach_windows.go'
    $nativeSrc = ($src.Substring(0,$begin) + 'return attachViaIOCTL(ctx, deviceExportMeta, usbipServerPort, logger)' + $src.Substring($end)).Replace('copy(loc.Host[:], "localhost")', 'copy(loc.Host[:], "127.0.0.1")')
    [IO.File]::WriteAllText($native, $nativeSrc)
    $files[$attach] = $native
    # Signal a dropped kernel import to this exact Studio control stream.
    # Keep bus removal serialized in the embedded endpoint (bus IDs are reused).
    $usb = Join-Path $stage 'VIIPER\internal\server\usb\server.go'
    $src = [IO.File]::ReadAllText($usb)
    $hook = 'defer stopUnblockRead()'
    $at = $src.IndexOf($hook)
    if ($at -lt 0 -or $at -ne $src.LastIndexOf($hook) -or $at -lt $src.IndexOf('func (s *Server) handleUrbStream(')) { throw 'Review updated VIIPER USB stream lifecycle' }
    # handleUrbStream discovers its bus asynchronously. Iterate a locked
    # ID snapshot and recheck each pointer instead of racing RemoveBus.
    $lookup = 'var owningBus *virtualbus.VirtualBus' + "`n"
    $lookup += "`t" + 'for _, b := range s.busses {'
    $lookupAt = $src.IndexOf($lookup)
    $streamAt = $src.IndexOf('func (s *Server) handleUrbStream(')
    if ($streamAt -lt 0 -or $lookupAt -lt $streamAt -or $lookupAt -ge $at -or $lookupAt -ne $src.LastIndexOf($lookup)) {
        throw 'Review updated VIIPER USB bus ownership lookup'
    }
    $safeLookup = 'var owningBus *virtualbus.VirtualBus' + "`n`t" + 'for _, id := range s.ListBuses() {'
    $safeLookup += "`n`t`t" + 'b := s.GetBus(id)' + "`n`t`t" + 'if b == nil { continue }'
    $src = $src.Replace($lookup, $safeLookup)
    $poll = 'interval := endpointInterval(dev.GetDescriptor(), ep)'
    if ($src.IndexOf($poll) -lt 0 -or $src.IndexOf($poll) -ne $src.LastIndexOf($poll)) { throw 'Review VIIPER endpoint scheduling' }
    $src = $src.Replace($poll, $poll + [char]10 + '            if idle, ok := dev.(interface{ StudioIdleInterval(uint32, time.Duration) time.Duration }); ok { interval = idle.StudioIdleInterval(ep, interval) }')
    $hostFile = Join-Path $target 'studio_usb_server.go'
    [IO.File]::WriteAllText($hostFile, $src.Replace($hook, $hook + [char]10 + '    defer endStudioHost(ctx)'))
    $files[$usb] = $hostFile
    $map = Join-Path $target 'overlay.json'
    [IO.File]::WriteAllText($map, (@{Replace=$files} | ConvertTo-Json -Depth 4))
    $opts = @("-overlay=$map", '-tags=studio')
    Write-Host "Using $($files.Count) Studio Go overlays"
    Set-Location "$stage\VIIPER"
    go test @opts -run '^TestStudioFirstInputReport$' -count=1 ./internal/server/api
    if ($LASTEXITCODE) { throw 'Input stream test failed' }
    go test @opts -count=1 ./internal/studiofeedback ./device/ns2pro ./device/dualshock4 ./device/xbox360 ./device/dualsense ./embedded
    if ($LASTEXITCODE) { throw 'Controller tests failed' }
    Set-Location "$stage\SISR"
    if ($BuildRumbleProbe) {
        go build "-overlay=$map" '-tags=studio,rumbleprobe' -trimpath -o "$target\studio-rumble-probe.exe" ./cmd/studio-rumble-probe
        if ($LASTEXITCODE) { throw 'USB/IP feedback diagnostic build failed' }
        Write-Host "Staged diagnostic $target\studio-rumble-probe.exe (not run or packaged)"
    }
    go test @opts -count=1 ./input ./input/viiperdevice ./cli/cmd/sisr ./cmd/sisrcore ./event/handler/gamepadupdated ./event/handler/touchpadupdated ./event/handler/sensorupdated
    if ($LASTEXITCODE) { throw 'Output tests failed' }
    # Local build IDs depend on the compiler path. Retain the explicit source revision instead.
    $flags = '-s -w -buildid= -X github.com/Alia5/SISR/meta.Version=v0.6.2 -X github.com/Alia5/SISR/meta.Commit=1bf4c6f -X github.com/Alia5/VIIPER/internal/codegen/common.Version=v0.9.0'
    go build @opts -buildmode=c-shared -trimpath -ldflags $flags -o "$target\sisrcore.dll" ./cmd/sisrcore
    if ($LASTEXITCODE) { throw 'Engine build failed' }
    $hash = (Get-FileHash -LiteralPath "$target\sisrcore.dll" -Algorithm SHA256).Hash
    $expected = [regex]::Match([IO.File]::ReadAllText("$project\src\engine.rs"),'const CORE: &str = "([A-Fa-f0-9]{64})"').Groups[1].Value
    Write-Host "Staged engine SHA256 $hash"
    if ($StageOnly) { return }
    if ($hash -ne $expected) { throw 'Staged engine differs from the pinned build. Review before updating Engine and src/engine.rs.' }
    Copy-Item -LiteralPath "$target\sisrcore.dll" -Destination "$project\Engine\sisrcore.dll" -Force
} finally {
    Pop-Location
    & $verify
}
