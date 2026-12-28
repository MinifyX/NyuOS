@echo off
echo eins| find "eins"
(echo a & echo b & echo c) | find /v "b"
echo x | find "y" && echo gefunden || echo nicht
echo %errorlevel%
echo eins | find "eins" | find /c "e"
type pfeife.bat | find /c "e" > z.txt
type z.txt
for %%a in (q) do echo %%a| find "q"
dir /b | find "z.txt"
if 1==1 (echo k| find "k")
echo in> ein.txt
find "i" < ein.txt
set /p v=<ein.txt
echo [%v%]
(
set /p l1=
set /p l2=
) < pfeife.bat
echo %l1%
(echo aus & echo fehler>&2) >beide.txt 2>&1
type beide.txt
echo nur>&2
(echo 1
echo 2)>zwei.txt
type zwei.txt
echo a & (echo b | find "b") & echo c
