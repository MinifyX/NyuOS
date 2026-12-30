// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Laufzeit. Benutzt wird nur, was Mono für Programme anbietet, die es einbetten: https://www.mono-project.com/docs/advanced/embedding/
use crate::{image, say, text, wide, ExitProcess, GetCommandLineW, GetWindowsDirectoryW};
use alloc::{ffi::CString, format, string::String, vec::Vec};
use base::text::slice;
use client::{kernel32::*, Mutex};
use core::ptr::null;

type Pointer = usize;
type Text = *const u8;
macro_rules! functions {
    ($($name:ident($($value:ty),*) $(-> $result:ty)?;)*) => {
        /// Was wir von Mono brauchen
        #[derive(Clone, Copy)]
        pub struct Mono { $(pub $name: unsafe extern "C" fn($($value),*) $(-> $result)?),* }
        impl Mono {
            /// Nennt sonst die erste Funktion, die fehlt.
            unsafe fn find(library: u64) -> Result<Self, &'static str> {
                Ok(Mono { $($name: match GetProcAddress(library, concat!(stringify!($name), "\0").as_ptr()) {
                    0 => return Err(stringify!($name)),
                    address => core::mem::transmute::<usize, unsafe extern "C" fn($($value),*) $(-> $result)?>(address as usize),
                }),* })
            }
        }
    };
}
functions! {
    mono_set_dirs(Text, Text);
    mono_config_parse(Text);
    mono_jit_init_version(Text, Text) -> Pointer;
    mono_domain_set_config(Pointer, Text, Text);
    mono_domain_get_id(Pointer) -> i32;
    mono_domain_get_by_id(i32) -> Pointer;
    mono_domain_assembly_open(Pointer, Text) -> Pointer;
    mono_jit_exec(Pointer, Pointer, i32, *const Text) -> i32;
    mono_thread_manage();
    mono_runtime_quit();
    mono_jit_thread_attach(Pointer) -> Pointer;
    mono_install_unhandled_exception_hook(unsafe extern "C" fn(Pointer, Pointer), Pointer);
    mono_assembly_get_image(Pointer) -> Pointer;
    mono_get_corlib() -> Pointer;
    mono_class_from_name(Pointer, Text, Text) -> Pointer;
    mono_class_get_method_from_name(Pointer, Text, i32) -> Pointer;
    mono_runtime_invoke(Pointer, Pointer, *const Pointer, *mut Pointer) -> Pointer;
    mono_string_new(Pointer, Text) -> Pointer;
    mono_object_unbox(Pointer) -> *const i32;
    mono_object_to_string(Pointer, *mut Pointer) -> Pointer;
    mono_string_to_utf8(Pointer) -> Text;
}

#[cfg(target_arch = "x86_64")]
const LIBRARY: &str = r"bin\libmono-2.0-x86_64.dll";
#[cfg(target_arch = "x86")]
const LIBRARY: &str = r"bin\libmono-2.0-x86.dll";
/// Diese Fassung ist Mono nach außen, auch für Programme, die für eine ältere gebaut sind.
pub const VERSION: &str = "v4.0.30319";
/// Beendet eine Ausnahme das Programm, ist das unter Windows sein Ergebnis.
const UNHANDLED: u32 = 0xe043_4352;
const MISSING: &str = "Dieses Programm braucht das .NET Framework. Es ist auf diesem PC noch nicht installiert.";

pub fn windows() -> String {
    let mut buffer = [0u16; 260];
    let length = unsafe { GetWindowsDirectoryW(buffer.as_mut_ptr(), 260) } as usize;
    String::from_utf16_lossy(&buffer[..length.min(259)])
}
fn root() -> String {
    windows() + r"\mono\mono-2.0"
}
pub fn is_installed() -> bool {
    unsafe { GetFileAttributesW(wide(&format!(r"{}\{LIBRARY}", root())).as_ptr()) != u32::MAX }
}
/// Voller Pfad des laufenden Programms
pub fn program() -> String {
    let mut buffer = [0u16; 1024];
    let length = unsafe { GetModuleFileNameW(0, buffer.as_mut_ptr(), 1024) } as usize;
    String::from_utf16_lossy(&buffer[..length.min(1023)])
}
fn narrow(text: &str) -> CString {
    CString::new(text.split('\0').next().unwrap_or("")).unwrap_or_default()
}
fn pointer(text: &CString) -> Text {
    text.as_ptr().cast()
}

