$ErrorActionPreference='Stop'
dotnet publish "$PSScriptRoot/GIH.Switch.csproj" -c Release -r win-x64 --self-contained true -o "$PSScriptRoot/out"
if ($LASTEXITCODE) { throw "Switcher build failed $LASTEXITCODE" }
Get-FileHash -LiteralPath "$PSScriptRoot/out/GIH.Switch.exe"
