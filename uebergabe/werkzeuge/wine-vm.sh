# vm.sh SEK DLL WARTEN [DLL WARTEN …]: Wines Tests in der VM, Ergebnis build/wine-DLL….txt. Im os-Ordner starten.
S=$1; shift; A=(); N=; while [ $# -gt 0 ]; do A+=("\\Programme\\wine\\reihe.exe $1 $S 3" "+$2"); N=$N-$1; shift 2; done
bash $TMP/vm.sh probe python -X utf8 $TMP/ich/probe.py --unsichtbar "${A[@]}" > build/wine$N.aus 2>&1; cp build/probe/log.txt build/wine$N.log; tr -d '\r' < build/wine$N.log | grep -a 'WINE\|^   ' > build/wine$N.txt; date +%T; grep -a SUMME build/wine$N.txt
