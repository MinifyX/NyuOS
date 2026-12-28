@echo off
set a=1
set "b=x y" rest
set c="x y"
echo [%a%][%b%][%c%]
set d= leer 
echo [%d%]
set nyu_1=q
set nyu_2=r
set nyu_
set nyu_3 2>nul
echo %errorlevel%
set nyu_1=
echo [%nyu_1%]
set nyu_fehlt=
echo %errorlevel%
setlocal enabledelayedexpansion
set v=1
for %%i in (1 2 3) do (
  set /a v+=%%i
  echo %v% !v!
)
set t=a^&b
echo !t!
echo !t:~0,1! !fehlt! ^^! hallo^^!
echo ohne ^^ mit
set n=2
set arr_2=zwei
echo !arr_%n%!
endlocal
echo [%v%]
setlocal
cd ..
set x=neu
endlocal
echo %x%
if exist .\variablen.bat (echo da) else echo weg
set p1=C:\a;C:\b
echo %p1:;= und %
echo %p1:C:=D:%
set k=abc
call echo %%k:~1%% %%k%%
set name=k
call echo %%%name%%%
set /p e=Frage: 
echo.
echo [%e%]
echo [%e%]
if not defined random echo kein zufall
echo %cmdextversion% %comspec:~-3%
echo x%x
echo a%%b
echo %x:~1%%x:~0,1%
echo %fehlt:~1% %fehlt:a=b%
