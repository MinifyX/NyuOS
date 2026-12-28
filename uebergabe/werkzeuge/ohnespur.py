import subprocess,re,sys
d=subprocess.run(['git','-C','../ssh','diff'],capture_output=True).stdout.decode('utf8')
out='';spur=''
for f in re.split(r'(?m)^(?=diff --git )',d)[1:]:
    head,*h=re.split(r'(?m)^(?=@@ )',f)
    good=[x for x in h if 'SPUR' not in x]; bad=[x for x in h if 'SPUR' in x]
    name=head.split('\n')[0].split(' b/')[1]
    if name.endswith('desktop.rs') or name.endswith('src/process.rs'): bad+=good; good=[]
    if good: out+=head+''.join(good)
    if bad: spur+=head+''.join(bad); print(name,'Spur',len(bad),'echt',len(good))
open(sys.argv[1],'w',encoding='utf8',newline='').write(out); open(sys.argv[2],'w',encoding='utf8',newline='').write(spur)
