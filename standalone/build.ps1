<#
.SYNOPSIS
    Build script for Invest Connector on Windows

.DESCRIPTION
    Builds all Rust crates in release mode.

.EXAMPLE
    .\build.ps1
    .\build.ps1 -Clean
    .\build.ps1 -Test
#>

param(
    [switch]$Clean,
    [switch]$Test,
    [switch]$Release
)

$ErrorActionPreference = "Stop"

$projectRoot = Split-Path -Parent $MyInvocation.MyCommand.Definition

Write-Host "Building Invest Connector..." -ForegroundColor Cyan
Write-Host "Project: $projectRoot" -ForegroundColor Gray

# Check Rust installation
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "Rust not found. Install from https://rustup.rs/" -ForegroundColor Red
    exit 1
}

Write-Host "Rust:  $(rustc --version)" -ForegroundColor Green
Write-Host "Cargo: $(cargo --version)" -ForegroundColor Green

Push-Location $projectRoot
try {
    # Native tools write progress to stderr; don't let that abort the script.
    $ErrorActionPreference = "Continue"

    if ($Clean) {
        Write-Host "Cleaning previous builds..." -ForegroundColor Yellow
        cargo clean
        if ($LASTEXITCODE -ne 0) { throw "cargo clean failed" }
    }

    $buildArgs = @("build")
    if ($Release) { $buildArgs += "--release" }

    Write-Host "`nBuilding workspace..." -ForegroundColor Cyan
    cargo @buildArgs --workspace 2>&1 | ForEach-Object { Write-Host $_ }
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }

    if ($Test) {
        Write-Host "`nRunning tests..." -ForegroundColor Cyan
        cargo test --workspace 2>&1 | ForEach-Object { Write-Host $_ }
        if ($LASTEXITCODE -ne 0) { throw "cargo test failed with exit code $LASTEXITCODE" }
    }

    Write-Host "`nBuild complete!" -ForegroundColor Green

    $binDir = if ($Release) { "target\release" } else { "target\debug" }
    Write-Host "`nBinaries:" -ForegroundColor Gray
    Get-ChildItem "$binDir\invest*.exe" -ErrorAction SilentlyContinue | ForEach-Object {
        Write-Host "  $($_.FullName) ($([math]::Round($_.Length/1MB, 1)) MB)" -ForegroundColor Gray
    }

    Write-Host "`nNext steps:" -ForegroundColor Cyan
    Write-Host "  1. Initialize:   .\$binDir\invest.exe init" -ForegroundColor Gray
    Write-Host "  2. Health check: .\$binDir\invest.exe health" -ForegroundColor Gray
    Write-Host "  3. Analyze:      .\$binDir\invest.exe analyze" -ForegroundColor Gray
    Write-Host "  4. MCP server:   .\$binDir\invest-mcp.exe" -ForegroundColor Gray
}
finally {
    Pop-Location
}
