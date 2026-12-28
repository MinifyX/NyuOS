# fernlauf.sh TEST…: ole32 und pruefung bauen, dann die Tests
for t in x86_64 i686; do for p in ole32 pruefung; do cargo build --release -p $p --target $t-pc-windows-msvc --target-dir target/$([ $p = ole32 ] && echo n || echo t) 2>&1 | grep -A9 '^error\|^warning' | head -40; done; done
bash $TMP/vm.sh test python -X utf8 run.py --test "$@" 2>&1 | tail -4
for t in "$@"; do echo "== $t"; grep -an -A30 'Unbekannt\|Server, den\|erhalten' build/test/$t/serial.log | head -${ZEILEN:-40}; done
