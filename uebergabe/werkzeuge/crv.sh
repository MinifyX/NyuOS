# crv.sh SEKUNDEN NAME ARGUMENTE…: Chrome-Probe ohne Bau, Ergebnis build/v-NAME.{png,log}
w=$1; n=$2; shift 2
bash $TMP/vm.sh probe timeout $((w+90)) python -X utf8 probe.py --unsichtbar --netz "C:\\Programme\\c.cmd $*" +$((w/2)) '!1076,699' +2 '!663,763' +$((w/2)) @build/v-$n.png > build/v-$n.aus 2>&1; echo "$n rc $?"
cp build/probe/log.txt build/v-$n.log
