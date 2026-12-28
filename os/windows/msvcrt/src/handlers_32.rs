// SPDX-License-Identifier: GPL-2.0-or-later
//! `__try`, `__except` und `__finally` in 32-Bit-Programmen, dazu `setjmp` und `longjmp`.
//!
//! Jede Funktion mit `__try` trägt sich in die Liste aus dem TEB ein. Hinter dem Eintrag stehen ihre Tabelle und welcher Block gerade
//! läuft, dahinter liegt ihr Rahmen (`ebp`). Aufbau nach der öffentlichen Beschreibung („A Crash Course on the Depths of Win32
//! Structured Exception Handling“) und nach Wine.
use crate::{cpp::{destroy, Record, ANY_UNWIND, THROWN}, *};
use core::arch::global_asm;

#[repr(C)]
struct Node {
    next: u32,
    handler: u32,
    table: u32,
    level: i32,
}
const FRAME: u32 = 16;
/// Block außen herum, Filter (0 bei `__finally`) und Code
type Block = [u32; 3];

/// Wie eine Funktion ihre Blöcke aufgeschrieben hat
#[derive(Clone, Copy)]
struct Form {
    /// Damit ist die Adresse der Tabelle verschlüsselt.
    secret: u32,
    /// Kein Block läuft.
    outside: i32,
    /// So viel steht in der Tabelle vor den Blöcken.
    head: u32,
}
const OLD: Form = Form { secret: 0, outside: -1, head: 0 };
impl Form {
    const fn new(secret: u32) -> Form {
        Form { secret, outside: -2, head: 16 }
    }
    unsafe fn block(self, node: *mut Node, level: i32) -> Block {
        (((*node).table ^ self.secret) as *const u8).add(self.head as usize).cast::<Block>().add(level as usize).read()
    }
    /// Führt alle `__finally` bis zum Block `end` aus.
    unsafe fn clean(self, node: *mut Node, end: i32) {
        loop {
            let level = (*node).level;
            if level == self.outside || level == end || (end != self.outside && level < end) {
                return;
            }
            let [outer, filter, code] = self.block(node, level);
            (*node).level = outer as i32;
            if filter == 0 {
                nyu_with_frame(code, node as u32 + FRAME);
            }
        }
    }
    unsafe fn handle(self, record: *mut Record, node: *mut Node, context: u32) -> i32 {
        if (*record).flags & ANY_UNWIND != 0 {
            self.clean(node, self.outside);
            return 1;
        }
        let pointers = [record as u32, context];
        // Hier findet der Filter mit `GetExceptionInformation`, was passiert ist.
        (node as *mut u32).sub(1).write(pointers.as_ptr() as u32);
        let mut level = (*node).level;
        while level != self.outside {
            let [outer, filter, code] = self.block(node, level);
            if filter != 0 {
                match nyu_with_frame(filter, node as u32 + FRAME) {
                    0 => {}
                    ..0 => return 0,
                    _ => {
                        // Ein C++-Objekt holt hier niemand mehr ab.
                        if (*record).code == THROWN {
                            destroy(&*record);
                        }
                        old::RtlUnwind(node as u64, 0, record as u64, 0);
                        self.clean(node, level);
                        (*node).level = outer as i32;
                        nyu_enter(code, node as u32 + FRAME);
                    }
                }
            }
            level = outer as i32;
        }
        1
    }
}

