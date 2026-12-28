# Firefox starten und zeigen, was fehlt. Erst bauen, damit die Zeitgrenze nur für die VM gilt
python -X utf8 -c 'import sys; sys.path.insert(0,"."); import run; run.build()' > $TMP/ich/bau.txt 2>&1 || { grep -A12 '^error' $TMP/ich/bau.txt | cut -c1-300 | head -50; exit 1; }
rm -f build/f1.png
N=1 ZEIT=${ZEIT:-75} bash $TMP/vm.sh probe bash $TMP/ich/ffvm.sh 'C:\Programme\l.cmd' +${WARTE:-70} '!1035,72' +4 @build/f1.png '!300,265' +1 '=Moin NyuOS' +4 @build/f2.png > build/ffx.aus 2>&1
grep -a 'SPUR 64' build/probe/log.txt | sed -n '/dwrite.dll/,$p' | cut -c1-500 | head -60
grep -ao '"MozCrashReason[^,]*' build/probe/log.txt
