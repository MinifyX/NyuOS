# oft.sh KOPIE MAL TEST…: wiederholt Tests, hebt Protokolle von Fehlschlägen auf
cd $TMP/claude/s/626573892306/scratchpad/zweige/$1/os; n=$2; shift 2; bash $TMP/ich/vortest.sh > /dev/null 2>&1
for i in $(seq $n); do bash $TMP/vm.sh test python -X utf8 run.py --test "$@" > build/oft.aus 2>&1; tail -1 build/oft.aus
for t in "$@"; do grep -q "^OK *$t " build/oft.aus || cp build/test/$t/serial.log build/oft-$i-$t.log; done; done
