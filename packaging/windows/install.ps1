# Installs for the current user. No administrator rights needed.
# Uses the programs beside this script, or else the ones just built.
# The island asks before connecting to a new AI tool. If you agree, it saves
# a copy of the tool's settings file before adding entries to it.
# Opens at sign-in, unless that was turned off in the island or with -NoStartup.
param([switch]$NoStartup, [switch]$NoLaunch)
$ErrorActionPreference = 'Stop'
$from = $PSScriptRoot
if (-not (Test-Path (Join-Path $from 'skylight.exe'))) { $from = Join-Path $PSScriptRoot '..\..\target\release' }
$to = Join-Path $env:LOCALAPPDATA 'Skylight'
$exe = Join-Path $to 'skylight.exe'
$files = 'skylight.exe', 'skylight-hook.exe', 'sky.exe', 'skylight-dock.exe'
foreach ($f in $files) {
    if (-not (Test-Path (Join-Path $from $f))) { throw "$f is missing. Run: cargo build --release --workspace" }
}
Get-Process skylight -ErrorAction SilentlyContinue | Stop-Process
Start-Sleep -Milliseconds 500
# The dock ends with it, once the taskbar is back.
Get-Process skylight-dock -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $to 'skylight-dock.exe') } | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $to | Out-Null
foreach ($f in $files) { Copy-Item (Join-Path $from $f) $to -Force }
# Skylight Control, if it was packed too.
$control = Join-Path $to 'control'
Get-Process skylight-control -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $control 'skylight-control.exe') } | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
if (Test-Path $control) { Remove-Item $control -Recurse }
if (Test-Path (Join-Path $from 'control')) { Copy-Item (Join-Path $from 'control') $to -Recurse }
& (Join-Path $PSScriptRoot 'old-name.ps1') -Hook (Join-Path $to 'skylight-hook.exe')
& (Join-Path $PSScriptRoot 'path.ps1') -Add $to
$link = (New-Object -ComObject WScript.Shell).CreateShortcut(
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'Skylight.lnk'))
$link.TargetPath = $exe
$link.Save()
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$settings = Join-Path $env:APPDATA 'Skylight\settings.txt'
if (-not (Test-Path $settings)) { $settings = Join-Path $env:APPDATA 'Dynamic Islet\settings.txt' }
$off = (Test-Path $settings) -and (Select-String -Path $settings -Pattern '^\s*start_with_windows\s*=\s*no' -Quiet)
if ($NoStartup -or $off) {
    Remove-ItemProperty $run Skylight -ErrorAction SilentlyContinue
} else {
    Set-ItemProperty $run Skylight "`"$exe`""
}
if (-not $NoLaunch) { Start-Process $exe }
"Skylight asks before connecting to new AI tools. You can change your choice under AI tools."
"Installed to $to. Open a new terminal to use the sky command."
if (-not ($NoStartup -or $off)) { "It opens when you sign in. Turn that off in its settings, under General." }
