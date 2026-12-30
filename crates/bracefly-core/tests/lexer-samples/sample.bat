@echo off
rem A comment
:: Another one
setlocal EnableDelayedExpansion
set "NAME=tide" & set /a COUNT=3+0x1F
if not exist "%~dp0out" mkdir "%~dp0out"
for /f "tokens=1,2 delims=," %%a in ('dir /b *.txt') do (
    echo %%a !COUNT! %NAME:~0,3% 100%% ^& more 2>nul
    if /i "%%a"=="x.txt" goto :end
)
call :draw %1 "%*"
exit /b 0

:draw
echo It's %1 > "%TEMP%\out file.txt"
find.exe /c "a" file1.txt || echo none
goto :eof
:end
