@echo off
setlocal
set "HORIZON_PLAYER_NAME=timur"
set /p "HORIZON_PLAYER_NAME=Offline nickname (1-16 English letters, digits or _): "
if not defined HORIZON_PLAYER_NAME (
    echo Nickname cannot be empty.
    pause
    exit /b 1
)
python C:\altbuild\start_timur_offline.py
if errorlevel 1 pause
