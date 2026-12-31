@echo off
set k=HKEY_CURRENT_USER\Software\NyuTest
(
echo Windows Registry Editor Version 5.00
echo.
echo ; Kommentar
echo [%k%]
echo "Text"="C:\\Ordner\\\"a b\"" ; dahinter
echo "Zahl"=dword:0000001f
echo @="oben"
echo "Lang"=hex:01,02,03,04,05,06,07,08,09,0a,0b,0c,0d,0e,0f,10,11,12,13,14,15,16,17,18,\
echo   19,1a,1b,1c,1d,1e,1f,20
echo "Weg"="x"
echo.
echo [%k%\Unten]
echo "Pfad"=hex^(2^):25,00,61,00,25,00,00,00
echo "Gross"=hex^(b^):01,00,00,00,00,00,00,00
echo "Leer"=hex:
echo.
echo [%k%\Rest\Tief]
) >a.reg
reg import a.reg >nul 2>&1 && echo eins
reg query %k% /v Text
reg export %k% b.reg /y >nul && echo zwei
type b.reg
(
echo REGEDIT4
echo.
echo [%k%]
echo "Weg"=-
echo "Zahl"=dword:2
echo [-%k%\Rest]
) >c.reg
reg import c.reg >nul 2>&1 && echo drei
reg query %k% /v Weg >nul 2>&1 || echo weg
reg query %k%\Rest >nul 2>&1 || echo weg
reg query %k% /v Zahl
echo n| reg export %k% b.reg >nul 2>&1
echo Ende %errorlevel%
reg export %k%\Fehlt d.reg >nul 2>&1 || echo fehlt
if exist d.reg echo zu viel
reg import fehlt.reg >nul 2>&1 || echo fehlt
reg delete %k% /f >nul
reg import b.reg >nul 2>&1 && echo vier
reg query %k%\Unten
reg delete %k% /f >nul
exit /b 0
