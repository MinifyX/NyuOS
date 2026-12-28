# ende.py LOG PID DLL [WORT]: Ladeadresse aus allen Stapeln des Prozesses, dann Aufrufer der Zeile mit WORT (sonst "beendet")
import sys,re,struct,bisect,collections
log,pid,dll=sys.argv[1:4]; wort=sys.argv[4] if len(sys.argv)>4 else 'beendet'
d=open(dll,'rb').read(); pe=struct.unpack_from('<I',d,60)[0]; n,opt=struct.unpack_from('<H',d,pe+6)[0],struct.unpack_from('<H',d,pe+20)[0]
size=struct.unpack_from('<I',d,pe+80)[0]; sec=[struct.unpack_from('<IIII',d,pe+24+opt+40*i+8) for i in range(n)]
vs,va,rs,rp=sec[0]
L=[l for l in open(log,encoding='utf8',errors='replace') if f'SPUR {pid} ' in l and 'Stapel' in l]
W=collections.Counter(int(x,16) for l in L for x in l.split('Stapel',1)[1].split() if re.fullmatch('[0-9a-f]{10,12}',x))
def call(r):
    if not va+7<=r<va+vs: return 0
    o=r-va+rp
    if d[o-5]==0xe8: return va<=r+struct.unpack_from('<i',d,o-4)[0]<va+vs
    return d[o-6:o-4]==b'\xff\x15' or (d[o-2]==0xff and 0xd0<=d[o-1]<=0xd7) or (d[o-3]==0xff and 0x50<=d[o-2]<=0x57) or (d[o-6]==0xff and 0x90<=d[o-5]<=0x97)
best=[]
for top in {w>>32 for w in W}:
    ws=[w for w in W if w>>32==top]
    if len(ws)<6: continue
    for base in range((min(ws)-size)&~0xffff,max(ws),0x10000):
        k=sum(1 for w in ws if call(w-base))
        if k>4: best.append((k,base))
best.sort(reverse=True); print([(k,hex(b)) for k,b in best[:3]]); base=best[0][1]
def off(r):
    for a,b,c,e in sec:
        if b<=r<b+c: return e+r-b
ex,es=struct.unpack_from('<II',d,pe+24+112+24); o=off(ex); fn=[struct.unpack_from('<III',d,o+i) for i in range(0,es,12)]; st=[f[0] for f in fn]
for l in [l for l in L if wort in l][-1:]:
    print(l[:120])
    for x in re.findall(r'\b[0-9a-f]{10,12}\b',l.split('Stapel',1)[1]):
        r=int(x,16)-base
        if call(r):
            i=bisect.bisect_right(st,r)-1; print(hex(r),'Fkt',hex(st[i]),hex(fn[i][1]))
