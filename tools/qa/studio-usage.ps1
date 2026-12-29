# Read-only sampling on Windows. Run from PowerShell 7 with Studio already running.
# Example: ./studio-usage.ps1 -Seconds 120 -OutputPath .\run.json -IncludeRelay
# -GameId optionally records whether that process is in front. No input events,
# titles or user paths are recorded. Relay helpers must match the app folder.
# CPU is normalized over logical processors. Never mix foreground, background
# and minimized samples. A working set includes shared code and mapped files.
[CmdletBinding()]
param(
    [ValidateRange(5,86400)][int]$Seconds = 120,
    [int]$StudioId = 0,
    [int]$GameId = 0,
    [switch]$IncludeRelay,
    [Parameter(Mandatory)][string]$OutputPath
)
$ErrorActionPreference = 'Stop'
$file = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
if (Test-Path -LiteralPath $file) { throw "File exists: $file" }
if (!$StudioId) {
    $studio = @(Get-Process -Name 'SISR Studio')
    if ($studio.Count -ne 1) { throw 'Specify one Studio process with -StudioId.' }
    $StudioId = $studio[0].Id
}
$studioProcess = Get-Process -Id $StudioId
if ($studioProcess.ProcessName -ne 'SISR Studio') { throw 'Unexpected process name.' }
if ($GameId -and !(Get-Process -Id $GameId -ErrorAction Ignore)) { throw 'Game process not running.' }
if (!('StudioMeter' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class StudioMeter {
    [DllImport("kernel32")] static extern IntPtr OpenProcess(uint access, bool inherit, int id);
    [DllImport("kernel32", CharSet=CharSet.Unicode)] static extern bool QueryFullProcessImageName(
        IntPtr process, int flags, System.Text.StringBuilder path, ref int size);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr process);
    // Process.Path may require module access that is unavailable for elevated instances.
    public static string ImageDirectory(int id) {
        var h = OpenProcess(0x1000, false, id); // PROCESS_QUERY_LIMITED_INFORMATION
        if (h == IntPtr.Zero) return null;
        try {
            int size = 32768;
            var path = new System.Text.StringBuilder(size);
            return QueryFullProcessImageName(h, 0, path, ref size)
                ? System.IO.Path.GetDirectoryName(path.ToString()) : null;
        } finally { CloseHandle(h); }
    }
    [DllImport("user32")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
    public static uint ForegroundId() {
        uint front;
        GetWindowThreadProcessId(GetForegroundWindow(),out front);
        return front;
    }
    public static string State(IntPtr h, uint id, uint front) {
        if (id == front) return "foreground";
        if (h == IntPtr.Zero || !IsWindowVisible(h)) return "hidden";
        return IsIconic(h) ? "minimized" : "background";
    }
}
"@
}
$studioHome = if ($IncludeRelay) { [StudioMeter]::ImageDirectory($StudioId) }
if ($IncludeRelay -and !$studioHome) { throw 'Cannot verify the Studio install directory.' }
$cores = [Environment]::ProcessorCount
$clock = [Diagnostics.Stopwatch]::StartNew()
$last = $null
$rows = [Collections.Generic.List[object]]::new()
$privateSamples = [Collections.Generic.List[long]]::new()
$nextPrivate = 0
while ($true) {
    $p = Get-Process -Id $StudioId -ErrorAction SilentlyContinue
    if (!$p -or $p.ProcessName -ne 'SISR Studio') { break }
    $front = [StudioMeter]::ForegroundId()
    $state = [StudioMeter]::State($p.MainWindowHandle,$StudioId,$front)
    $now = [pscustomobject]@{
        cpu=$p.CPU; time=$clock.Elapsed.TotalSeconds; state=$state
        gameActive=if ($GameId) { $front -eq $GameId }
        helpers=@{}; relayValid=$true
    }
    if ($IncludeRelay) {
        foreach ($helper in (Get-Process -Name 'GIH.Mapped','GIH.Switch' -ErrorAction Ignore)) {
            $helperHome = [StudioMeter]::ImageDirectory($helper.Id)
            if (!$helperHome -or $null -eq $helper.CPU) { $now.relayValid=$false; continue }
            if ($helperHome -ne $studioHome) { continue }
            $now.helpers[$helper.Id] = [pscustomobject]@{
                name=$helper.ProcessName; sec=$helper.CPU; ws=$helper.WorkingSet64
            }
        }
    }
    if ($null -eq $now.cpu) { throw 'Cannot read process CPU time.' }
    if ($last) {
        $elapsed = $now.time - $last.time
        $cpu = $now.cpu - $last.cpu
        if ($cpu -lt 0) { break }
        $relayValid = $IncludeRelay -and $now.relayValid -and $last.relayValid -and
            ($now.helpers.Count -eq $last.helpers.Count)
        $helpers = @(foreach ($id in $now.helpers.Keys) {
            $helper = $now.helpers[$id]
            $previous = $last.helpers[$id]
            if (!$previous -or $helper.name -ne $previous.name -or $helper.sec -lt $previous.sec) {
                $relayValid=$false
                continue
            }
            [pscustomobject]@{
                name=$helper.name
                cpuSeconds=$helper.sec - $previous.sec
                workingSetBytes=$helper.ws
            }
        })
        $rows.Add([pscustomobject]@{
            state = if ($now.state -eq $last.state) { $state } else { 'transition' }
            time = $now.time
            elapsed = $elapsed
            cpuSeconds = $cpu
            cpuPercent = 100 * $cpu / ($elapsed * $cores)
            workingSetBytes = $p.WorkingSet64
            privateCommittedBytes = $p.PrivateMemorySize64
            handles = $p.HandleCount
            threads = $p.Threads.Count
            gameActive = if ($GameId -and $now.gameActive -eq $last.gameActive) { $now.gameActive }
            relayMeasured = $relayValid
            relay = $helpers
        })
    }
    $last = $now
    if ($now.time -ge $Seconds) { break }
    if ($now.time -ge $nextPrivate) {
        $nextPrivate = $now.time + 10
        try {
            $counter = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$StudioId"
            if ($counter.WorkingSetPrivate -gt 0) { $privateSamples.Add([long]$counter.WorkingSetPrivate) }
        } catch { $nextPrivate = $Seconds + 1 }
    }
    $delay = [int](1000 * ($now.time + 1 - $clock.Elapsed.TotalSeconds))
    if ($delay -gt 0) { Start-Sleep -Milliseconds $delay }
}
$summary = foreach ($group in ($rows | Group-Object state)) {
    $total = ($group.Group | Measure-Object elapsed -Sum).Sum
    $consumed = ($group.Group | Measure-Object cpuSeconds -Sum).Sum
    $working = $group.Group | Measure-Object workingSetBytes -Maximum -Average
    [pscustomobject]@{
        state = $group.Name
        intervals = $group.Count
        seconds = [math]::Round($total,3)
        cpuPercent = [math]::Round(100 * $consumed / ($cores * $total),4)
        meanWorkingSetMiB = [math]::Round($working.Average / 1MB,3)
        peakWorkingSetMiB = [math]::Round($working.Maximum / 1MB,3)
    }
}
$result = [pscustomobject]@{
    processId=$StudioId
    logicalProcessors=$cores
    complete=($clock.Elapsed.TotalSeconds -ge $Seconds)
    summary=@($summary)
    privateWorkingSetBytes=$privateSamples
    intervals=$rows
}
$stream = [IO.File]::Open($file, 'CreateNew', 'Write', 'None')
try {
    $bytes = [Text.Encoding]::UTF8.GetBytes(($result | ConvertTo-Json -Depth 6 -Compress))
    $stream.Write($bytes,0,$bytes.Length)
} finally { $stream.Dispose() }
$summary
