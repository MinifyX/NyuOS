@echo off
if a==A (echo 1) else echo 2
if /i a==A (echo 3) else echo 4
if not a==b echo 5
if 010 equ 8 echo 6
if 10 gtr 9 echo 7
if "10" gtr "9" (echo 8) else echo 9
if abc lss abd echo 10
if b lss A (echo 11) else echo 12
if B gtr a (echo 13) else echo 14
if exist wenn.bat echo 15
if exist "wenn.bat" echo 16
if exist w*.bat echo 17
if not exist fehlt echo 18
if exist . echo 19
if exist .\nul echo 20
if defined x (echo 21) else echo 22
if defined fehlt (echo 23) else echo 24
if errorlevel 0 echo 25
if errorlevel 1 echo 26
%comspec% /c exit 5
if errorlevel 5 echo 27
if errorlevel 6 echo 28
if %errorlevel%==5 echo 29
if not errorlevel 6 echo 30
if cmdextversion 1 echo 31
if "a b"=="a b" echo 32
if 0x10 equ 16 echo 33
if -1 lss 0 echo 34
if 1==1 if 2==3 (echo 35) else echo 36
if 1==1 (
  echo 37
) else (
  echo 38
)
if 1==2 (
  echo 39
) else if 1==1 (
  echo 40
) else (
  echo 41
)
if ""=="" echo 42
if a == a echo 43
if 1==1 echo a & echo b
if 1==2 echo c & echo d
