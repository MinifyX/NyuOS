// SPDX-License-Identifier: GPL-2.0-or-later
//! Fehler der Windows Runtime. Eine Methode gibt nur eine Zahl zurück, der Text dazu liegt solange beim Thread. Es ist derselbe Platz,
//! an dem auch die alten Fehlerobjekte von COM liegen (`SetErrorInfo`).
use crate::{object::{find, hold, leave, owner, Class, Face, Head}, runtime::{text, Header}, *};
use alloc::{boxed::Box, vec::Vec};
use com::{query, release, Table, NO, NULL_POINTER, OK};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn GetErrorInfo(reserved: u32, info: *mut u64) -> u32;
    fn SetErrorInfo(reserved: u32, info: u64) -> u32;
    fn SysAllocStringLen(text: *const u16, length: u32) -> *mut u16;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn FormatMessageW(flags: u32, source: u64, code: u32, language: u32, buffer: *mut u16, size: u32, arguments: *const nt::Word) -> u32;
}

const ERROR_INFO: Guid = guid(0x1cf2_b120, 0x547d, 0x101b, [0x8e, 0x65, 8, 0, 0x2b, 0x2b, 0xd1, 0x19]);
const RESTRICTED: Guid = guid(0x82ba_7092, 0x4c88, 0x427d, [0xa7, 0xbc, 0x16, 0xdd, 0x93, 0xfe, 0xb6, 0x7e]);
const LANGUAGE: Guid = guid(0x04a2_dbf3, 0xdf83, 0x116c, [0x09, 0x46, 0x08, 0x12, 0xab, 0xf6, 0xe0, 0x7d]);
const LANGUAGE_2: Guid = guid(0x5746_e5c4, 0x5b97, 0x424c, [0xb6, 0x20, 0x28, 0x22, 0x91, 0x57, 0x34, 0xdd]);
/// Länger wird ein eigener Text nicht.
const LONGEST: usize = 512;

/// Ein Fehler mit seinem Text
#[repr(C)]
struct Trouble {
    head: Head,
    error: u32,
    text: Vec<u16>,
    /// Ausnahme aus der Sprache des Programms, 0 für keine
    exception: u64,
}
static RESTRICTED_TABLE: Table<5> = Table([find as *const (), hold as *const (), leave as *const (), details as *const (), reference as *const ()]);
static ERROR_TABLE: Table<8> = Table([find as *const (), hold as *const (), leave as *const (), class as *const (), nothing as *const (),
    description as *const (), nothing as *const (), context as *const ()]);
static LANGUAGE_TABLE: Table<7> = Table([find as *const (), hold as *const (), leave as *const (), exception as *const (), no_object as *const (),
    capture as *const (), no_object as *const ()]);
