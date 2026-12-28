# domlauf.sh TEST…: msxml3, ole32 und pruefung bauen, dann die Tests, Abweichungen zeigen
for t in x86_64 i686; do cargo build --release -p msxml3 -p ole32 -p ntdll --target $t-pc-windows-msvc --target-dir target/n 2>&1 | grep -A9 '^error\|^warning' | head -60
cargo build --release -p pruefung --target $t-pc-windows-msvc --target-dir target/t 2>&1 | grep -A9 '^error\|^warning' | head -40; done
[ "$1" ] || exit
bash $TMP/vm.sh test python -X utf8 run.py --test "$@" 2>&1 | tail -4
for t in "$@"; do echo "== $t"; grep -an -B1 '  statt: \|Zeilen anders\|abgest' build/test/$t/serial.log | cut -c1-420 | head -${ZEILEN:-60}; done
