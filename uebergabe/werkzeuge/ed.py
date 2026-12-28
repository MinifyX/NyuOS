def ed(p,l):
    b=open(p,'rb').read(); c=b'\r\n' in b; t=b.decode().replace('\r\n','\n')
    for a,n in l:
        assert t.count(a)==1,(p,t.count(a),a[:90])
        t=t.replace(a,n)
    open(p,'wb').write((t.replace('\n','\r\n') if c else t).encode())
