@echo off
rem Mehr, als in eine Leitung passt: 200 Zeilen je rund 200 Bytes
set z=0123456789 0123456789 0123456789 0123456789 0123456789 0123456789 0123456789 0123456789 0123456789
(for /l %%i in (1,1,200) do @echo %z% %z%)> lang.txt
echo Schluss>> lang.txt
echo eins zwei| find "ns zw" > nul
echo gefunden %errorlevel%
echo eins zwei| find "drei" > nul
echo gefunden %errorlevel%
echo EINS| find "eins"
echo gefunden %errorlevel%
echo EINS| find /i "eins"
type lang.txt | find /c "0123"
type lang.txt | find "Schluss" | find "Schluss"
type lang.txt | find "0123" | find /v "0123"
echo gefunden %errorlevel%
type lang.txt | find /c "0123" | find "200"
find /c "0123" < lang.txt
type lang.txt | find "0123" | find /v "ENDE" > viel.txt
find /c "0123" < viel.txt
echo alt und lang> aus.txt
echo eins> aus.txt
echo zwei>>aus.txt
find "i" < aus.txt > treffer.txt
find /c "0123" < lang.txt >> treffer.txt
find /c "0123" >> "treffer.txt" < lang.txt
type treffer.txt
find "x" < nul > nul
echo gefunden %errorlevel%
type gibtsnicht 2> nul | find "x"
echo gefunden %errorlevel%
echo gut 2> ohne.txt > ausgabe.txt
type ausgabe.txt
for %%i in (ohne.txt) do echo %%~zi
type gibtsnicht > leer.txt 2> fehler.txt
for %%i in (leer.txt) do echo %%~zi
for %%i in (fehler.txt) do if %%~zi gtr 0 echo Fehler steht da
type gibtsnicht 2>&1 | find /c /v ""
find "x" < gibtsnicht > y 2> nul
echo %errorlevel%
if not exist y echo kein y
type aus.txt
rem Liest nicht, was davor kommt. Das darf nicht haengen.
type lang.txt | echo fertig
