@echo off
chcp 65001 >nul
cd /d "%~dp0"
if not exist "target\release\libmpv-2.dll" (
    if exist "vendor\mpv\libmpv-2.dll" (
        copy /y "vendor\mpv\libmpv-2.dll" "target\release\libmpv-2.dll" >nul
    )
)
if exist "target\release\liquid-player.exe" (
    start "" "target\release\liquid-player.exe" %*
) else (
    echo 找不到 target\release\liquid-player.exe，请先执行 cargo build --release
    pause
)
