@echo off
set wo=1
cd fehlt 2>nul
setlocal
echo a %errorlevel%
cd fehlt 2>nul
endlocal
echo b %errorlevel%
cd fehlt 2>nul
endlocal
echo c %errorlevel%
cd fehlt 2>nul
set neu=5
echo d %errorlevel%
cd fehlt 2>nul
set neu=
echo e %errorlevel%
set neu=
echo f %errorlevel%
call :x
echo g %errorlevel%
cd fehlt 2>nul
setlocal disabledelayedexpansion
echo h %errorlevel%
goto :eof
:x
setlocal
cd fehlt 2>nul
