python -X utf8 -c 'import sys; sys.path.insert(0,"."); import run; run.build()' > build/bau.txt 2>&1 || { grep -A12 '^error' build/bau.txt | cut -c1-300 | head -50; exit 1; }
