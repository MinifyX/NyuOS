@echo off
for %%a in (a b,c;d "e f") do echo [%%a] [%%~a]
for /l %%i in (1,2,7) do echo %%i
for /l %%i in (3,-1,1) do echo %%i
for /l %%i in (5,1,1) do echo %%i
echo ein zwei drei vier> d.txt
echo ;kommentar>> d.txt
echo.>> d.txt
echo    vorn leer>> d.txt
echo eins>> d.txt
for /f %%a in (d.txt) do echo [%%a]
for /f "tokens=2" %%a in (d.txt) do echo [%%a]
for /f "tokens=2,4" %%a in (d.txt) do echo [%%a][%%b]
for /f "tokens=1,2*" %%a in (d.txt) do echo [%%a][%%b][%%c]
for /f "tokens=1-3" %%a in (d.txt) do echo [%%a][%%b][%%c]
for /f "tokens=3,1" %%a in (d.txt) do echo [%%a][%%b]
for /f "tokens=*" %%a in (d.txt) do echo [%%a]
for /f "delims=" %%a in (d.txt) do echo [%%a]
for /f "skip=1 delims= " %%a in (d.txt) do echo [%%a]
for /f "eol=e" %%a in (d.txt) do echo [%%a]
for /f "eol=v tokens=*" %%a in (d.txt) do echo [%%a]
for /f "tokens=1,2 delims=,=" %%a in ("x=y,z") do echo [%%a][%%b]
for /f %%a in ('echo befehl') do echo [%%a]
for /f "usebackq tokens=2" %%a in (`echo zwei teile`) do echo [%%a]
for /f "usebackq" %%a in ('text hier') do echo [%%a]
for /f "usebackq" %%a in ("d.txt") do echo [%%a]
for /f "tokens=1* delims=:" %%a in ("a::b:c") do echo [%%a][%%b]
for /f "tokens=1,*delims=:" %%a in ("a::b:c") do echo [%%a][%%b]
for /f "tokens=2 delims==" %%a in ('set lang') do echo [%%a]
for /f "delims=" %%a in ('echo a ^| find "a"') do echo [%%a]
for /f "delims=" %%a in ('type d.txt ^& echo ende') do echo [%%a]
md u\v & md w
echo zz>u\eins.txt
echo zz>u\zwei.dat
echo zz>u\v\drei.txt
for %%f in (u\*.txt *.dat d*.txt nix.txt nix*.txt) do echo %%f %%~nxf %%~zf
for /d %%f in (u\* w*) do echo %%f
for /r %%f in (*.txt) do echo %%~nxf
for /r u %%f in (*.txt) do echo %%~pnxf
for /r u %%f in (.) do echo %%~nf
for %%a in (1 2) do for %%b in (x y) do echo %%a%%b
for %%a in (1 2 3) do if %%a==2 (echo zwei) else (echo nicht)
for %%A in (x) do echo %%A %%a
for %%a in (1 2 3) do (
  if %%a==2 goto raus
  echo %%a
)
:raus
echo raus
for %%a in () do echo leer
for %%a in (
 mehr
 zeilen
) do echo %%a
