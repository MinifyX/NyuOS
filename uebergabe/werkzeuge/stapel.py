# Ordnet Adressen in AUSNAHME-Zeilen den Bibliotheken zu
import re
log=open('build/probe/log.txt',encoding='utf8',errors='replace').read()
mods={}
for p,b,s,n in re.findall(r'SPUR (\d+) DLL (\w+) (\w+) (\S+)',log): mods.setdefault(p,[]).append((int(b,16),int(s,16),n))
for p,rest in re.findall(r'SPUR (\d+) (AUSNAHME.*|beendet.*)',log):
    def w(m):
        q=int(m.group(0),16)
        for b,s,n in mods.get(p,[]):
            if b<=q<b+s: return f'{n}+{q-b:x}'
        return '-' if len(m.group(0))>8 else m.group(0)
    print(p,re.sub(r'( -)+',' -',re.sub(r'\b[0-9a-f]{6,16}\b',w,rest))[:1800])
