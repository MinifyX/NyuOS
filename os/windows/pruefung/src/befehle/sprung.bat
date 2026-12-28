@echo off
goto :weiter
echo nie
:weiter
call :teil eins "zwei drei" vier
echo zurueck %errorlevel%
call :teil2
echo e %errorlevel%
call :fehlt
echo f %errorlevel%
set n=0
:schleife
set /a n+=1
if %n% lss 3 goto schleife
echo n=%n%
goto ende mehr
echo nie
:ende rest
echo da
call :eof
exit /b 7
:teil
echo 0=%0 1=%1 2=%2 2o=%~2 alle=%*
shift
echo nach: 0=%0 1=%1 alle=%*
shift /1
echo dann: 0=%0 1=%1 2=%2 3=%3.
goto :eof
:teil2
exit /b 42
