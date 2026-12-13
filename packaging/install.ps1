param(
    [switch]$OpenDefaultApps
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\LiquidPlayer'
$assetsOut = Join-Path $installDir 'assets'

$exeSrc = Join-Path $root 'target\release\liquid-player.exe'
$dllSrc = Join-Path $root 'target\release\libmpv-2.dll'
if (-not (Test-Path $dllSrc)) {
    $dllSrc = Join-Path $root 'vendor\mpv\libmpv-2.dll'
}
$icoSrc = Join-Path $root 'assets\liquid-player.ico'
$demoSrc = Join-Path $root 'assets\demo_aurora.mp4'

if (-not (Test-Path $exeSrc)) {
    throw "未找到 $exeSrc，请先执行 cargo build --release"
}
if (-not (Test-Path $dllSrc)) {
    throw "未找到 libmpv-2.dll（请检查 target\release 或 vendor\mpv）"
}

Get-Process liquid-player -ErrorAction SilentlyContinue | Stop-Process -Force
New-Item -ItemType Directory -Force -Path $installDir, $assetsOut | Out-Null

Copy-Item $exeSrc (Join-Path $installDir 'liquid-player.exe') -Force
Copy-Item $dllSrc (Join-Path $installDir 'libmpv-2.dll') -Force
if (Test-Path $icoSrc) { Copy-Item $icoSrc (Join-Path $assetsOut 'liquid-player.ico') -Force }
if (Test-Path $demoSrc) { Copy-Item $demoSrc (Join-Path $assetsOut 'demo_aurora.mp4') -Force }

$exeInstalled = Join-Path $installDir 'liquid-player.exe'
$icoInstalled = Join-Path $assetsOut 'liquid-player.ico'
if (-not (Test-Path $icoInstalled)) { $icoInstalled = $exeInstalled }

# Start Menu shortcut (per-user, no admin required)
$startMenuDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\LiquidPlayer'
New-Item -ItemType Directory -Force -Path $startMenuDir | Out-Null
$wsh = New-Object -ComObject WScript.Shell
$sc = $wsh.CreateShortcut((Join-Path $startMenuDir 'LiquidPlayer.lnk'))
$sc.TargetPath = $exeInstalled
$sc.WorkingDirectory = $installDir
$sc.IconLocation = "$icoInstalled,0"
$sc.Description = 'LiquidPlayer 液态玻璃音视频播放器'
$sc.Save()

# HKCU File Associations (ProgId + OpenWithProgids + Capabilities + RegisteredApplications; never forge Win11 UserChoice hash)
$progId = 'LiquidPlayer.Media'
$classesBase = 'HKCU:\Software\Classes'
$progKey = Join-Path $classesBase $progId
New-Item -Path $progKey -Force | Out-Null
Set-ItemProperty -Path $progKey -Name '(Default)' -Value 'LiquidPlayer 媒体文件'
New-Item -Path (Join-Path $progKey 'DefaultIcon') -Force | Out-Null
Set-ItemProperty -Path (Join-Path $progKey 'DefaultIcon') -Name '(Default)' -Value "`"$icoInstalled`",0"
New-Item -Path (Join-Path $progKey 'shell\open\command') -Force | Out-Null
Set-ItemProperty -Path (Join-Path $progKey 'shell\open\command') -Name '(Default)' -Value "`"$exeInstalled`" `"%1`""
New-Item -Path (Join-Path $progKey 'Application') -Force | Out-Null
Set-ItemProperty -Path (Join-Path $progKey 'Application') -Name 'ApplicationName' -Value 'LiquidPlayer'
Set-ItemProperty -Path (Join-Path $progKey 'Application') -Name 'ApplicationDescription' -Value '纯 Rust 打造的液态玻璃全能音视频播放器'
Set-ItemProperty -Path (Join-Path $progKey 'Application') -Name 'ApplicationIcon' -Value "`"$icoInstalled`",0"

$appExeKey = Join-Path $classesBase 'Applications\liquid-player.exe'
New-Item -Path (Join-Path $appExeKey 'shell\open\command') -Force | Out-Null
Set-ItemProperty -Path $appExeKey -Name 'FriendlyAppName' -Value 'LiquidPlayer'
Set-ItemProperty -Path (Join-Path $appExeKey 'shell\open\command') -Name '(Default)' -Value "`"$exeInstalled`" `"%1`""

$capKey = 'HKCU:\Software\LiquidSuite\LiquidPlayer\Capabilities'
$assocKey = Join-Path $capKey 'FileAssociations'
New-Item -Path $assocKey -Force | Out-Null
Set-ItemProperty -Path $capKey -Name 'ApplicationName' -Value 'LiquidPlayer'
Set-ItemProperty -Path $capKey -Name 'ApplicationDescription' -Value '纯 Rust 打造的液态玻璃全能音视频播放器（支持 4K/8K 视频与常见/无损音频）'

$regApps = 'HKCU:\Software\RegisteredApplications'
New-Item -Path $regApps -Force | Out-Null
Set-ItemProperty -Path $regApps -Name 'LiquidPlayer' -Value 'Software\LiquidSuite\LiquidPlayer\Capabilities'

$extensions = @(
    '.mp4', '.mkv', '.avi', '.mov', '.wmv', '.flv', '.webm', '.m4v', '.ts', '.m2ts', '.rmvb', '.3gp', '.mpeg', '.mpg', '.ogv', '.asf',
    '.mp3', '.flac', '.wav', '.aac', '.ogg', '.oga', '.m4a', '.opus', '.wma', '.aiff', '.alac', '.mka', '.ape', '.dsf', '.dff'
)

foreach ($ext in $extensions) {
    $owp = Join-Path $classesBase "$ext\OpenWithProgids"
    New-Item -Path $owp -Force | Out-Null
    New-ItemProperty -Path $owp -Name $progId -PropertyType String -Value '' -Force | Out-Null
    Set-ItemProperty -Path $assocKey -Name $ext -Value $progId
}

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ShellRefresh {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);
}
"@
[ShellRefresh]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)

Write-Host "已免管理员安装至: $installDir"
Write-Host "已登记 $($extensions.Count) 种音视频扩展名（OpenWithProgids + Capabilities + RegisteredApplications）"

if ($OpenDefaultApps) {
    Start-Process 'ms-settings:defaultapps'
}
