# Run under Windows PowerShell for WinRT projection.
param([string]$Probe,[int]$Seconds=35)
$ErrorActionPreference='Stop'
$t=[Windows.Gaming.Input.RawGameController,Windows.Gaming.Input,ContentType=WindowsRuntime]
$null=$t::RawGameControllers
Start-Sleep -Milliseconds 850
for($i=0;$i -lt $Seconds;$i++){
 $a=& $Probe | ConvertFrom-Json
 if($LASTEXITCODE -ne 0){throw 'DirectInput enumeration failed'}
 $gi=@(& (Join-Path (Split-Path $Probe) 'game-input.exe'))
 if($LASTEXITCODE -ne 0){throw 'GameInput enumeration failed'}
 [ordered]@{gameInput=$gi; at=[DateTimeOffset]::Now.ToString('o'); wgi=@($t::RawGameControllers | ForEach-Object {'{0:X4}:{1:X4}' -f $_.HardwareVendorId,$_.HardwareProductId}); api=$a} | ConvertTo-Json -Depth 5 -Compress
 Start-Sleep -Milliseconds 900
}
