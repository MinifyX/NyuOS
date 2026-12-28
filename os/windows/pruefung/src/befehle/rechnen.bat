@echo off
setlocal enabledelayedexpansion
for %%e in ("1+2*3" "(1+2)*3" "7/2" "-7/2" "7%%3" "-7%%3" "1<<4" "-16>>2" "5&3" "5|3" "5^3" "~5" "^!5" "^!0" "0x1F" "017" "- - 5" "1,2,3" "2+-3" "10-3-2" "1<<33" "2147483647+1" "x" "fehlt+1") do (
  set /a r=%%~e
  echo %%~e = !r! !errorlevel!
)
set a=5
set /a a*=2, b=a+1
echo %a% %b%
set /a c=d=3
echo %c% %d%
set /a 5+5
echo.
set /a a=%a%*2
set /a a-=1
set /a a^<^<=2
echo %a%
set /a 1/0 2>nul
echo %errorlevel%
set /a 08 2>nul
echo %errorlevel%
set /a 5+ 2>nul
echo %errorlevel%
set /a (5 2>nul
echo %errorlevel%
set /a 99999999999 2>nul
echo %errorlevel%
set /a e="3 + 4"
echo %e%
set "z=12abc"
set /a y=z
echo y=%y%
