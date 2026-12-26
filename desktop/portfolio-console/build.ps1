# Build Portfolio Console (release) and copy the binary to dist/.
# Usage: .\build.ps1 [-Toolchain stable-x86_64-pc-windows-gnu]
param(
    [string]$Toolchain = ""
)
$ErrorActionPreference = 'Continue'
Set-Location -LiteralPath $PSScriptRoot

# Keep local folder and user names out of the program file.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$env:RUSTFLAGS = "--remap-path-prefix=$cargoHome=cargo --remap-path-prefix=$PSScriptRoot=app"

function Invoke-Cargo([string]$prefix) {
    if ($prefix) {
        cargo "+$prefix" build --release -p console-app
    } else {
        cargo build --release -p console-app
    }
}

if ($Toolchain) {
    Invoke-Cargo $Toolchain
} else {
    Invoke-Cargo ""
    if ($LASTEXITCODE -ne 0) {
        Write-Output "Default toolchain failed (linker?); retrying with the GNU toolchain..."
        Invoke-Cargo "stable-x86_64-pc-windows-gnu"
    }
}
if ($LASTEXITCODE -ne 0) {
    Write-Error "Build failed."
    exit $LASTEXITCODE
}

New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item target\release\console-app.exe dist\portfolio-console.exe -Force
Write-Output ("Built: " + (Resolve-Path dist\portfolio-console.exe))
