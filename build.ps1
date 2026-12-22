$ErrorActionPreference='Stop'
& (Join-Path $PSScriptRoot 'build.cmd')
if ($LASTEXITCODE) { throw 'Rust release failed' }
