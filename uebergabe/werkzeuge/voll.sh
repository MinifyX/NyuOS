# voll.sh ARBEITSKOPIE: voller Testlauf, während dem sonst nichts läuft
export TMP=${USERPROFILE//\\//}/AppData/Local/Temp VOLL=1
cd $TMP/claude/s/626573892306/scratchpad/zweige/$1/os || exit 1
trap "touch $TMP/frei.txt" EXIT
rm -f $TMP/frei.txt; CARGO_BUILD_JOBS=8
for i in $(seq 300); do ls -d $TMP/vmslot-* >/dev/null 2>&1 || break; sleep 3; done
while [ -n "$(ps -W 2>/dev/null | grep -i 'cargo.exe\|rustc.exe')" ]; do sleep 3; done
# Rechnet nebenher ein Videoexport, laufen nur halb so viele VMs zugleich.
[ "$(powershell -NoProfile -Command '(Get-Process ffmpeg -ea 0).Count')" -gt 0 ] 2>/dev/null && export VMS=3
echo "VMs zugleich: ${VMS:-6}"
timeout 2300 python run.py --test > $TMP/voll.txt 2>&1
grep -a "^FEHLER\|bestanden$\|^error" $TMP/voll.txt; grep -a "Threadwechsel" build/test/{zeitgenau,fenster,dienste}/serial.log; date
