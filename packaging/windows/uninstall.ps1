# Removes the app for the current user. Settings are kept unless -Settings.
param([switch]$Settings)
$to = Join-Path $env:LOCALAPPDATA 'Skylight'
$exe = Join-Path $to 'skylight.exe'
Get-Process skylight -ErrorAction SilentlyContinue | Stop-Process
Start-Sleep -Milliseconds 500
# The dock ends with it, once the taskbar is back.
Get-Process skylight-dock -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $to 'skylight-dock.exe') } | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
# Takes our entries out of the AI tools' settings, and ends the voice chat sign-in.
if (Test-Path $exe) { Start-Process $exe '--disconnect' -Wait }
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' Skylight -ErrorAction SilentlyContinue
Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'Skylight.lnk') -ErrorAction SilentlyContinue
& (Join-Path $PSScriptRoot 'path.ps1') -Remove $to
& (Join-Path $PSScriptRoot 'old-name.ps1')
foreach ($f in 'skylight.exe', 'skylight-hook.exe', 'sky.exe', 'skylight-dock.exe') { Remove-Item (Join-Path $to $f) -ErrorAction SilentlyContinue }
$control = Join-Path $to 'control'
if (Test-Path $control) {
    $program = Join-Path $control 'skylight-control.exe'
    Get-Process skylight-control -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $program } | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    # Its helper is there on some laptops. The app needs it too, if that is installed.
    $app = Join-Path $env:LOCALAPPDATA 'SkylightControl\skylight-control.exe'
    if ((Test-Path 'HKLM:\SYSTEM\CurrentControlSet\Services\SkylightControlHelper') -and -not (Test-Path $app)) {
        Start-Process (Join-Path $control 'skylight-control-helper.exe') '--remove' -Verb RunAs -Wait -ErrorAction SilentlyContinue
    }
    Remove-Item $control -Recurse
}
if ((Test-Path $to) -and -not (Get-ChildItem $to)) { Remove-Item $to }
Remove-Item (Join-Path $env:LOCALAPPDATA 'Skylight-update') -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item (Join-Path $env:LOCALAPPDATA 'Skylight-setup') -Recurse -Force -ErrorAction SilentlyContinue
if ($Settings) {
    foreach ($f in 'settings.txt', 'usage.json', 'update.txt') {
        Remove-Item (Join-Path $env:APPDATA "Skylight\$f") -ErrorAction SilentlyContinue
    }
}
'Removed.'
