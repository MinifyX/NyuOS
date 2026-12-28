# zahl.py KOPF,KOPF… NAME…: wie viele Werte eine Funktion laut SDK nimmt, ein Durchgang je Datei
import re,sys,os
want=set(sys.argv[2:]); hit={}
for h in sys.argv[1].split(','):
    p=next((q for q in('um/'+h,'shared/'+h) if os.path.exists(q)),None)
    if not p: print('fehlt',h); continue
    s=open(p,encoding='latin1').read()
    for m in re.finditer(r'(\w+)[ \t\r\n]*\(',s):
        n=m.group(1)
        if n in want and n not in hit and '#' not in s[s.rfind('\n',0,m.start())+1:m.start()]:
            d=1; i=m.end()
            while d: d+={'(':1,')':-1}.get(s[i],0); i+=1
            hit[n]=s[m.end():i-1]
for n in sys.argv[2:]:
    if n not in hit: print('??',n); continue
    a=re.sub(r'//[^\n]*|/\*.*?\*/','',hit[n],flags=re.S); b=None
    while a!=b: b,a=a,re.sub(r'\([^()]*\)','',a)
    a=' '.join(re.sub(r'\b_\w+_\b|\b__\w+','',a).split())
    print(0 if a.lower() in('','void') else a.count(',')+1,n,'|',a[:150])
