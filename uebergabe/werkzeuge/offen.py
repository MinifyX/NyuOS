# offen.py ORDNER NAME MAL: wie lange vom Ende des Startens bis „Fenster offen“, der Bau muss fertig sein
import sys,subprocess,time,threading,os
folder,name,times=sys.argv[1],sys.argv[2],int(sys.argv[3])
log=f'{folder}/build/test/{name}/serial.log'
for _ in range(times):
    seen={}
    p=subprocess.Popen([sys.executable,'run.py','--test',name],cwd=folder,stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
    out=[]; threading.Thread(target=lambda:out.append(p.stdout.read()),daemon=True).start()
    begin=time.time()
    while p.poll() is None:
        try:
            if os.path.getmtime(log)>=begin-1:
                t=open(log,encoding='utf8',errors='replace').read()
                for k in ('NyuOS 0.1.0','Grundsystem: OK','hilfe zeigt','Fenster offen','Fenster zu'):
                    if k in t and k not in seen: seen[k]=time.time()-begin
        except OSError: pass
        time.sleep(.05)
    g=lambda a,b: f"{seen.get(b,0)-seen.get(a,0):.1f}" if a in seen and b in seen else '-'
    last=[l for l in out[0].decode('utf8','replace').splitlines() if l.startswith(('OK','FEHLER'))]
    print(os.path.basename(os.path.dirname(folder)),last,'Selbsttest',g('NyuOS 0.1.0','Grundsystem: OK'),'Oeffnen',g('hilfe zeigt','Fenster offen'),'Bedienen',g('Fenster offen','Fenster zu'),flush=True)
