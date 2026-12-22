param([string]$HidHide,[switch]$QA,[string]$Compiler)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot/../..").Path
if(!$Compiler){$Compiler="$root/.build/tools/w64devkit/bin/makensis.exe"}
if(!$HidHide){$HidHide="$root/.build/legacy-access-rollback/Drivers/HidHide_1.5.230_x64.exe"}
$work="$root/.build/setup-$([guid]::NewGuid())"
$stage="$work/payload"
New-Item -Type Directory -Path $stage -Force|Out-Null
$pkg="$root/releases/packages"
Expand-Archive -LiteralPath "$pkg/SISRStudio-Win64.zip" -DestinationPath $stage
Copy-Item -LiteralPath $HidHide -Destination "$stage/Drivers/HidHide_1.5.230_x64.exe"
Copy-Item -LiteralPath "$PSScriptRoot/HidHide.txt","$PSScriptRoot/USBip.txt" -Destination "$stage/Licenses"
$hashes=@{'HidHide_1.5.230_x64.exe'='f4bbbcb82e6258641b887c74bc81c4c5f66e4aa811808dfc304347687b7605f6';'USBip-0.9.8.1-x64.exe'='38cad6d4432b52d5bb9409d9ad03b72fdffc4ada4cd3a48fbeca1a2752a8518a'}
foreach($name in $hashes.Keys){
 $path="$stage/Drivers/$name"
 if((Get-FileHash -LiteralPath $path).Hash -ne $hashes[$name] -or (Get-AuthenticodeSignature -LiteralPath $path).Status -ne 'Valid'){throw "Unverified driver $name"}
}
$files=@(Get-ChildItem $stage -File -Recurse|ForEach-Object {[IO.Path]::GetRelativePath($stage,$_.FullName)})
$install=@()
$remove=@()
foreach($name in $files){
 if($name -notmatch '^[\w .()\\-]+$' -or $name -notmatch '^(SISR Studio\.exe|(Drivers|assets|Engine|Licenses)\\[^\\]+)$'){throw $name}
 $folder=[IO.Path]::GetDirectoryName($name)
 $install+='SetOutPath "$INSTDIR\'+$folder+'"'
 $install+='File "payload\'+$name+'"'
 $remove+='Delete "$INSTDIR\'+$name+'"'
}
foreach($d in @('Drivers','Engine','assets','Licenses')){$remove+='RMDir "$INSTDIR\'+$d+'"'}
Set-Content "$work/files.nsh" $install -Encoding utf8BOM
Set-Content "$work/remove.nsh" $remove -Encoding utf8BOM
Copy-Item "$PSScriptRoot/setup.nsi" $work
$opts=@('/V2','/INPUTCHARSET','UTF8')
if($QA){$opts+='/DQA'}
& $Compiler @opts "$work/setup.nsi"
if($LASTEXITCODE){throw "NSIS failed $work"}
$exe="$work/SISR Studio Setup.exe"
if($QA){
 $fixture=[IO.Path]::GetFullPath("$work/fixture")
 function Invoke-SetupTest([string]$binary,[string[]]$options){
  $proc=Start-Process -FilePath $binary -ArgumentList $options -Wait -PassThru -WindowStyle Hidden
  if($proc.ExitCode){throw "Test exit $($proc.ExitCode)"}
 }
 foreach($pass in 1,2){
  Invoke-SetupTest $exe @('/S')
  foreach($file in $files){
   if((Get-FileHash "$fixture/$file").Hash -ne (Get-FileHash "$stage/$file").Hash){throw "Mismatch $file"}
  }
  if($pass -eq 1){
   foreach($d in @('Data','Backups','Exports')){
    New-Item "$fixture/$d" -ItemType Directory -Force|Out-Null
    Set-Content "$fixture/$d/example.txt" 'keep'
   }
  }
 }
 Invoke-SetupTest "$fixture/Uninstall.exe" @('/S',"_?=$fixture")
 foreach($file in $files){if(Test-Path -LiteralPath "$fixture/$file"){throw "Still installed: $file"}}
 foreach($d in @('Data','Backups','Exports')){if((Get-Content "$fixture/$d/example.txt") -ne 'keep'){throw "Lost $d"}}
 Write-Output "PASS isolated install, upgrade, uninstall, retained data, $($files.Count) files"
}else{
 Copy-Item -LiteralPath $exe -Destination $pkg -Force
 Get-FileHash "$pkg/SISR Studio Setup.exe"|Format-List
}
