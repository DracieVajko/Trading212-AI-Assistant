<#
.SYNOPSIS
    Invest Connector Initialization Script for Windows

.DESCRIPTION
    Sets up configuration, directories, and API keys after building.
    Stores broker API keys in Windows Credential Manager.

.EXAMPLE
    .\scripts\init.ps1
    .\scripts\init.ps1 -DataDir "D:\InvestData" -Brokers "trading212","alpaca"
#>

param(
    [string]$DataDir = "$env:USERPROFILE\.invest-connector",
    [string[]]$Brokers = @("trading212"),
    [switch]$GenerateKeys,
    [switch]$ScheduleTasks
)

$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$projectRoot = Split-Path -Parent $scriptDir
$binDir = Join-Path $projectRoot "target\release"
$investBin = Join-Path $binDir "invest.exe"

Write-Host "🚀 Invest Connector Initialization (Windows)" -ForegroundColor Cyan
Write-Host "==============================================" -ForegroundColor Cyan
Write-Host "Data dir: $DataDir" -ForegroundColor Gray
Write-Host "Binary: $investBin" -ForegroundColor Gray
Write-Host "Brokers: $($Brokers -join ', ')" -ForegroundColor Gray
Write-Host ""

# Check binary
if (-not (Test-Path $investBin)) {
    Write-Host "❌ Binary not found at $investBin" -ForegroundColor Red
    Write-Host "Run .\build.ps1 first" -ForegroundColor Yellow
    exit 1
}

# Create directories
Write-Host "📁 Creating directories..." -ForegroundColor Blue
$dirs = @(
    $DataDir,
    Join-Path $DataDir "reports",
    Join-Path $DataDir "backup",
    Join-Path $DataDir "cache",
    Join-Path $DataDir "logs"
)
foreach ($dir in $dirs) {
    if (-not (Test-Path $dir)) {
        New-Item -ItemType Directory -Path $dir -Force | Out-Null
        Write-Host "  Created: $dir" -ForegroundColor Green
    }
}
Write-Host "✅ Directories created" -ForegroundColor Green

# Config directory
$configDir = Join-Path $env:APPDATA "invest-connector"
if (-not (Test-Path $configDir)) {
    New-Item -ItemType Directory -Path $configDir -Force | Out-Null
}

# Generate config.yaml
$configFile = Join-Path $configDir "config.yaml"
$exampleConfig = Join-Path $projectRoot "config.example.yaml"

if (-not (Test-Path $configFile)) {
    Write-Host "📝 Generating config.yaml..." -ForegroundColor Blue
    Copy-Item $exampleConfig $configFile -Force
    
    # Update paths
    (Get-Content $configFile) -replace '~/\.invest-connector', $DataDir -replace '~/\.config/invest-connector', $configDir | Set-Content $configFile
    Write-Host "✅ Config created at $configFile" -ForegroundColor Green
} else {
    Write-Host "⚠️ Config already exists at $configFile" -ForegroundColor Yellow
}

# Generate internal API keys
$keyFile = Join-Path $configDir "internal_keys.json"
if (-not (Test-Path $keyFile) -or $GenerateKeys) {
    Write-Host "🔐 Generating internal API keys..." -ForegroundColor Blue
    $keys = @{
        engine_api_key = [System.Web.Security.Membership]::GeneratePassword(64, 0)
        mcp_api_key = [System.Web.Security.Membership]::GeneratePassword(64, 0)
        webhook_secret = [System.Web.Security.Membership]::GeneratePassword(64, 0)
        created_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    }
    $keys | ConvertTo-Json -Depth 3 | Set-Content $keyFile
    # Restrict permissions
    $acl = Get-Acl $keyFile
    $acl.SetAccessRuleProtection($true, $false)
    $rule = New-Object System.Security.AccessControl.FileSystemAccessRule($env:USERNAME, "FullControl", "Allow")
    $acl.SetAccessRule($rule)
    Set-Acl $keyFile $acl
    Write-Host "✅ Internal keys generated at $keyFile" -ForegroundColor Green
} else {
    Write-Host "⚠️ Internal keys already exist" -ForegroundColor Yellow
}

# Store broker API keys in Windows Credential Manager
Write-Host "🔐 Setting up Windows Credential Manager for broker keys..." -ForegroundColor Blue
foreach ($broker in $Brokers) {
    $target = "invest-connector/$broker"
    Write-Host "  $broker: Use 'cmdkey /add:$target /user:api_key /pass:<your_key>' to store keys" -ForegroundColor Gray
}
Write-Host "  Or configure via Cindy plugin settings UI" -ForegroundColor Gray

# Test engine
Write-Host "🔍 Testing engine..." -ForegroundColor Blue
try {
    & $investBin --config $configFile health
    Write-Host "✅ Engine health check passed" -ForegroundColor Green
} catch {
    Write-Host "⚠️ Engine health check failed (may need broker config)" -ForegroundColor Yellow
}

# Create scheduled tasks
if ($ScheduleTasks) {
    Write-Host "⏰ Creating scheduled tasks (3x daily: 6:00, 12:00, 18:00)..." -ForegroundColor Blue
    
    $taskName = "InvestConnector"
    $action = New-ScheduledTaskAction -Execute $investBin -Argument "--config $configFile analyze"
    $trigger1 = New-ScheduledTaskTrigger -Daily -At 06:00
    $trigger2 = New-ScheduledTaskTrigger -Daily -At 12:00
    $trigger3 = New-ScheduledTaskTrigger -Daily -At 18:00
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable
    
    Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger1,$trigger2,$trigger3 -Settings $settings -Force
    Write-Host "✅ Scheduled task '$taskName' created" -ForegroundColor Green
}

Write-Host ""
Write-Host "🎉 Initialization Complete!" -ForegroundColor Green
Write-Host "=============================" -ForegroundColor Green
Write-Host ""
Write-Host "📁 Config: $configFile" -ForegroundColor Gray
Write-Host "📁 Data: $DataDir" -ForegroundColor Gray
Write-Host "🔑 Internal keys: $keyFile" -ForegroundColor Gray
Write-Host ""
Write-Host "Next steps:" -ForegroundColor Cyan
Write-Host "  1. Configure brokers: $investBin --config $configFile config" -ForegroundColor Gray
Write-Host "  2. Or use Cindy plugin settings UI" -ForegroundColor Gray
Write-Host "  3. Run analysis: $investBin --config $configFile analyze" -ForegroundColor Gray
Write-Host "  4. Start MCP server: $binDir\invest-mcp.exe" -ForegroundColor Gray
Write-Host ""
if ($ScheduleTasks) {
    Write-Host "Scheduled runs: 3x daily at 6:00, 12:00, 18:00" -ForegroundColor Cyan
    Write-Host "View in Task Scheduler: InvestConnector" -ForegroundColor Gray
}
Write-Host ""