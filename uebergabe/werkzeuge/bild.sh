# bild.sh NAME HÖHE [BREITE]: zeichnet entwuerfe/NAME.html mit Edge ohne Fenster
T=${USERPROFILE//\\//}/AppData/Local/Temp; D=$T/claude/s/626573892306/scratchpad/entwuerfe; P=$T/ich/edge-$1
timeout 60 "/c/Program Files (x86)/Microsoft/Edge/Application/msedge.exe" --headless=new --allow-file-access-from-files --user-data-dir="$P" --no-first-run --hide-scrollbars --window-size=${3:-1760},$2 --virtual-time-budget=4000 --screenshot="$D/$1.png" "file:///$D/$1.html" > /dev/null 2>&1
ls -la "$D/$1.png" | awk '{print $5,$NF}'
