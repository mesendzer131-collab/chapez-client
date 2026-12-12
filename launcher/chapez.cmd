@echo off
setlocal
:menu
cls
echo =============================
echo       CHAPEZ VISUALS
echo =============================
echo [1] Start at the main menu
echo [2] Start with a different offline nickname
echo [3] Start a test world as timur
echo [Q] Quit
echo.
set /p "ACTION=Choose: "
if /i "%ACTION%"=="1" goto mainmenu
if /i "%ACTION%"=="2" goto nick
if /i "%ACTION%"=="3" goto testworld
if /i "%ACTION%"=="Q" exit /b 0
goto menu

:mainmenu
python C:\altbuild\start_timur_offline.py --name timur
if errorlevel 1 pause
goto menu

:nick
set "HORIZON_PLAYER_NAME=timur"
set /p "HORIZON_PLAYER_NAME=Offline nickname (1-16 letters, digits or _): "
if not defined HORIZON_PLAYER_NAME goto menu
python C:\altbuild\start_timur_offline.py
if errorlevel 1 pause
goto menu

:testworld
python C:\altbuild\start_timur_offline.py --name timur --world ChapezVisualsTest
if errorlevel 1 pause
goto menu
