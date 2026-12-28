import sys,struct,glob
for p in sys.argv[1:]:
    b=open(p,'rb').read(); 
    if b[:2]!=b'MZ': continue
    pe=struct.unpack_from('<I',b,60)[0]; magic=struct.unpack_from('<H',b,pe+24)[0]
    dd=pe+24+(112 if magic==0x20b else 96); size=struct.unpack_from('<I',b,pe+24+56)[0]
    rva,n=struct.unpack_from('<II',b,dd); ns=struct.unpack_from('<H',b,pe+6)[0]; so=pe+24+struct.unpack_from('<H',b,pe+20)[0]
    def off(r):
        for i in range(ns):
            vs,va,rs,ro=struct.unpack_from('<IIII',b,so+40*i+8)
            if va<=r<va+max(vs,rs): return r-va+ro
    if not rva: print(p.split('/')[-1],hex(size),'kein Export'); continue
    o=off(rva); nm=struct.unpack_from('<I',b,o+12)[0]; no=off(nm)
    raw=struct.unpack_from('<I',b,rva+12)[0] if rva+16<len(b) else None
    print(p.split('/')[-1],hex(size),'dir',hex(rva),'name',hex(nm),b[no:no+20].split(b'\0')[0] if no else None,'roh gelesen',hex(raw) if raw is not None else None)
