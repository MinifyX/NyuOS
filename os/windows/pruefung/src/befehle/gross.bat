@echo off
setlocal EnableExtensions EnableDelayedExpansion
set "liste="
for %%f in (c a b) do (
  if defined liste (set "liste=!liste!,%%f") else set "liste=%%f"
)
echo %liste%
set i=0
for /f "tokens=*" %%l in ('type gross.bat ^| find "f"') do (
  set /a i+=1
  if !i! leq 3 echo %%l
)
set s=Hallo Welt
set len=0
:len
if not "!s:~%len%,1!"=="" (set /a len+=1 & goto len)
echo %len%
for /l %%i in (0,1,3) do echo !s:~%%i,1!
set k=S
echo !s:l=L! !%k%:H=h!
call :fakt 5 erg
echo %erg%
set "pfad=%~dp0"
if "%pfad:~-1%"=="\" echo schraeg
if "%~1" neq "" shift & goto len
2>nul (cd fehlt & echo x) & echo y
>a.txt (echo 1& echo 2)
<a.txt (set /p a= & set /p b=)
echo !a!-!b!
for /f "tokens=1,2 delims=." %%a in ("%~nx0") do echo %%a %%b
for /f "tokens=1-26" %%a in ("a b c d") do echo %%a%%b%%c%%d%%e.
if exist "%~f0" (if not exist "%~f0x" (echo tief) else (echo falsch)) else echo falsch
endlocal & set aus=%liste%
echo %aus%
exit /b %len%
:fakt
if %1 leq 1 (set %2=1& exit /b)
setlocal
set /a n=%1-1
call :fakt %n% teil
set /a r=%1*%teil%
endlocal & set %2=%r%
exit /b
