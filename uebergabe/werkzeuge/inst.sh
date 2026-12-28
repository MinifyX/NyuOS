# inst.sh NAME WARTEN ARGUMENTE…: Installer mit Adminrechten in der VM, Bilder build/i-NAME-1/2.png
n=$1; w=$2; shift 2
python -X utf8 -c 'import sys; sys.path.insert(0,"."); import run; run.build()' > /dev/null 2>&1; rm -f build/i-$n-*.png
timeout $((w+120)) bash $TMP/vm.sh probe python -X utf8 probe.py --unsichtbar --netz "${WER-admin }C:\\Programme\\i.cmd ${ART:-rest} $n" +2 @build/i-$n-0.png $([ -z "${WER-x}" ] || echo "~tab +1 ~ret") +12 '!1076,699' +8 '!1076,699' +8 '!1076,699' +$((w/2)) @build/i-$n-1.png +$((w/2)) @build/i-$n-2.png > build/i-$n.txt 2>&1
echo "rc $?"; grep -a -A9 '^error\|Traceback' build/i-$n.txt | head -20
cp build/probe/log.txt build/i-$n.log; sed -n '/Eingabezeile\|hilfe zeigt/,$p' build/i-$n.log | tail -45 | cut -c1-300
