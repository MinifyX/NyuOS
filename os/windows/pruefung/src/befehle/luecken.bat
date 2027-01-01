@echo off
echo [a 2> e.txt > b.txt
type b.txt
echo [a 2>e.txt>b.txt
type b.txt
echo [a 2>e.txt   >b.txt
type b.txt
echo [a 2>e.txt   >b.txt   d]
type b.txt
echo [a 2>e.txt x  >b.txt   d]
type b.txt
echo [a  2>e.txt  2>f.txt  >b.txt
type b.txt
echo [a 2> e.txt 
echo [a 2> e.txt   
echo [a 2> e.txt   & echo x
chcp 65001 >nul
echo Codepage %errorlevel%
