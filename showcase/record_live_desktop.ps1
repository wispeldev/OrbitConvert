# OrbitConvert Live Windows Desktop Screen Recorder
# Run this script from your normal Windows PowerShell terminal (Default desktop)
# while OrbitConvert (orbit-convert.exe) is running in the system tray.

param(
    [string]$OutMp4 = "$PSScriptRoot\..\docs\media\orbitconvert-live-desktop.mp4",
    [int]$DurationSeconds = 25
)

$ErrorActionPreference = "Stop"
$exe = Resolve-Path "$PSScriptRoot\..\src-tauri\target\release\orbit-convert.exe"
$filesDir = Resolve-Path "$PSScriptRoot\files"

if (-not (Get-Process -Name "orbit-convert" -ErrorAction SilentlyContinue)) {
    Start-Process $exe
    Start-Sleep -Seconds 2
}

explorer.exe $filesDir
Start-Sleep -Seconds 1

Write-Host "Recording 1920x1080 desktop for $DurationSeconds seconds -> $OutMp4" -ForegroundColor Cyan
Write-Host "Now hold CTRL + SHIFT + Left Click on files in Explorer!" -ForegroundColor Yellow

ffmpeg -y -f gdigrab -framerate 30 -t $DurationSeconds -i desktop `
    -c:v libx264 -preset fast -crf 18 -pix_fmt yuv420p -movflags +faststart "$OutMp4"

Write-Host "Done! Saved to $OutMp4" -ForegroundColor Green