global_asm!(
    ".globl _nyu_enter",
    // nyu_enter(Code, Rahmen): ein `__except`-Block. Den Stapel holt er sich selbst zurück.
    "_nyu_enter:",
    "mov eax, [esp + 4]",
    "mov ebp, [esp + 8]",
    "jmp eax",
    // nyu_check(Wert, Funktion): prüft den Schutzwert auf dem Stapel, die Funktion erwartet ihn in ecx.
    ".globl _nyu_check",
    "_nyu_check:",
    "mov ecx, [esp + 4]",
    "jmp dword ptr [esp + 8]",
    // `setjmp` ohne weitere Angaben. Der Block, der gerade läuft, steht dann im obersten Eintrag.
    ".globl __setjmp, __setjmp3, _longjmp",
    "__setjmp:",
    "mov edx, [esp + 4]",
    "xor ecx, ecx",
    "jmp 2f",
    // _setjmp3(Puffer, Anzahl, Aufräumer, Block, Werte …)
    "__setjmp3:",
    "mov edx, [esp + 4]",
    "mov ecx, [esp + 8]",
    "2:",
    "mov [edx], ebp",
    "mov [edx + 4], ebx",
    "mov [edx + 8], edi",
    "mov [edx + 12], esi",
    "lea eax, [esp + 4]",
    "mov [edx + 16], eax",
    "mov eax, [esp]",
    "mov [edx + 20], eax",
    "mov eax, fs:[0]",
    "mov [edx + 24], eax",
    "mov dword ptr [edx + 28], -1",
    "mov dword ptr [edx + 32], {magic}",
    "mov dword ptr [edx + 36], 0",
    "cmp eax, -1",
    "je 5f",
    "mov eax, [eax + 12]",
    "mov [edx + 28], eax",
    "test ecx, ecx",
    "jz 5f",
    "mov eax, [esp + 12]",
    "mov [edx + 36], eax",
    "dec ecx",
    "jz 5f",
    "mov eax, [esp + 16]",
    "mov [edx + 28], eax",
    // Höchstens sechs weitere Werte passen hinein.
    "push ebx",
    "xor ebx, ebx",
    "3:",
    "dec ecx",
    "jz 4f",
    "cmp ebx, 6",
    "je 4f",
    "mov eax, [esp + 4 * ebx + 24]",
    "mov [edx + 4 * ebx + 40], eax",
    "inc ebx",
    "jmp 3b",
    "4:",
    "pop ebx",
    "5:",
    "xor eax, eax",
    "ret",
    "_longjmp:",
    "push dword ptr [esp + 4]",
    "call {leave}",
    "add esp, 4",
    "mov edx, [esp + 4]",
    "mov eax, [esp + 8]",
    "test eax, eax",
    "jnz 6f",
    "inc eax",
    "6:",
    "mov ebp, [edx]",
    "mov ebx, [edx + 4]",
    "mov edi, [edx + 8]",
    "mov esi, [edx + 12]",
    "mov esp, [edx + 16]",
    "jmp dword ptr [edx + 20]",
    magic = const MAGIC,
    leave = sym leave,
);
extern "C" {
    fn nyu_with_frame(code: u32, frame: u32) -> i32;
    fn nyu_enter(code: u32, frame: u32) -> !;
    fn nyu_check(value: u32, check: u32);
}
/// „VC20“ im Puffer: Aufräumer und Werte dahinter gelten.
const MAGIC: u32 = 0x5643_3230;
/// Räumt vor einem `longjmp` alles auf, was dabei verlassen wird.
unsafe extern "C" fn leave(buffer: *const [u32; 16]) {
    let [_, _, _, _, _, _, node, level, magic, code, ..] = *buffer;
    if base::thread_block(0) as u32 != node {
        _global_unwind2(node);
    }
    if node == 0 || node == u32::MAX {
        return;
    }
    if magic == MAGIC && code != 0 {
        bridge::call!(code; unsafe extern "system" fn(*const [u32; 16]); buffer);
    } else {
        OLD.clean(node as *mut Node, level as i32);
    }
}

#[no_mangle]
unsafe extern "C" fn _except_handler3(record: *mut Record, node: *mut Node, context: u32, _found: u32) -> i32 {
    OLD.handle(record, node, context)
}
/// Noch älter, mit demselben Aufbau
#[no_mangle]
unsafe extern "C" fn _except_handler2(record: *mut Record, node: *mut Node, context: u32, _found: u32) -> i32 {
    OLD.handle(record, node, context)
}
/// Die Tabelle fängt mit den Schutzwerten der Funktion an: jeweils wo er steht und womit er verschlüsselt ist.
#[no_mangle]
unsafe extern "C" fn _except_handler4_common(secret: *const u32, check: u32, record: *mut Record, node: *mut Node, context: u32,
    _found: u32) -> i32 {
    let form = Form::new(*secret);
    let [first, first_with, second, second_with] = (((*node).table ^ form.secret) as *const [u32; 4]).read();
    let frame = node as u32 + FRAME;
    let test = |at: u32, with: u32| nyu_check((frame.wrapping_add(at) as *const u32).read() ^ frame.wrapping_add(with), check);
    if first != NO_COOKIE {
        test(first, first_with);
    }
    test(second, second_with);
    form.handle(record, node, context)
}
const NO_COOKIE: u32 = -2i32 as u32;
#[no_mangle]
unsafe extern "C" fn _global_unwind2(node: u32) {
    old::RtlUnwind(node.into(), 0, 0, 0);
}
#[no_mangle]
unsafe extern "C" fn _local_unwind2(node: *mut Node, end: i32) {
    OLD.clean(node, end);
}
#[no_mangle]
unsafe extern "C" fn _local_unwind4(secret: *const u32, node: *mut Node, end: i32) {
    Form::new(*secret).clean(node, end);
}
/// Diese beiden trägt der Compiler bei `setjmp` als Aufräumer ein.
#[no_mangle]
unsafe extern "system" fn _seh_longjmp_unwind(buffer: *const [u32; 16]) {
    OLD.clean((*buffer)[6] as *mut Node, (*buffer)[7] as i32);
}
#[no_mangle]
unsafe extern "system" fn _seh_longjmp_unwind4(buffer: *const [u32; 16]) {
    Form::new(*((*buffer)[10] as *const u32)).clean((*buffer)[6] as *mut Node, (*buffer)[7] as i32);
}
#[no_mangle]
unsafe extern "C" fn _longjmpex(buffer: *const [u32; 16], value: i32) -> ! {
    extern "C" {
        fn longjmp(buffer: *const [u32; 16], value: i32) -> !;
    }
    longjmp(buffer, value)
}
