@echo off
cd fehlt 2>nul
call :a
echo a %errorlevel%
cd fehlt 2>nul
call :b
echo b %errorlevel%
cd fehlt 2>nul
call :c
echo c %errorlevel%
2>nul (cd fehlt & echo x) & echo y
echo d %errorlevel%
>a.txt (echo 1& echo 2)
echo e %errorlevel%
<a.txt (set /p a= & set /p b=)
echo f %errorlevel%
for /f "tokens=1,2 delims=." %%a in ("%~nx0") do echo %%a %%b
echo g %errorlevel%
setlocal
endlocal & set aus=%liste%
echo h %errorlevel%
set aus=
echo i %errorlevel%
set aus=
echo j %errorlevel%
goto :eof
:a
exit /b
:b
exit /b 
:c
exit /b %fehlt%
