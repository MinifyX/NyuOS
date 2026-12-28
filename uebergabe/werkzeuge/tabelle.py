import re,glob,sys
d=glob.glob(r'C:\Program Files (x86)\Windows Kits\10\Include\*\um')[-1]
for f in ('dwrite.h','dwrite_1.h','dwrite_2.h','dwrite_3.h'):
    s=open(d+'\\'+f,encoding='utf-8',errors='replace').read()
    s=re.sub(r'//[^\n]*','',s)
    print('=====',f)
    for m in re.finditer(r'interface\s+(?:DWRITE_DECLARE_INTERFACE|DECLSPEC_UUID|MIDL_INTERFACE)?\("?([0-9A-Fa-f-]{36})"?\)\s*(?:DECLSPEC_NOVTABLE\s*)?(\w+)\s*:\s*public\s+(\w+)\s*\{(.*?)\n\};',s,re.S):
        g,n,b,body=m.groups()
        if len(sys.argv)>1 and not re.fullmatch(sys.argv[1],n): continue
        print(n,':',b,g)
        for k in re.finditer(r'STDMETHOD(_)?\((.*?)\)\s*\((.*?)\)\s*(?:CONST|const)?\s*PURE',body,re.S):
            a=re.sub(r'_\w+?_(\([^()]*(\([^()]*\))?[^()]*\))?\s*','',k.group(3)); print('   ',k.group(2),'|',' '.join(a.split()))
