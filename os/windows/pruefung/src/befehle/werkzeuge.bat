@echo off
(echo Banane& echo apfel& echo Zebra 10& echo zebra 9& echo birne x& echo Apfel)> liste.txt
md quelle
echo eins> quelle\a.txt
md quelle\unten
echo zwei> quelle\unten\b.txt
sort liste.txt
sort /r /+2 < liste.txt
sort /unique liste.txt /o sortiert.txt
type sortiert.txt
findstr /i /n "zebra ^a" liste.txt
findstr /r "[0-9][0-9]*$" liste.txt
findstr /v /c:"e" liste.txt
findstr /s /m "e" *.txt
findstr nichts liste.txt
echo Ende %errorlevel%
type liste.txt | findstr /x "apfel"
find /c "e" liste.txt
type liste.txt | find /n "x"
xcopy quelle ziel /s /i
echo Ende %errorlevel%
xcopy liste.txt ziel\ /y /q
xcopy fehlt ziel 2>nul
echo Ende %errorlevel%
dir /s /b /on ziel
attrib +r ziel\a.txt
attrib ziel\a.txt
del ziel\a.txt 2>nul
if exist ziel\a.txt echo noch da
attrib -r ziel\*.* /s
attrib ziel\a.txt
where /r . *.txt
where liste.txt
where /q gibtsnicht || echo fehlt
more +4 liste.txt
for /f "tokens=1,2" %%a in ('findstr /b "Z" liste.txt') do echo %%b-%%a
taskkill /im gibtsnicht.exe >nul 2>&1
echo Ende %errorlevel%
rd /s /q ziel quelle
exit /b 3
