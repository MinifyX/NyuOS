# wo.py LOG PROZESS: ordnet die Adressen des Absturzes den Bibliotheken zu
import re,sys
t=open(sys.argv[1],encoding='utf-8',errors='replace').read(); p=sys.argv[2]
m=[(int(a,16),int(b,16),n) for a,b,n in re.findall(r'SPUR %s DLL ([0-9a-f]+) ([0-9a-f]+) (\S+)'%p,t)]
for l in re.findall(r'SPUR %s AUSNAHME.*'%p,t):
    w=l.split(' '); print(l[:70])
    for x in re.findall(r'\b[0-9a-f]{9,12}\b',l):
        v=int(x,16)
        for a,b,n in m:
            if a<=v<a+b: print('  ',n,hex(v-a))
