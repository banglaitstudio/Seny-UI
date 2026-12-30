@echo off
setlocal EnableExtensions DisableDelayedExpansion
title Seny UI setup
set "SRC=%~dp0app"
set "DEST=%LOCALAPPDATA%\Programs\Seny UI"

echo.
echo   Seny UI setup
echo   Wallpaper, widgets and a taskbar for Windows
echo.

if not exist "%SRC%\Seny.exe" (
  echo   Seny.exe is missing next to this file.
  echo   Extract the whole zip first, then run install.bat from the extracted folder.
  goto :fail
)
if /i "%PROCESSOR_ARCHITECTURE%"=="x86" if not defined PROCESSOR_ARCHITEW6432 (
  echo   Seny UI needs 64-bit Windows 10 or 11.
  goto :fail
)

rem Anything left empty keeps what is already set.
set "SENY_STARTUP="
set "SENY_DESKTOP="
set "SENY_BAR="
set "SENY_H24="
set "SENY_CITY="
if /i "%~1"=="/quiet" goto :copy

if not exist "%APPDATA%\Seny UI\config.toml" goto :ask
set "A="
set /p "A=  Seny UI was set up before. Keep your settings? Y or N [Y]: "
echo.
if /i "%A%"=="n" goto :ask
if /i "%A%"=="no" goto :ask
goto :copy

:ask
set "SENY_STARTUP=1"
set "SENY_DESKTOP=1"
set "SENY_BAR=seny"
set "SENY_H24=0"
echo   A few questions. Press Enter to take the answer in brackets.
echo   All of this can be changed later in the settings.
echo.

set "A="
set /p "A=  1. Start Seny UI when Windows starts? Y or N [Y]: "
if /i "%A%"=="n" set "SENY_STARTUP=0"
if /i "%A%"=="no" set "SENY_STARTUP=0"

set "A="
set /p "A=  2. Put a shortcut on the desktop? Y or N [Y]: "
if /i "%A%"=="n" set "SENY_DESKTOP=0"
if /i "%A%"=="no" set "SENY_DESKTOP=0"

echo   3. Which taskbar do you want?
echo        1  Seny bar, rounded and see-through
echo        2  Mini bar, a small pill that is only as wide as its icons
echo        3  Invisible bar, the icons stand on the wallpaper
echo        4  Bubbles, every icon floats in its own bubble
echo        5  Bubbles on hover, hidden until you point at the screen edge
echo        6  Keep the Windows taskbar, use Seny for wallpaper and widgets
set "A="
set /p "A=     1 to 6 [1]: "
if "%A%"=="2" set "SENY_BAR=mini"
if "%A%"=="3" set "SENY_BAR=invisible"
if "%A%"=="4" set "SENY_BAR=bubbles"
if "%A%"=="5" set "SENY_BAR=hover"
if "%A%"=="6" set "SENY_BAR=windows"

set "A="
set /p "A=  4. Use a 24-hour clock? Y or N [N]: "
if /i "%A%"=="y" set "SENY_H24=1"
if /i "%A%"=="yes" set "SENY_H24=1"

set /p "SENY_CITY=  5. City for the weather widget, or Enter to skip: "
echo.

:copy
if exist "%DEST%\Seny.exe" (
  echo   Closing the version that is installed now...
  start "" /wait "%DEST%\Seny.exe" --quit
  ping -n 3 127.0.0.1 >nul
  rmdir /s /q "%DEST%" 2>nul
)
echo   Copying files...
if not exist "%DEST%" mkdir "%DEST%"
xcopy "%SRC%" "%DEST%" /E /I /Y /Q /H >nul
if errorlevel 1 (
  echo   Some files could not be copied to
  echo   %DEST%
  echo   Close Seny UI if it is running and try again.
  goto :fail
)
copy /y "%~dp0uninstall.bat" "%DEST%\uninstall.bat" >nul

echo   Setting things up...
start "" /wait "%DEST%\Seny.exe" --install
start "" "%DEST%\Seny.exe"

echo.
echo   Done. Seny UI is starting.
echo   The star on the taskbar opens the settings, and so does Ctrl+Alt+S.
echo.
if /i not "%~1"=="/quiet" pause
exit /b 0

:fail
echo.
if /i not "%~1"=="/quiet" pause
exit /b 1
