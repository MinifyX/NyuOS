bash $TMP/ich/oft.sh kerne 8 windows windows-32 windows-kerne
cd $TMP/claude/s/626573892306/scratchpad/zweige/kerne/os
grep -a -h 'STREAMS' build/test/windows*/serial.log
for f in build/oft-*.log; do [ -f "$f" ] && { echo "== $f"; tail -n 6 "$f" | cut -c1-200; }; done; true
