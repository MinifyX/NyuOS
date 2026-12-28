@echo off
if "%~1"=="" (
call args.bat "C:\Ein Ordner\datei.name.txt" b,c;d=e /f
call args a.b
call "args.bat" x
exit /b 3
)
echo [%0] [%1] [%2] [%3] [%4] [%5] [%6] *[%*]
echo f=%~f1 d=%~d1 p=%~p1 n=%~n1 x=%~x1 nx=%~nx1 dp=%~dp1 0=%~nx0 z=%~z0
echo d0=%~d0 1=%~1
