@echo off
(echo a&echo b)|find /v "x"
(echo a&(echo b&echo c))|find /v "x"
(if 1==1 echo ja)|find /v "x"
if 1==1 (echo ja) else echo nein|find /v "x"
for %%a in (1 2) do @(echo %%a)|find /v "x"
(for %%a in (1 2) do @echo %%a)|find /v "x"
echo "a|b"|find /v "x"
echo a^^^&b|find /v "x"
echo a^|b>q.txt|find /v "x"
type q.txt
set v=a b
echo %v%|find /v "x"
rem & echo 1
rem& echo 2
rem.& echo 3
rem a|echo 4
rem|echo 5
rem ^
echo 6
echo 7 & rem x & echo 8
call :s && echo 9 || echo 10
call :t && echo 11 || echo 12
call :u && echo 13 || echo 14
echo l %errorlevel%
%comspec% /c zusatz2.bat
call fehlt.bat 2>nul
echo m %errorlevel%
call fehlt 2>nul
echo n %errorlevel%
fehlt 2>nul
echo o %errorlevel%
goto :eof
:s
exit /b 0
:t
exit /b 3
:u
find "x" zusatz.bat >nul
cd fehlt 2>nul
