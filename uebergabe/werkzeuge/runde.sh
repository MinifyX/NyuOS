# Tests, dann Firefox, dann Chrome
bash $TMP/ich/reg.sh $*
mkdir -p eigene
ZEIT=140 WARTE=70 timeout 590 bash $TMP/ich/ffl.sh > build/ffx.txt 2>&1; cp build/probe/log.txt build/ff.log; echo "== Firefox"; grep -a 'E/SandboxBroker\|fehlt in\|c0000005' build/ff.log | cut -c1-250 | sort | uniq -c | head -20
mv eigene/ff $TMP/ich/ff-geparkt/ff; mv $TMP/ich/chrome-jetzt eigene/chrome
echo "== Chrome"; timeout 590 bash $TMP/ich/cr.sh 120; cp build/probe/log.txt build/chrome.log; grep -a 'fehlt in\|ERROR\|FATAL\|c0000005\|beendet' build/chrome.log | cut -c1-260 | sort | uniq -c | head -60
