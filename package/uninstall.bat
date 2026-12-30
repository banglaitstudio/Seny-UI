@echo off
setlocal EnableExtensions DisableDelayedExpansion
title Remove Seny UI
set "DEST=%LOCALAPPDATA%\Programs\Seny UI"
set "DATA=%APPDATA%\Seny UI"
set Q="%DEST%"

echo.
echo   Remove Seny UI
echo.
if /i "%~1"=="/quiet" goto :go

set "A="
set /p "A=  Remove Seny UI and bring the Windows taskbar back? Y or N [N]: "
if /i "%A%"=="y" goto :ask
if /i "%A%"=="yes" goto :ask
echo   Nothing was changed.
echo.
pause
exit /b 0

:ask
set "WIPE=0"
set "A="
set /p "A=  Also delete your settings and the skins and wallpapers you added? Y or N [N]: "
if /i "%A%"=="y" set "WIPE=1"
if /i "%A%"=="yes" set "WIPE=1"
echo.

:go
if exist "%DEST%\Seny.exe" (
  echo   Closing Seny UI...
  start "" /wait "%DEST%\Seny.exe" --quit
  start "" /wait "%DEST%\Seny.exe" --uninstall
  ping -n 3 127.0.0.1 >nul
)
if "%WIPE%"=="1" if exist "%DATA%" rmdir /s /q "%DATA%"
cd /d "%TEMP%"
echo   Seny UI has been removed.
if not "%WIPE%"=="1" echo   Your settings are still in %DATA%
echo.
if /i not "%~1"=="/quiet" pause
rem One line on purpose: this file may be inside the folder it deletes.
rem If this window still holds the empty folder, a second one removes it.
(if exist "%DEST%\Seny.exe" rmdir /s /q "%DEST%") & (if exist "%DEST%" start "" /min cmd /v:on /c ping -n 4 127.0.0.1 ^>nul ^& rmdir !Q!) & exit /b 0
