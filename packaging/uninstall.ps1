$ErrorActionPreference = 'Stop'

Get-Process liquid-player -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 250

$classesBase = 'HKCU:\Software\Classes'
$progId = 'LiquidPlayer.Media'

$extensions = @(
    '.mp4', '.mkv', '.avi', '.mov', '.wmv', '.flv', '.webm', '.m4v', '.ts', '.m2ts', '.rmvb', '.3gp', '.mpeg', '.mpg', '.ogv', '.asf',
    '.mp3', '.flac', '.wav', '.aac', '.ogg', '.oga', '.m4a', '.opus', '.wma', '.aiff', '.alac', '.mka', '.ape', '.dsf', '.dff'
)

foreach ($ext in $extensions) {
    $owp = Join-Path $classesBase "$ext\OpenWithProgids"
    if (Test-Path $owp) {
        Remove-ItemProperty -Path $owp -Name $progId -ErrorAction SilentlyContinue
    }
}

Remove-Item -Path (Join-Path $classesBase $progId) -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item -Path (Join-Path $classesBase 'Applications\liquid-player.exe') -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item -Path 'HKCU:\Software\LiquidSuite\LiquidPlayer' -Recurse -Force -ErrorAction SilentlyContinue
if (Test-Path 'HKCU:\Software\LiquidSuite') {
    if ((Get-ChildItem 'HKCU:\Software\LiquidSuite' -ErrorAction SilentlyContinue).Count -eq 0) {
        Remove-Item 'HKCU:\Software\LiquidSuite' -Force -ErrorAction SilentlyContinue
    }
}
if (Test-Path 'HKCU:\Software\RegisteredApplications') {
    Remove-ItemProperty -Path 'HKCU:\Software\RegisteredApplications' -Name 'LiquidPlayer' -ErrorAction SilentlyContinue
}

$startMenuDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\LiquidPlayer'
Remove-Item -Path $startMenuDir -Recurse -Force -ErrorAction SilentlyContinue

$desktopLink = Join-Path ([Environment]::GetFolderPath('Desktop')) 'LiquidPlayer.lnk'
Remove-Item -Path $desktopLink -Force -ErrorAction SilentlyContinue

$installDir = Join-Path $env:LOCALAPPDATA 'Programs\LiquidPlayer'
if (Test-Path $installDir) {
    Remove-Item -Path $installDir -Recurse -Force
}

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ShellRefreshUninst {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);
}
"@
[ShellRefreshUninst]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)

Write-Host '已干净卸载 LiquidPlayer 与所有文件打开关联注册表项。'
