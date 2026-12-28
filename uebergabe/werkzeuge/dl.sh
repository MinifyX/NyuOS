bash $TMP/ich/vortest.sh; grep -q '^error' build/bau.txt && exit 1
bash $TMP/vm.sh test python -X utf8 run.py --test "$@" > build/lauf.txt 2>&1; tail -c 2500 build/lauf.txt; for t in "$@"; do echo "== $t"; grep -a 'Klasse im Dienst' build/test/$t/serial.log; grep -a -A3 'statt:\|panicked\|Panik\|PANIK' build/test/$t/serial.log | cut -c1-260 | head -20; done
