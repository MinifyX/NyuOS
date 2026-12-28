import struct,sys,re,glob
d=open(sys.argv[1],'rb').read()
pe=struct.unpack_from('<I',d,60)[0]; n=struct.unpack_from('<H',d,pe+6)[0]; so=struct.unpack_from('<H',d,pe+20)[0]
secs=[struct.unpack_from('<IIII',d,pe+24+so+40*i+8) for i in range(n)]
def off(r):
    for vs,va,rs,ro in secs:
        if va<=r<va+max(vs,rs): return r-va+ro
e,es=struct.unpack_from('<II',d,pe+24+112); o=off(e)
nn=struct.unpack_from('<I',d,o+24)[0]; f,na,ord=[off(x) for x in struct.unpack_from('<III',d,o+28)]
form={}
for i in range(nn):
    a=off(struct.unpack_from('<I',d,na+4*i)[0]); name=d[a:d.index(b'\0',a)].decode()
    r=struct.unpack_from('<I',d,f+4*struct.unpack_from('<H',d,ord+2*i)[0])[0]
    if name[:2] in('Nt','Zw'):
        c=d[off(r):off(r)+12] if not e<=r<e+es else b'weiter'
        form[name]=(c[:4]==b'\x4c\x8b\xd1\xb8' and c[8:11]==b'\x0f\x05\xc3', c.hex())
print('andere Form:',*[k for k,v in form.items() if not v[0]])
want=set()
for p in glob.glob(sys.argv[2]+'/*.txt'):
    s=open(p,encoding='utf-8',errors='replace').read()
    want|=set(re.findall(r'(?:INTERCEPT_NT|ADD_NT_INTERCEPTION)\(\s*(?:\w+,\s*)?(Nt\w+)',s))
for w in sorted(want): print(w, form.get(w,'FEHLT GANZ'))
