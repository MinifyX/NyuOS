# crl2.sh SEKUNDEN [ARGUMENTE]: wie crl.sh, erlaubt das Netz und holt Chrome nach vorn
python -X utf8 -c 'import sys; sys.path.insert(0,"."); import run; run.build()' > build/bau.txt 2>&1 || { grep -A12 '^error' build/bau.txt | head -50; exit 1; }
w=$1; shift; rm -f build/c1.png build/c2.png
bash $TMP/vm.sh probe timeout $((w+90)) python -X utf8 probe.py --unsichtbar --netz "C:\\Programme\\c.cmd $*" +$((w/3)) '!1076,699' +2 '!663,763' +$((w/3)) '!1076,699' +1 @build/c1.png +$((w/3)) @build/c2.png > build/cr.aus 2>&1; echo "rc $?"
cp build/probe/log.txt build/chrome.log
