# Resolve the same locked JSON parser used by Studio for standalone rustc builds.
function Get-StudioJsonArgs([string]$Project) {
    $old = $env:CARGO_HOME
    $oldFlags = $env:RUSTFLAGS
    $oldTarget = $env:CARGO_TARGET_DIR
    try {
        $env:CARGO_HOME = "$Project\.build\cargo"
        $env:CARGO_TARGET_DIR = "$Project\target"
        $env:RUSTFLAGS = '-Clink-arg=--stack=8388608 -Clinker=rust-lld -Clinker-flavor=ld.lld -Clink-self-contained=yes'
        $records = & cargo build --manifest-path "$Project\Cargo.toml" --offline --locked --release -p serde_json --message-format=json
        if ($LASTEXITCODE) { throw 'Failed to build the locked JSON parser' }
        $libs = @($records | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object reason -eq 'compiler-artifact' | ForEach-Object { $_.filenames } | Where-Object { $_ -like '*.rlib' })
        $json = @($libs | Where-Object { [IO.Path]::GetFileName($_) -match '^libserde_json(-[0-9a-f]+)?\.rlib$' })
        if ($json.Count -ne 1) { throw 'Cannot resolve serde_json' }
        "--extern"
        "serde_json=$($json[0])"
        $libs | ForEach-Object { "-Ldependency=$([IO.Path]::GetDirectoryName($_))" } | Sort-Object -Unique
    } finally {
        $env:RUSTFLAGS = $oldFlags
        $env:CARGO_HOME = $old
        $env:CARGO_TARGET_DIR = $oldTarget
    }
}
