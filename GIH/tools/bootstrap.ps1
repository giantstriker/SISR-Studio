# Fetch public Microsoft packages into this folder only. No system install or driver registration.
# Microsoft SDK, WDK and VS Build Tools license terms apply.
$ErrorActionPreference='Stop'
$vc='https://download.visualstudio.microsoft.com/download/pr'
$ver='10.0.26100.6584'
$items=@(
 @('microsoft.windows.sdk.cpp','5D31B38205BDD9AC761B4CB39FBBC6B7209B01C11194324AFC674D7D119483A0'),
 @('microsoft.windows.wdk.x64','C393D03DFB640B5C92F546B32F6770EF68CD3AAF691956E7D66D8E2C28A1B55E'),
 @('Microsoft.VC.14.44.17.14.CRT.Headers.base','852382a9aa73502b7849c1bcadfb603ba7175c4e8b60e6aba03c7de711d4ece5','c610cd8c-801b-44b8-a80a-82cc382aeb43'),
 @('Microsoft.VC.14.44.17.14.Tools.HostX64.TargetX64.base','fb0eb9097fcac86ae264917fa543aecb6ab88c6656f29d912de56bfde802c541','68398668-2749-47a9-a7be-0f777acfa4bf'),
 @('Microsoft.VC.14.44.17.14.Tools.HostX64.TargetX64.Res.base','aa79883c5534acad5f506f66a6e4f40c0a1f89b6867c3733d82583c34d7f0b30','68398668-2749-47a9-a7be-0f777acfa4bf','.enu')
)
foreach($entry in $items){
 $id,$hash,$guid,$lang=$entry
 $url=if($guid){"$vc/$guid/$hash/$id$lang.vsix"}else{"https://api.nuget.org/v3-flatcontainer/$id/$ver/$id.$ver.nupkg"}
 $target=Join-Path $PSScriptRoot "$id.zip"
 if(!(Test-Path -LiteralPath $target)){
  & curl.exe --retry 2 -fsSL --proto '=https' --proto-redir '=https' $url -o "$target.download"
  if ($LASTEXITCODE) {throw "Download failed for $id"}
  Move-Item -LiteralPath "$target.download" -Destination $target
 }
 if((Get-FileHash -Algorithm SHA256 -LiteralPath $target).Hash -ne $hash){throw "Unexpected SHA256 for $id"}
 Write-Output "Verified $id"
 if($guid){
  $archive=[IO.Compression.ZipFile]::OpenRead($target)
  try {
   foreach($file in $archive.Entries) {
    if(!$file.FullName.StartsWith('Contents/') -or !$file.Name){continue}
    $out=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot $file.FullName))
    if(!$out.StartsWith("$PSScriptRoot\Contents\",[StringComparison]::OrdinalIgnoreCase)){throw "Invalid path"}
    if(Test-Path -LiteralPath $out){continue}
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($out))
    [IO.Compression.ZipFileExtensions]::ExtractToFile($file,$out)
   }
  } finally {$archive.Dispose()}
 }else{
  $out=Join-Path $PSScriptRoot $id
  if(!(Test-Path -LiteralPath $out)){[IO.Compression.ZipFile]::ExtractToDirectory($target,$out)}
 }
}
