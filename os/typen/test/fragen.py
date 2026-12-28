# SPDX-License-Identifier: GPL-2.0-or-later
# Fragt echtes Windows (`LoadTypeLibEx`, ohne etwas anzumelden), was in einer Typbibliothek steht: python fragen.py probe64.tlb
import ctypes as c, sys
P = c.c_void_p
class GUID(c.Structure):
    _fields_ = [("b", c.c_ubyte * 16)]
class TD(c.Structure):
    _fields_ = [("p", P), ("vt", c.c_ushort)]
class ELEM(c.Structure):
    _fields_ = [("t", TD), ("ex", P), ("flags", c.c_ushort)]
class FUNC(c.Structure):
    _fields_ = [("memid", c.c_long), ("scodes", P), ("params", c.POINTER(ELEM)), ("kind", c.c_int), ("inv", c.c_int), ("cc", c.c_int),
                ("n", c.c_short), ("opt", c.c_short), ("vft", c.c_short), ("sc", c.c_short), ("ret", ELEM), ("flags", c.c_ushort)]
class ATTR(c.Structure):
    _fields_ = [("guid", GUID), ("lcid", c.c_ulong), ("res", c.c_ulong), ("ctor", c.c_long), ("dtor", c.c_long), ("schema", P), ("size", c.c_ulong),
                ("kind", c.c_int), ("funcs", c.c_ushort), ("vars", c.c_ushort), ("impls", c.c_ushort), ("vft", c.c_ushort), ("align", c.c_ushort),
                ("flags", c.c_ushort), ("maj", c.c_ushort), ("min", c.c_ushort), ("alias", TD), ("idl", P), ("idlf", c.c_ushort)]
def call(o, n, *a, types=()):
    f = c.WINFUNCTYPE(c.c_long, P, *types)(c.cast(c.cast(o, c.POINTER(P))[0], c.POINTER(P))[n])
    r = f(o, *a)
    if r < 0:
        raise OSError(hex(r & 0xffffffff))
lib = P()
c.oledll.oleaut32.LoadTypeLibEx(c.c_wchar_p(sys.argv[1]), 2, c.byref(lib))
def attr(ti):
    a = c.POINTER(ATTR)()
    call(ti, 3, c.byref(a), types=(P,))
    return a.contents
def short(g):
    return f"{g.b[0]:02x}{g.b[15]:02x}"
def text(ti, t):
    if t.vt == 26: return "*" + text(ti, c.cast(t.p, c.POINTER(TD))[0])
    if t.vt == 27: return "[" + text(ti, c.cast(t.p, c.POINTER(TD))[0]) + "]"
    if t.vt == 29:
        other = P()
        call(ti, 14, t.p or 0, c.byref(other), types=(c.c_ulong, P))
        a = attr(other)
        if a.kind in (3, 4): return "I" + short(a.guid)
        if a.kind == 6: return text(other, a.alias)
        return "E" if a.kind == 0 else "R"
    return str(t.vt)
n = c.WINFUNCTYPE(c.c_uint, P)(c.cast(c.cast(lib, c.POINTER(P))[0], c.POINTER(P))[3])(lib)
for i in range(n):
    ti = P(); call(lib, 4, i, c.byref(ti), types=(c.c_uint, P))
    a = attr(ti)
    if a.kind not in (3, 4): continue
    kind = a.kind
    if kind == 4:  # die Seite mit der Tabelle
        h = c.c_ulong(); call(ti, 8, -1, c.byref(h), types=(c.c_int, P))
        o = P(); call(ti, 14, h, c.byref(o), types=(c.c_ulong, P)); ti = o; a = attr(ti)
    h = c.c_ulong(); call(ti, 8, 0, c.byref(h), types=(c.c_uint, P))
    o = P(); call(ti, 14, h, c.byref(o), types=(c.c_ulong, P))
    print(short(a.guid), kind, short(attr(o).guid))
    for k in range(a.funcs):
        f = c.POINTER(FUNC)(); call(ti, 5, k, c.byref(f), types=(c.c_uint, P)); f = f.contents
        print("  %d %d %d %s %s" % (f.vft // 8, f.inv, f.memid, text(ti, f.ret.t), " ".join(f"{text(ti, f.params[j].t)}/{f.params[j].flags}" for j in range(f.n))))