/// Die geladene Laufzeit und die Domäne, in der das Programm läuft. Mehr als einmal je Prozess geht Mono nicht.
#[derive(Clone, Copy)]
pub struct Running {
    pub mono: Mono,
    pub domain: Pointer,
}
/// Einstellungen, die ein Programm vor dem Start statt der üblichen nennt
pub static SETTINGS: Mutex<Option<String>> = Mutex::new(None);
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
pub fn running() -> Option<Running> {
    *RUNNING.lock()
}
/// Lädt die Laufzeit und richtet sie ein, falls das noch niemand getan hat. Danach kennt sie auch den laufenden Thread.
pub unsafe fn start() -> Result<Running, String> {
    let mut place = RUNNING.lock();
    if let Some(running) = *place {
        (running.mono.mono_jit_thread_attach)(running.domain);
        return Ok(running);
    }
    if !is_installed() {
        return Err(MISSING.into());
    }
    let root = root();
    let library = LoadLibraryW(wide(&format!(r"{root}\{LIBRARY}")).as_ptr());
    if library == 0 {
        return Err(format!("Das .NET Framework lässt sich nicht laden (Fehler {}).", client::last_error()));
    }
    let mono = Mono::find(library).map_err(|name| format!("Das .NET Framework passt nicht zu dieser Fassung von NyuOS: {name} fehlt."))?;
    let [libraries, settings] = ["lib", "etc"].map(|folder| narrow(&format!(r"{root}\{folder}")));
    (mono.mono_set_dirs)(pointer(&libraries), pointer(&settings));
    (mono.mono_config_parse)(null());
    (mono.mono_install_unhandled_exception_hook)(unhandled, 0);
    let program = program();
    let (folder, name) = program.rsplit_once('\\').unwrap_or(("", &program));
    let (name, version) = (narrow(name), narrow(VERSION));
    let domain = (mono.mono_jit_init_version)(pointer(&name), pointer(&version));
    if domain == 0 {
        return Err("Das .NET Framework startet nicht.".into());
    }
    let (folder, config) = (narrow(&format!(r"{folder}\")), narrow(&SETTINGS.lock().clone().unwrap_or_else(|| format!("{program}.config"))));
    (mono.mono_domain_set_config)(domain, pointer(&folder), pointer(&config));
    let running = Running { mono, domain };
    *place = Some(running);
    Ok(running)
}

/// Führt das Programm selbst aus und liefert sein Ergebnis.
pub unsafe fn run() -> Result<u32, String> {
    let Running { mono, domain } = start()?;
    let program = program();
    let path = narrow(&program);
    let assembly = (mono.mono_domain_assembly_open)(domain, pointer(&path));
    if assembly == 0 {
        return Err("Das Programm ist beschädigt, oder ihm fehlt eine Datei.".into());
    }
    let mut words: Vec<CString> = words().iter().map(|word| narrow(word)).collect();
    match words.first_mut() {
        Some(first) => *first = path,
        None => words.push(path),
    }
    let list: Vec<Text> = words.iter().map(pointer).chain([null()]).collect();
    let code = (mono.mono_jit_exec)(domain, assembly, words.len() as i32, list.as_ptr());
    (mono.mono_thread_manage)();
    (mono.mono_runtime_quit)();
    Ok(code as u32)
}
/// Die Wörter der Befehlszeile, auch das Programm vorn
unsafe fn words() -> Vec<String> {
    let split = GetProcAddress(LoadLibraryW(wide("shell32.dll").as_ptr()), c"CommandLineToArgvW".as_ptr().cast());
    if split == 0 {
        return Vec::new();
    }
    let mut count = 0;
    // Der Speicher dafür bleibt bis zum Ende belegt.
    let list = bridge::call!(split; unsafe extern "system" fn(*const u16, *mut i32) -> *const *const u16; GetCommandLineW(), &mut count);
    if list.is_null() { Vec::new() } else { (0..count as usize).map(|i| text(list.add(i).read())).collect() }
}
pub unsafe fn quit(code: u32) -> ! {
    // Mono selbst abzubauen wäre hier zu spät: Vielleicht läuft gerade noch Code daraus.
    ExitProcess(code)
}
/// Text einer Ausnahme oder eines anderen Objekts
pub unsafe fn describe(mono: &Mono, object: Pointer) -> Option<String> {
    let mut trouble = 0;
    let words = (mono.mono_object_to_string)(object, &mut trouble);
    if words == 0 || trouble != 0 {
        return None;
    }
    Some(String::from_utf8_lossy(slice((mono.mono_string_to_utf8)(words))).into_owned())
}
/// Eine Ausnahme, die im Programm niemand fängt
unsafe extern "C" fn unhandled(exception: Pointer, _: Pointer) {
    // Während `start` hält jemand die Sperre. Da gibt es aber noch keinen Code des Programms, der scheitern könnte.
    let words = running().and_then(|running| describe(&running.mono, exception));
    say(&format!("Das Programm wurde wegen eines Fehlers beendet.\r\n\r\n{}", words.as_deref().unwrap_or("Unbekannte Ausnahme")));
    ExitProcess(UNHANDLED)
}

/// Ruft `static int METHODE(string)` in einer Datei auf.
pub unsafe fn call(path: &str, class: &str, method: &str, value: &str) -> Result<i32, u32> {
    const NOT_FOUND: u32 = 0x8007_0002;
    const NO_CLASS: u32 = 0x8013_1522;
    const NO_METHOD: u32 = 0x8013_1513;
    const FAILED: u32 = 0x8013_1604;
    let Running { mono, domain } = start().map_err(|_| crate::NO_RUNTIME)?;
    let (space, name) = class.rsplit_once('.').unwrap_or(("", class));
    let [path, space, name, method, value] = [path, space, name, method, value].map(narrow);
    let assembly = (mono.mono_domain_assembly_open)(domain, pointer(&path));
    if assembly == 0 {
        return Err(NOT_FOUND);
    }
    let class = (mono.mono_class_from_name)((mono.mono_assembly_get_image)(assembly), pointer(&space), pointer(&name));
    if class == 0 {
        return Err(NO_CLASS);
    }
    let method = (mono.mono_class_get_method_from_name)(class, pointer(&method), 1);
    if method == 0 {
        return Err(NO_METHOD);
    }
    let (value, mut trouble) = ((mono.mono_string_new)(domain, pointer(&value)), 0);
    let answer = (mono.mono_runtime_invoke)(method, 0, &value, &mut trouble);
    if trouble != 0 || answer == 0 { Err(FAILED) } else { Ok((mono.mono_object_unbox)(answer).read()) }
}
/// `IUnknown` der Domäne, in der das Programm läuft, als `System._AppDomain`
pub unsafe fn domain_object() -> Result<u64, u32> {
    let Running { mono, .. } = start().map_err(|_| crate::NO_RUNTIME)?;
    let library = (mono.mono_get_corlib)();
    let call = |space: &core::ffi::CStr, class: &core::ffi::CStr, method: &core::ffi::CStr, values: &[Pointer]| {
        let class = (mono.mono_class_from_name)(library, space.as_ptr().cast(), class.as_ptr().cast());
        let method = if class == 0 { 0 } else { (mono.mono_class_get_method_from_name)(class, method.as_ptr().cast(), values.len() as i32) };
        let mut trouble = 0;
        let answer = if method == 0 { 0 } else { (mono.mono_runtime_invoke)(method, 0, values.as_ptr(), &mut trouble) };
        if trouble != 0 || answer == 0 { Err(com::FAILED) } else { Ok(answer) }
    };
    let domain = call(c"System", c"AppDomain", c"get_CurrentDomain", &[])?;
    let object = call(c"System.Runtime.InteropServices", c"Marshal", c"GetIUnknownForObject", &[domain])?;
    // Ein verpackter `IntPtr`
    Ok((mono.mono_object_unbox)(object).cast::<nt::Word>().read().into())
}
/// Ist die Datei für .NET, und welche Fassung nennt sie?
pub unsafe fn wanted(path: &str) -> Result<String, u32> {
    image::version_of(path)
}
