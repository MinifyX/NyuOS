# cr.sh SEKUNDEN [ARGUMENTE]: Chrome in der VM starten
python -X utf8 -c 'import sys; sys.path.insert(0,"."); import run; run.build()' > build/bau.txt 2>&1 || { grep -A12 '^error' build/bau.txt | head -50; exit 1; }
w=$1; shift; rm -f build/c1.png build/c2.png
timeout $((w+90)) bash $TMP/vm.sh probe python -X utf8 probe.py --unsichtbar --netz "C:\\Programme\\chrome\\chrome.exe --enable-logging=stderr --v=0 $*" +$((w/2)) @build/c1.png +$((w/2)) @build/c2.png > build/cr.aus 2>&1; echo "rc $?"
sed -n '/ZEILE C:.*chrome.exe/,$p' build/probe/log.txt > build/c.txt; wc -l build/c.txt
