#Requires -Version 5.1
[CmdletBinding()]
param(
    [switch]$SkipTests
)

$ErrorActionPreference = "Stop"
$toolchain = "stable-x86_64-pc-windows-msvc"
$target = "x86_64-pc-windows-msvc"

if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -or
    -not (Get-Command rustup -ErrorAction SilentlyContinue)) {
    throw "Install Rust from https://rustup.rs and Microsoft C++ Build Tools with the Windows SDK."
}

Push-Location $PSScriptRoot
try {
    cargo "+$toolchain" --version
    if ($LASTEXITCODE -ne 0) {
        throw "Run: rustup toolchain install $toolchain --profile minimal --component rustfmt"
    }

    if (-not $SkipTests) {
        cargo "+$toolchain" test --locked --target $target --lib
        if ($LASTEXITCODE -ne 0) { throw "Tests failed." }
    }

    cargo "+$toolchain" build --locked --release --target $target
    if ($LASTEXITCODE -ne 0) { throw "Release build failed." }
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
    $exe = Join-Path $targetDir "$target\release\sboard.exe"
    Write-Host "Built executable: $((Resolve-Path $exe).Path)"
} finally {
    Pop-Location
}
