# vm.sh test|probe BEFEHL…: höchstens drei Testläufe zugleich, probe.py zweimal, aber nie aus demselben Ordner. Wer zuerst wartet, kommt zuerst dran.
export TMP=${USERPROFILE//\\//}/AppData/Local/Temp
kind=$1; shift
[ $kind = probe ] && kind=aufnahme && slots="probe probe2" || slots="test1 test2 test3"
mkdir -p $TMP/vmreihe
card=$TMP/vmreihe/$kind-$(date +%s%N)-$$
: > $card
trap "rm -f $card" EXIT
trap "exit 1" INT TERM
first() {
  for c in $TMP/vmreihe/$kind-*; do
    [ "$c" = "$card" ] && return 0
    kill -0 ${c##*-} 2>/dev/null && return 1
    rm -f "$c"
  done
}
while :; do
  # Während eines vollen Laufs startet niemand sonst eine VM.
  while [ -z "$VOLL" ] && [ ! -f $TMP/frei.txt ]; do sleep 3; done
  if first; then
    for s in $slots; do
      d=$TMP/vmslot-$s
      # Zwei Aufnahmen aus einer Kopie schrieben in denselben Ordner.
      case $s in probe) export PROBE_PORT=45460; o=probe2;; probe2) export PROBE_PORT=45660; o=probe;; *) o=;; esac
      if [ -n "$o" ] && [ -d $TMP/vmslot-$o ]; then w=$(readlink /proc/$(cat $TMP/vmslot-$o/pid 2>/dev/null)/cwd); [ -z "$w" ] || [ "$w" = "$(pwd -P)" ] && continue; fi
      if mkdir $d 2>/dev/null; then echo $$ > $d/pid; rm -f $card; trap "rm -rf $d" EXIT; "$@"; exit $?; fi
      p=$(cat $d/pid 2>/dev/null); [ -n "$p" ] && ! kill -0 $p 2>/dev/null && rm -rf $d
    done
  fi
  sleep 3
done
