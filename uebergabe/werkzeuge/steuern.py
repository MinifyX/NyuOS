import sys,ctypes as c,subprocess
from ctypes import wintypes as w
codes=[0x9_0028,0x11_0004,0x11_0008,0x11_0018,0x11_001c,0x11_0028,0x11_0030,0x11_0038,0x11_2ffc,0x11_3000,0x11_400c,0x11_c017,0,0x9_003c,0x9_00a8,0x9_00c0,0x11_0000,0x11_0024,0x11_002c,0x14_0194]
if len(sys.argv)>1:
    f=c.WinDLL('ntdll').NtFsControlFile; f.restype=c.c_uint32; f.argtypes=[c.c_void_p]*5+[c.c_uint32,c.c_void_p,c.c_uint32,c.c_void_p,c.c_uint32]
    b=(c.c_void_p*2)(); r=0
    for i,x in enumerate(codes): r|=(f(0x7ff8,None,None,None,b,x,None,0,None,0)==0xc0000008)<<i
    c.WinDLL('kernel32').ExitProcess(r)
k=c.WinDLL('kernel32',use_last_error=True)
class SI(c.Structure): _fields_=[('cb',w.DWORD),('a',c.c_byte*100),('list',c.c_void_p)]
for v in (0,1<<56):
    n=c.c_size_t(); k.InitializeProcThreadAttributeList(None,1,0,c.byref(n)); l=c.create_string_buffer(n.value); k.InitializeProcThreadAttributeList(l,1,0,c.byref(n))
    val=(c.c_uint64*2)(0,v); print(k.UpdateProcThreadAttribute(l,0,c.c_size_t(0x20007),val,c.c_size_t(16),None,None),end=' ')
    s=SI(); assert c.sizeof(s)==112; s.cb=112; s.list=c.addressof(l); pi=(c.c_uint64*3)()
    line=c.create_unicode_buffer(f'"{sys.executable}" -I "{__file__}" x')
    print(k.CreateProcessW(None,line,None,None,False,0x80008,None,None,c.byref(s),pi),end=' ')
    k.WaitForSingleObject(c.c_void_p(pi[0]),15000); e=w.DWORD(); k.GetExitCodeProcess(c.c_void_p(pi[0]),c.byref(e)); print(hex(e.value))