static CLASS: Class = Class { name: "", kinds: &[(RESTRICTED, 0), (ERROR_INFO, 1), (LANGUAGE, 2), (LANGUAGE_2, 2)], modern: false, free };
unsafe fn free(head: *mut Head) {
    release(Box::from_raw(head.cast::<Trouble>()).exception);
}
/// Was das System zu dieser Nummer sagt, samt dem Zeilenumbruch am Ende
unsafe fn system_text(error: u32) -> Vec<u16> {
    let mut buffer = [0u16; 512];
    // Aus dem System, ohne etwas einzusetzen
    let length = FormatMessageW(0x1200, 0, error, 0, buffer.as_mut_ptr(), buffer.len() as u32, null_mut());
    buffer[..(length as usize).min(buffer.len())].to_vec()
}
unsafe fn give(text: &[u16], target: *mut *mut u16) -> bool {
    target.write(SysAllocStringLen(text.as_ptr(), text.len() as u32));
    !target.read().is_null()
}
unsafe extern "system" fn details(this: *const Face, system: *mut *mut u16, error: *mut u32, own: *mut *mut u16, sid: *mut *mut u16) -> u32 {
    if system.is_null() || error.is_null() || own.is_null() || sid.is_null() {
        return NULL_POINTER;
    }
    let trouble = &*owner::<Trouble>(this);
    let general = system_text(trouble.error);
    error.write(trouble.error);
    // Eine Kennung für Rechte trägt nur, wer an einer Berechtigung gescheitert ist.
    sid.write(null_mut());
    let own_text = if trouble.text.is_empty() { &general } else { &trouble.text };
    if give(&general, system) & give(own_text, own) { OK } else { com::NO_MEMORY }
}
unsafe extern "system" fn reference(_this: *const Face, result: *mut *mut u16) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(null_mut());
    OK
}
unsafe extern "system" fn class(_this: *const Face, result: *mut Guid) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write([0; 16]);
    OK
}
/// Quelle und Hilfedatei gibt es nicht.
unsafe extern "system" fn nothing(_this: *const Face, result: *mut *mut u16) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(null_mut());
    OK
}
unsafe extern "system" fn description(this: *const Face, result: *mut *mut u16) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let trouble = &*owner::<Trouble>(this);
    let given = if trouble.text.is_empty() { give(&system_text(trouble.error), result) } else { give(&trouble.text, result) };
    if given { OK } else { com::NO_MEMORY }
}
unsafe extern "system" fn context(_this: *const Face, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    OK
}
#[bridge::callback]
unsafe extern "system" fn exception(this: *const Face, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let exception = (*owner::<Trouble>(this)).exception;
    com::hold(exception);
    result.write(exception);
    if exception == 0 { NO } else { OK }
}
/// Eine Kette von Ausnahmen führen wir nicht.
#[bridge::callback]
unsafe extern "system" fn no_object(_this: *const Face, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    OK
}
unsafe extern "system" fn capture(_this: *const Face, _exception: nt::Word) -> u32 {
    OK
}

const KEEP: u32 = 4; // RO_ERROR_REPORTING_USESETERRORINFO
const DROP: u32 = 8; // RO_ERROR_REPORTING_SUPPRESSSETERRORINFO
static FLAGS: AtomicU32 = AtomicU32::new(KEEP);
/// Merkt sich den Fehler für den, der die Zahl bekommt.
unsafe fn remember(error: u32, text: &[u16], exception: u64) -> i32 {
    // Erfolge sind keine Fehler.
    if error as i32 >= 0 {
        return 0;
    }
    if FLAGS.load(SeqCst) & (KEEP | DROP) != KEEP {
        return 1;
    }
    com::hold(exception);
    let text = text[..text.len().min(LONGEST)].to_vec();
    let head = Head::new(&CLASS, [(&raw const RESTRICTED_TABLE).cast(), (&raw const ERROR_TABLE).cast(), (&raw const LANGUAGE_TABLE).cast()]);
    let trouble = Box::leak(Box::new(Trouble { head, error, text, exception }));
    SetErrorInfo(0, trouble.head.face(1));
    leave(trouble.head.face(0) as *const Face);
    1
}
pub unsafe fn originate(error: u32, text: &[u16]) {
    remember(error, text, 0);
}
/// Text eines Programms: bis zur ersten 0 oder so lang wie angegeben
unsafe fn given<'a>(length: u32, message: *const u16) -> &'a [u16] {
    if message.is_null() {
        return &[];
    }
    let most = if length == 0 { LONGEST } else { (length as usize).min(LONGEST) };
    let length = (0..most).find(|&at| message.add(at).read() == 0).unwrap_or(most);
    core::slice::from_raw_parts(message, length)
}
#[bridge::export]
pub unsafe extern "system" fn RoOriginateError(error: u32, message: *const Header) -> i32 {
    remember(error, text(message), 0)
}
#[bridge::export]
pub unsafe extern "system" fn RoOriginateErrorW(error: u32, length: u32, message: *const u16) -> i32 {
    remember(error, given(length, message), 0)
}
/// Dasselbe mit einem Fehler aus der Sprache des Programms, etwa einer Ausnahme von C++
#[bridge::export]
pub unsafe extern "system" fn RoOriginateLanguageException(error: u32, message: *const Header, exception: u64) -> i32 {
    remember(error, text(message), exception)
}
/// Aus einem Fehler wird ein anderer, etwa weil der Aufrufer mit dem ersten nichts anfangen könnte.
unsafe fn transform(old: u32, new: u32, text: &[u16]) -> i32 {
    if old == new || old as i32 >= 0 && new as i32 >= 0 {
        return 0;
    }
    // Aus einem Fehler wird ein Erfolg: Dann ist auch keiner mehr da.
    if new as i32 >= 0 {
        SetErrorInfo(0, 0);
        return 1;
    }
    remember(new, text, 0)
}
#[bridge::export]
pub unsafe extern "system" fn RoTransformError(old: u32, new: u32, message: *const Header) -> i32 {
    transform(old, new, text(message))
}
#[bridge::export]
pub unsafe extern "system" fn RoTransformErrorW(old: u32, new: u32, length: u32, message: *const u16) -> i32 {
    transform(old, new, given(length, message))
}

