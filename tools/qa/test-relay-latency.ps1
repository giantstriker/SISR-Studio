#Requires -Version 7.0
# Runs an isolated user-space replay. No driver attach, Steam client or real pad.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Result,
    [ValidateRange(16,60000)][int]$Samples = 3000,
    [ValidateRange(100,2000)][int[]]$Rates = @(125,250,500,1000),
    [ValidateRange(1,8)][int]$PendingReads = 1,
    [switch]$WaitForAck,
    [switch]$PacedHost,
    [switch]$WithMotion,
    [string]$CargoLog,
    [switch]$DirectMotion,
    [switch]$NeutralMotion
)
if ($DirectMotion -and $NeutralMotion) { throw 'Select either MS off or the neutral MS profile.' }
if ($DirectMotion -or $NeutralMotion) { $WithMotion = $true }
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Run the relay replay on Windows.' }
$buildLogs = @()
if ($CargoLog) {
    if (!$WithMotion) { throw 'Use -CargoLog with -WithMotion.' }
    $buildLogs = @((Resolve-Path -LiteralPath $CargoLog).Path)
}
if ($PendingReads -ne 1 -and ($WithMotion -or $PacedHost)) {
    throw 'Use -PendingReads with continuous pipe input or -WaitForAck.'
}
if ($WithMotion -and ($WaitForAck -or $PacedHost -or ($Rates | Where-Object { $_ -gt 1000 }))) {
    throw 'Motion replay uses continuous input at 100 to 1000 Hz with an outstanding host request.'
}
$cases = if ($WithMotion) { 3 } else { 1 }
if (!$Rates.Count -or (($Samples + 96) * $Rates.Count * $cases) -gt 65534) {
    throw 'Choose rates and a sample count that fit the 16-bit counter, including 96 warmups per rate.'
}
$outFile = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Result)
if (Test-Path -LiteralPath $outFile) { throw 'Choose a new result file.' }
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$helper = Join-Path $root 'tools\mapped-output'
$build = Join-Path $root '.build'
$stage = Join-Path $build 'rust-ui\go'
$viiper = Join-Path $stage 'sources\VIIPER'
$sourceMap = Join-Path $stage 'mapped-overlay.json'
if (!(Test-Path -LiteralPath $sourceMap -PathType Leaf)) {
    throw 'Stage the current tree first with relay/build-engine.ps1 -StageOnly and tools/mapped-output/build.ps1.'
}
$overlay = Get-Content -LiteralPath $sourceMap -Raw | ConvertFrom-Json -AsHashtable
if ($overlay.Replace[(Join-Path $viiper 'device\dualshock4\device.go')] -ne (Join-Path $root 'relay\overlay\VIIPER\device\dualshock4\device.go') -or
    $overlay.Replace[(Join-Path $viiper 'internal\server\usb\server.go')] -ne (Join-Path $stage 'mapped_usb_server.go')) {
    throw 'Staged map is from another checkout. Rebuild before testing.'
}
$overlay.Replace[(Join-Path $helper 'relay_latency_test.go')] = Join-Path $PSScriptRoot 'relay-latency\relay_latency_test.go'
$overlay.Replace[(Join-Path $viiper 'embedded\fixture_replay.go')] = Join-Path $PSScriptRoot 'relay-latency\embedded\fixture_replay.go'
$map = Join-Path $build ("buildtemp\relay-replay-" + [Guid]::NewGuid().ToString('N') + '.json')
$worker = [IO.Path]::ChangeExtension($map, 'test.exe')
$old = @{}
foreach ($k in 'PATH','GOROOT','GOPATH','GOCACHE','GOMODCACHE','GOWORK','GOPROXY','GOENV','GOTOOLCHAIN','GOFLAGS','CGO_ENABLED','TEMP','TMP',
                'SISR_QA_REPLAY_CHILD','SISR_QA_REPLAY_READS','SISR_QA_REPLAY_SAMPLES','SISR_QA_REPLAY_RATES','SISR_QA_REPLAY_RESULT','SISR_QA_REPLAY_WAIT','SISR_QA_REPLAY_PACED_HOST','SISR_QA_REPLAY_DIRECT') {
    $old[$k] = [Environment]::GetEnvironmentVariable($k,'Process')
}
[IO.Directory]::CreateDirectory((Split-Path -Parent $outFile)) | Out-Null
Push-Location $helper
try {
    $env:GOROOT = "$build\tools\go"
    $env:PATH = "$env:GOROOT\bin;$env:PATH"
    $env:GOPATH = "$build\go"
    $env:GOCACHE = "$build\go-cache"
    $env:GOMODCACHE = "$env:GOPATH\pkg\mod"
    $env:GOWORK = "$helper\go.work"
    $env:TEMP = $env:TMP = "$build\buildtemp"
    $env:GOPROXY = $env:GOENV = 'off'
    $env:GOTOOLCHAIN = 'local'
    $env:GOFLAGS = '-buildvcs=false'
    $env:CGO_ENABLED = '0'
    $env:SISR_QA_REPLAY_CHILD = $null
    $env:SISR_QA_REPLAY_DIRECT = if ($DirectMotion) { '1' } elseif ($NeutralMotion) { 'neutral' } else { '0' }
    $env:SISR_QA_REPLAY_READS = [string]$PendingReads
    $env:SISR_QA_REPLAY_RESULT = $outFile
    $env:SISR_QA_REPLAY_SAMPLES = [string]$Samples
    $env:SISR_QA_REPLAY_RATES = $Rates -join ','
    $env:SISR_QA_REPLAY_PACED_HOST = if ($PacedHost) { '1' } else { '0' }
    $env:SISR_QA_REPLAY_WAIT = if ($WaitForAck) { '1' } else { '0' }
    [IO.File]::WriteAllText($map, ($overlay | ConvertTo-Json -Depth 4))
    $opts = @("-overlay=$map", '-tags=studio,replay', '-trimpath')
    if ($WithMotion) {
        & "$env:GOROOT\bin\go.exe" test @opts -c -o $worker .
        if ($LASTEXITCODE) { throw 'Failed to compile the offline relay worker' }
        & python "$PSScriptRoot\relay-latency\motion.py" $worker @buildLogs
    } else {
        & "$env:GOROOT\bin\go.exe" test @opts -count=1 -timeout=35m -run '^TestMappedRelayReplay$' .
    }
    if ($LASTEXITCODE -or !(Test-Path -LiteralPath $outFile -PathType Leaf)) { throw 'Mapped relay replay failed' }
} finally {
    Pop-Location
    foreach ($k in $old.Keys) { [Environment]::SetEnvironmentVariable($k,$old[$k],'Process') }
    if (Test-Path -LiteralPath $worker -PathType Leaf) { Remove-Item -LiteralPath $worker }
    if (Test-Path -LiteralPath $map -PathType Leaf) { Remove-Item -LiteralPath $map }
}
$stats = Get-Content -LiteralPath $outFile -Raw | ConvertFrom-Json
if (!$WithMotion) {
    if ($PendingReads -gt 1) {
        Write-Host "Outstanding reads = $($stats.pending_reads)   Verified unlinks = $($stats.verified_unlinks)"
    }
    Write-Host "Host paced by descriptor = $($stats.paced_host)   IN interval = $($stats.input_interval_us) us   Idle average = $($stats.idle_average_us) us"
}
$stats.results | ForEach-Object {
    [PSCustomObject]@{
        Mode = if ($WithMotion) { $_.mode } else { 'pipe' }
        Hz = $_.target_hz
        ActualHz = $_.actual_hz
        Sent = $_.sent
        Missed = $_.coalesced
        Over2ms = $_.latency.over_2ms
        LostTaps = $_.lost_one_frame_pulses
        LostEdges = $_.lost_transitions
        PrepP99_us = $_.preprocess.p99_us
        WriteP99_us = $_.pipe_write.p99_us
        P50_us = $_.latency.p50_us
        P99_us = $_.latency.p99_us
        P999_us = $_.latency.p999_us
        Max_us = $_.latency.max_us
    }
} | Format-Table -Property * -AutoSize | Out-String -Width 200 | Write-Host
if ($stats.results | Where-Object { $_.actual_hz -lt ($_.target_hz * 0.95) }) {
    Write-Warning 'A sender ran below 95% of the requested rate. Check ActualHz and input_spacing in the JSON.'
}
Write-Host "Saved $outFile"
