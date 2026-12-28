bash $TMP/ich/vorbau.sh > build/vorbau.txt 2>&1; grep -a -A14 '^error\|^warning' build/bau.txt | head -50
for t in i686 x86_64; do cargo build -q --release -p pruefung --target $t-pc-windows-msvc --target-dir target/t 2>&1 | head -30; done