/// Holt den letzten Fehler ab, danach ist keiner mehr da. 1 (S_FALSE), wenn es keinen gab.
#[bridge::export]
pub unsafe extern "system" fn GetRestrictedErrorInfo(result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let mut old = 0;
    if GetErrorInfo(0, &mut old) != OK || old == 0 {
        return NO;
    }
    let answer = query(old, &RESTRICTED, result);
    if answer != OK {
        // Ein Fehlerobjekt nach alter Art bleibt für den liegen, der es versteht.
        SetErrorInfo(0, old);
    }
    release(old);
    if answer == OK { OK } else { NO }
}
#[bridge::export]
pub unsafe extern "system" fn SetRestrictedErrorInfo(info: u64) -> u32 {
    if info == 0 {
        return SetErrorInfo(0, 0);
    }
    let mut old = 0;
    let answer = query(info, &ERROR_INFO, &mut old);
    if answer != OK {
        return answer;
    }
    SetErrorInfo(0, old);
    release(old);
    OK
}
/// Der letzte Fehler, falls er zu dieser Zahl gehört. Sonst einer nur mit der Zahl.
#[bridge::export]
pub unsafe extern "system" fn RoGetMatchingRestrictedErrorInfo(error: u32, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    if GetRestrictedErrorInfo(result) == OK {
        let (mut one, mut found, mut two, mut three) = (null_mut(), 0, null_mut(), null_mut());
        let ask: unsafe extern "system" fn(nt::Word, *mut *mut u16, *mut u32, *mut *mut u16, *mut *mut u16) -> u32 = com::method(result.read(), 3);
        ask(result.read() as nt::Word, &mut one, &mut found, &mut two, &mut three);
        [one, two, three].into_iter().for_each(|text| SysFreeString(text));
        if found == error {
            return OK;
        }
        release(result.read());
        result.write(0);
    }
    if remember(error, &[], 0) == 0 { NO } else { GetRestrictedErrorInfo(result) }
}
#[bridge::export]
pub unsafe extern "system" fn RoClearError() {
    SetErrorInfo(0, 0);
}
/// Merkt sich unter Windows den Weg zum Fehler für einen Absturzbericht. Den gibt es bei uns nicht.
#[bridge::export]
pub extern "system" fn RoCaptureErrorContext(error: u32) -> u32 {
    if error as i32 >= 0 { INVALID_ARGUMENT } else { OK }
}
/// Diesen Fehler hat niemand behandelt. Das Programm entscheidet selbst, ob es danach endet.
#[bridge::export]
pub unsafe extern "system" fn RoReportUnhandledError(_info: u64) -> u32 {
    OK
}
#[bridge::export]
pub unsafe extern "system" fn RoGetErrorReportingFlags(flags: *mut u32) -> u32 {
    if flags.is_null() {
        return NULL_POINTER;
    }
    flags.write(FLAGS.load(SeqCst));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn RoSetErrorReportingFlags(flags: u32) -> u32 {
    if flags & !0xf != 0 {
        return INVALID_ARGUMENT;
    }
    FLAGS.store(flags, SeqCst);
    OK
}
#[bridge::export]
pub extern "system" fn IsErrorPropagationEnabled() -> i32 {
    0
}
