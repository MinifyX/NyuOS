@echo off
set k=HKCU\Software\NyuTest
reg add %k% /v Zahl /t REG_DWORD /d 0x1f /f >nul && echo eins
reg add %k% /v Text /d "a b" /f >nul && echo zwei
reg add %k%\Unten /ve /d oben /f >nul && echo drei
reg add %k% /v Liste /t REG_MULTI_SZ /d x\0y /f >nul && echo vier
reg add %k% /v Rest /t REG_BINARY /d 0aff /f >nul && echo sechs
reg query %k% /v Zahl
reg query %k%\Unten /ve
for /f "tokens=3*" %%a in ('reg query %k% /v Text') do echo [%%a %%b]
reg query %k% /v Liste | findstr REG_
reg query %k% /v Rest | findstr REG_
echo n| reg delete %k% >nul 2>&1
echo Ende %errorlevel%
reg delete %k% /v Zahl /f >nul
reg query %k% /v Zahl >nul 2>&1
echo Ende %errorlevel%
reg delete %k% /f >nul
reg query %k% >nul 2>&1
echo Ende %errorlevel%
reg add %k% /v Zahl /t REG_DWORD /d quatsch /f >nul 2>&1
echo Ende %errorlevel%
reg delete %k% /f >nul
tasklist /nh /fo csv /fi "imagename eq cmd.exe" | find /c "cmd.exe"
exit /b 5
