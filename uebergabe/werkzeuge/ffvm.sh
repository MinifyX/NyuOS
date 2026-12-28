# ffvm.sh SCHRITTE…: Firefox-Kern in der VM (Kopie ssh), zeigt das Protokoll nach der Begruessung
cd $TMP/claude/s/626573892306/scratchpad/zweige/ssh/os; export PROBE_PORT=45471
timeout ${ZEIT:-110} python -X utf8 $TMP/ich/fx.py --unsichtbar "$@" > $TMP/ich/fx.txt 2>&1; echo "rc $?"
grep -a -A8 '^error' $TMP/ich/fx.txt | head -30
sed -n '/hilfe zeigt/,$p' build/probe/log.txt | tail -${N:-60} | cut -c1-250
