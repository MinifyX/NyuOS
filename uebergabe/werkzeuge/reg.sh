bash $TMP/ich/vortest.sh > build/vt.txt 2>&1; grep -h -A9 '^error\|^warning' build/vt.txt | head -60
grep -q '^error' build/vt.txt && exit 1
bash $TMP/vm.sh test python run.py --test $* > build/t1.txt 2>&1; grep -a 'Tests bestanden\|^OK\|^FEHLER' build/t1.txt | cut -c1-100; for t in $(grep -a ^FEHLER build/t1.txt | awk '{print $2}'); do echo "== $t"; grep -a -B1 'statt: ' build/test/$t/serial.log | cut -c1-260 | head -150; grep -a 'KERNEL\|panicked' -A2 build/test/$t/serial.log | cut -c1-300; done
