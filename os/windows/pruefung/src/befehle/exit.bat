@echo off
echo @exit /b 4 > z.bat
echo @exit 6 > w.bat
call z
echo %errorlevel%
%comspec% /c w
echo %errorlevel%
%comspec% /c "z & echo hier"
%comspec% /c "call z & echo hier"
%comspec% /v:on /c "set q=1& echo !q! %%q%%"
%comspec% /c ""%~dp0z.bat" a"
echo %errorlevel%
%comspec% /s /c "echo "a" b"
%comspec% /c echo "a" b
%comspec% /c "echo a"&echo b
%comspec% /q /c echo a^&echo b
z
echo nie
