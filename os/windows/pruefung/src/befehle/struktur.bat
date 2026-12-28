@echo off
(echo a) & (echo b)
(echo a & echo b)>nul
(
echo c
(echo d)
) & echo e
echo a && echo b || echo c
%comspec% /c exit 1 && echo ja || echo nein
%comspec% /c exit 1 || echo x && echo y
echo a& echo b&echo c
(%comspec% /c exit 1 & echo x) && echo ok
if 1==1 (echo a) else (echo b) & echo c
rem a & echo b
rem | echo c
:: bemerkung & echo d
echo a ( b
(echo a ^) b)
@(echo still)
@if 1==1 echo leise
echo "offen & echo b
  echo eingerueckt
 , ;echo komma
call echo gerufen & echo danach
for %%i in (1 2) do echo %%i & echo -
(echo eins
echo zwei
) | find "z"
) klammer zu viel
echo nach klammer
if exist struktur.bat (
rem in block
echo block
)
if 1==1 (
:label im block
echo l
)
echo ende
