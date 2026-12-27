param(
    [ValidateSet("check", "test", "build", "release", "run")]
    [string]$Action = "build",
    [string[]]$ExtraArgs = @()
)

$ErrorActionPreference = "Stop"
$mingwBin = "C:\Users\smith\.cargo\w64devkit\mingw64\bin"
if (Test-Path $mingwBin) {
    $env:PATH = "$mingwBin;$env:PATH"
}

$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    switch ($Action) {
        "check"   { & cargo check --workspace @ExtraArgs }
        "test"    { & cargo test --workspace @ExtraArgs }
        "build"   { & cargo build --workspace @ExtraArgs }
        "release" { & cargo build --release --workspace @ExtraArgs }
        "run"     { & cargo run --release -p qs-win -- @ExtraArgs }
    }
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
