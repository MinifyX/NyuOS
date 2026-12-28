@echo off
cd .
sort < gibtsnicht 2> nul
echo a %errorlevel%
sort < gibtsnicht 2> nul || echo b oder %errorlevel%
echo c %errorlevel%
cmd /c exit 5
echo x > Z:\a\b 2> nul
echo d %errorlevel%
echo x > Z:\a\b && echo ja
echo e %errorlevel%
(echo x) < gibtsnicht || echo f %errorlevel%
echo g %errorlevel%
if 1==1 (echo h) < gibtsnicht
echo h %errorlevel%
echo x > gibtsnicht\x
echo i %errorlevel%
