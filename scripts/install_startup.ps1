param([string]$Root = (Split-Path -Parent $PSScriptRoot))
$ErrorActionPreference = 'Stop'
$Root = $Root.Trim().TrimEnd('\')

$script = Join-Path $Root 'scripts\watchdog.py'
if (-not (Test-Path -LiteralPath $script)) {
    throw "watchdog.py not found: $script"
}

# Prefer the Windows launcher (supports -3.12), then pythonw, then python.
$launcher = (Get-Command pyw.exe -ErrorAction SilentlyContinue).Source
$arguments = "-3.12 `"$script`" start"
if (-not $launcher) {
    $launcher = (Get-Command pythonw.exe -ErrorAction SilentlyContinue).Source
    $arguments = "`"$script`" start"
}
if (-not $launcher) {
    $launcher = (Get-Command python.exe -ErrorAction SilentlyContinue).Source
    $arguments = "`"$script`" start"
}
if (-not $launcher) {
    throw 'no Python launcher found (pyw.exe, pythonw.exe or python.exe)'
}

$startup = [Environment]::GetFolderPath('Startup')
$lnk = Join-Path $startup 'PortfolioAI-Watchdog.lnk'
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($lnk)
$shortcut.TargetPath = $launcher
$shortcut.Arguments = $arguments
$shortcut.WorkingDirectory = $Root
$shortcut.Description = 'Portfolio AI watchdog (startup)'
$shortcut.Save()

Write-Output "installed: $lnk"
Write-Output "target:    $launcher $arguments"
