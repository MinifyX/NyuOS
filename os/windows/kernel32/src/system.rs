// SPDX-License-Identifier: GPL-2.0-or-later
//! Angaben zum System: Speicher, Prozessoren, Laufwerke, Datum und Uhrzeit als Text
use crate::{file::GetFileSize, lands::{without_words, Field::*, Land}, process::variable, *};
use alloc::{format, string::String};
use core::ptr::null_mut;
use nt::{access::*, SYSTEM_MEMORY};

unsafe fn memory() -> [u64; 2] {
    let mut memory = [0u64; 2];
    NtQuerySystemInformation(SYSTEM_MEMORY, memory.as_mut_ptr().cast(), 16, null_mut());
    memory
}
/// MEMORYSTATUSEX: Größe, Auslastung in Prozent, dann je alles und frei
#[bridge::export]
pub unsafe extern "system" fn GlobalMemoryStatusEx(status: *mut [nt::Full; 8]) -> i32 {
    if status.cast::<u32>().read() != 64 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let [all, free] = memory();
    let load = (all - free.min(all)) * 100 / all.max(1);
    let addresses = u64::from(process::highest()) + 1 - 0x1_0000;
    // Eine Auslagerungsdatei gibt es nicht.
    status.write_unaligned([64 | load << 32, all, free, all, free, addresses, addresses, 0]);
    1
}
/// In KiB. Was die Firmware für sich behält, fehlt darin, denn die Liste der Speicherriegel liest hier niemand.
#[bridge::export]
pub unsafe extern "system" fn GetPhysicallyInstalledSystemMemory(size: *mut nt::Full) -> i32 {
    if size.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    size.write_unaligned(memory()[0] >> 10);
    1
}
/// MEMORYSTATUS: dasselbe, aber so breit wie ein Zeiger. Was nicht hineinpasst, wird zur größten Zahl.
#[bridge::export]
pub unsafe extern "system" fn GlobalMemoryStatus(status: *mut u8) {
    let [all, free] = memory();
    let load = (all - free.min(all)) * 100 / all.max(1);
    let addresses = u64::from(process::highest()) + 1 - 0x1_0000;
    status.cast::<[u32; 2]>().write([(8 + size_of::<[Word; 6]>()) as u32, load as u32]);
    status.add(8).cast::<[Word; 6]>().write([all, free, all, free, addresses, addresses].map(|value| Word::try_from(value).unwrap_or(Word::MAX)));
}
#[bridge::export]
pub extern "system" fn GetLargePageMinimum() -> usize {
    0 // Große Seiten gibt es für Programme nicht.
}
/// Anzahl der Prozessoren und einer je Bit
pub unsafe fn processors() -> (u32, u64) {
    let mut basic = [0u64; 8];
    NtQuerySystemInformation(nt::system::SYSTEM_BASIC, basic.as_mut_ptr().cast(), 64, null_mut());
    let mask = basic[6];
    (mask.count_ones(), mask)
}
/// Liefert, was vorher galt.
#[bridge::export]
pub unsafe extern "system" fn SetThreadAffinityMask(thread: u64, mask: u64) -> u64 {
    let mut basic = [0; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_BASIC_INFORMATION, &mut basic, 48, null_mut());
    if failed(status) || failed(NtSetInformationThread(thread, nt::THREAD_AFFINITY_MASK, (&raw const mask).cast(), 8)) {
        return 0;
    }
    basic[4]
}
/// Es gibt immer genau eine Gruppe, 0xffff steht für alle.
#[bridge::export]
pub unsafe extern "system" fn GetActiveProcessorCount(group: u16) -> u32 {
    if matches!(group, 0 | 0xffff) { processors().0 } else { fail(ERROR_INVALID_PARAMETER) as u32 }
}
/// Steht in der Länge des Segments, das zum TEB gehört, siehe `switch_program` im Kernel.
#[bridge::export]
pub extern "system" fn GetCurrentProcessorNumber() -> u32 {
    let length: u32;
    unsafe { core::arch::asm!("lsl {0:e}, {0:e}", inout(reg) 0x53 => length, options(nomem, nostack)) };
    length >> 14
}
/// Gruppe, Nummer darin und ein Byte frei. Es gibt nur Gruppe 0.
#[bridge::export]
pub unsafe extern "system" fn GetCurrentProcessorNumberEx(result: *mut [u8; 4]) {
    result.write([0, 0, GetCurrentProcessorNumber() as u8, 0]);
}
/// Danach sieht jeder Thread, was andere vorher geschrieben haben.
#[bridge::export]
pub unsafe extern "system" fn FlushProcessWriteBuffers() {
    NtFlushProcessWriteBuffers();
}
#[bridge::export]
pub unsafe extern "system" fn GetThreadTimes(thread: u64, start: *mut nt::Full, end: *mut nt::Full, kernel: *mut nt::Full,
    user: *mut nt::Full) -> i32 {
    let mut times = [0; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_TIMES, &mut times, 32, null_mut());
    if status == Status::SUCCESS {
        for (target, time) in [start, end, kernel, user].into_iter().zip(times) {
            target.write_unaligned(time);
        }
    }
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn QueryThreadCycleTime(thread: u64, cycles: *mut nt::Full) -> i32 {
    let mut used = [0; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_CYCLE_TIME, &mut used, 16, null_mut());
    if status == Status::SUCCESS {
        cycles.write_unaligned(used[0]);
    }
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn QueryProcessCycleTime(process: u64, cycles: *mut nt::Full) -> i32 {
    let mut used = [0; 2];
    let status = NtQueryInformationProcess(process, nt::PROCESS_CYCLE_TIME, used.as_mut_ptr(), 16, null_mut());
    if status == Status::SUCCESS {
        cycles.write_unaligned(used[0]);
    }
    done(status)
}

/// `C:\`, `D:\` und so weiter, hinter jedem eine Null
fn drive_list() -> Vec<u16> {
    let drives = crate::drives();
    (0..26u16).filter(|bit| drives >> bit & 1 != 0).flat_map(|bit| [65 + bit, 58, 92, 0]).collect()
}
#[bridge::export]
pub unsafe extern "system" fn GetLogicalDriveStringsW(size: u32, buffer: *mut u16) -> u32 {
    let list = drive_list();
    give(&list, buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetLogicalDriveStringsA(size: u32, buffer: *mut u8) -> u32 {
    give(&narrow(&drive_list()), buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetCompressedFileSizeW(name: *const u16, high: *mut u32) -> u32 {
    let file = file::CreateFileW(name, FILE_READ_ATTRIBUTES, 7, 0, 3, 0, 0);
    if file == INVALID_HANDLE {
        return u32::MAX;
    }
    let size = GetFileSize(file, high);
    NtClose(file);
    size
}
#[bridge::export]
pub extern "system" fn SetFileApisToOEM() {}
#[bridge::export]
pub extern "system" fn SetFileApisToANSI() {}
#[bridge::export]
pub extern "system" fn AreFileApisANSI() -> i32 {
    1
}

/// `a * b / c`, gerundet und ohne Überlauf dazwischen
#[bridge::export]
pub extern "system" fn MulDiv(a: i32, b: i32, c: i32) -> i32 {
    if c == 0 {
        return -1;
    }
    let (product, c) = (i64::from(a) * i64::from(b), i64::from(c));
    let half = if (product < 0) == (c < 0) { c / 2 } else { -c / 2 };
    i32::try_from((product + half) / c).unwrap_or(-1)
}

/// Ersetzt `%Name%`. Unbekanntes bleibt stehen. Was in `room` passt, kommt dort hinein: Ein Wert ganz oder gar nicht, danach ist Schluss.
/// Fester Text bricht dagegen einfach ab, dann ohne 0 am Ende.
fn expand(text: &[u16], room: &mut [u16]) -> Vec<u16> {
    let percent = u16::from(b'%');
    let (mut result, mut rest) = (Vec::new(), text);
    let mut is_full = false;
    while let Some(&unit) = rest.first() {
        let end = if unit == percent { rest[1..].iter().position(|&c| c == percent).filter(|&end| end > 0) } else { None };
        let at = result.len();
        if let Some((end, value)) = end.and_then(|end| Some((end, variable(&rest[1..=end])?))) {
            if at + value.len() < room.len() && !is_full {
                room[at..at + value.len()].copy_from_slice(&value);
                room[at + value.len()] = 0;
            } else if at < room.len() && !is_full {
                room[at] = 0;
                is_full = true;
            }
            result.extend(value);
            rest = &rest[end + 2..];
        } else {
            if at + 1 < room.len() && !is_full {
                room[at] = unit;
            }
            result.push(unit);
            rest = &rest[1..];
        }
    }
    if result.len() < room.len() && !is_full {
        room[result.len()] = 0;
    }
    result
}
/// Liefert auch bei Erfolg die Länge mit der 0 am Ende.
#[bridge::export]
pub unsafe extern "system" fn ExpandEnvironmentStringsW(text: *const u16, buffer: *mut u16, size: u32) -> u32 {
    let room = if buffer.is_null() { &mut [][..] } else { core::slice::from_raw_parts_mut(buffer, size as usize) };
    expand(text::slice(text), room).len() as u32 + 1
}
/// Diese Fassung schreibt nur, was ganz passt, und will sonst ein Zeichen mehr, als nötig wäre.
#[bridge::export]
pub unsafe extern "system" fn ExpandEnvironmentStringsA(text: *const u8, buffer: *mut u8, size: u32) -> u32 {
    let result = narrow(&expand(&wide(text), &mut []));
    if size as usize > result.len() + 1 {
        give(&result, buffer, size);
        return result.len() as u32 + 1;
    }
    if !buffer.is_null() {
        buffer.write(0);
    }
    result.len() as u32 + 2
}

// ---- Datum und Uhrzeit als Text ----

fn short(name: &str, letters: usize) -> String {
    name.chars().take(letters).collect()
}
/// Was der Benutzer an Uhr und Kalender eingestellt hat, siehe `nt::option::OPTION_BAR`
pub fn bar() -> u32 {
    let mut info = [0; nt::window::INFO_WORDS];
    unsafe { NtUserGetDesktopInfo(&mut info) };
    info[23]
}
/// Will der Benutzer zwölf Stunden mit AM und PM?
pub fn twelve() -> bool {
    bar() & nt::option::BAR_TWELVE != 0
}
/// Setzt die Teile in ein Muster wie `dd.MM.yyyy` oder `HH:mm:ss` ein.
fn fill(land: &Land, [year, month, weekday, day, hour, minute, second, _]: [u16; 8], picture: &str) -> String {
    let (weekday, at) = ((usize::from(weekday) + 6) % 7, usize::from(month.clamp(1, 12)) - 1);
    // „4 marca“, aber „marzec 2025“: Gebeugt wird der Monat nur direkt neben dem Tag, Text dazwischen stört nicht.
    let mut after_day = false;
    let (mut result, mut rest) = (String::new(), picture);
    while let Some(letter) = rest.chars().next() {
        if letter == '\'' {
            // Wörtlich bis zum nächsten Strich, zwei davon meinen darin einen echten.
            rest = &rest[1..];
            loop {
                let end = rest.find('\'').unwrap_or(rest.len());
                result += &rest[..end];
                rest = rest.get(end + 1..).unwrap_or("");
                if !rest.starts_with('\'') {
                    break;
                }
                result.push('\'');
                rest = &rest[1..];
            }
            continue;
        }
        let count = rest.chars().take_while(|&c| c == letter).count();
        let number = |value: u16| if count >= 2 { format!("{value:02}") } else { format!("{value}") };
        let part = match (letter, count) {
            ('d', 1 | 2) => number(day),
            ('d', 3) => land.one(ShortDays, weekday).into(),
            ('d', _) => land.one(Days, weekday).into(),
            ('M', 1 | 2) => number(month),
            ('M', 3) => land.one(ShortMonths, at).into(),
            ('M', _) => land.one(if after_day || day_follows(&rest[count..]) { MonthsOfDay } else { Months }, at).into(),
            ('y', 1 | 2) => number(year % 100),
            ('y', _) => format!("{year:04}"),
            ('H', _) => number(hour),
            ('h', _) => number((hour + 11) % 12 + 1),
            ('m', _) => number(minute),
            ('s', _) => number(second),
            // Bei 24 Stunden schreibt man das hier nicht, das Zeitalter nie.
            ('t', _) if !land.is_own || twelve() => {
                let half = land.get(if hour < 12 { Morning } else { Evening });
                if count == 1 { short(half, 1) } else { half.into() }
            }
            ('t' | 'g', _) => String::new(),
            _ => rest[..letter.len_utf8() * count].into(),
        };
        if matches!(letter, 'd' | 'M' | 'y' | 'g') {
            after_day = letter == 'd' && count < 3;
        }
        result += &part;
        rest = &rest[letter.len_utf8() * count..];
    }
    result
}
/// Kommt als Nächstes der Tag des Monats? Ein weiterer ausgeschriebener Monat davor zählt nicht, so hält es Windows.
fn day_follows(picture: &str) -> bool {
    let picture = without_words(picture);
    let mut rest = picture.as_str();
    while let Some(at) = rest.find(['d', 'M', 'y', 'g']) {
        rest = &rest[at..];
        let letter = rest.as_bytes()[0];
        let count = rest.bytes().take_while(|&c| c == letter).count();
        if letter != b'M' || count < 4 {
            return letter == b'd' && count < 3;
        }
        rest = &rest[count..];
    }
    false
}
unsafe fn picture(land: &Land, time: *const [u16; 8], given: Option<String>, usual: &str) -> String {
    let parts = if time.is_null() {
        let mut now = [0; 8];
        time::GetLocalTime(&mut now);
        now
    } else {
        time.read()
    };
    fill(land, parts, given.as_deref().unwrap_or(usual))
}
/// LOCALE_NOUSEROVERRIDE
const PLAIN: u32 = 0x8000_0000;
fn date_picture(land: &Land, flags: u32) -> String {
    // DATE_LONGDATE, DATE_YEARMONTH, DATE_MONTHDAY
    let field = match flags & (2 | 8 | 0x80) {
        2 => LongDate,
        8 => Month,
        0x80 => Day,
        _ => ShortDate,
    };
    land.get(field).into()
}
fn time_picture(land: &Land, flags: u32) -> String {
    let own = land.is_own && flags & PLAIN == 0;
    let mut picture = String::from(if own && twelve() { "h:mm:ss tt" } else { land.get(LongTime) });
    // Ohne Minuten, ohne Sekunden: weg mit dem, was dazwischen steht. TIME_FORCE24HOURFORMAT gilt immer.
    if flags & 3 != 0 {
        let from = if flags & 1 != 0 { "mm" } else { "ss" };
        if let (Some(start), Some(end)) = (picture.find(from), picture.rfind("ss")) {
            let start = picture[..start].rfind(['h', 'H', 'm']).map_or(start, |at| at + 1);
            picture.replace_range(start..end + 2, "");
        }
    }
    if flags & 8 != 0 {
        picture = picture.replace('h', "H");
    }
    // Die Hälfte des Tages bleibt bei anderen Ländern auch mit 24 Stunden stehen, wie bei Windows.
    if flags & 4 != 0 || own && flags & 8 != 0 {
        picture = String::from(picture.replace("tt", "").trim());
    }
    picture
}
unsafe fn result<T: Copy + Default>(text: &[T], buffer: *mut T, size: i32) -> i32 {
    if size != 0 && size as usize <= text.len() {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    give(text, buffer, size as u32);
    text.len() as i32 + 1
}
unsafe fn given_w(text: *const u16) -> Option<String> {
    (!text.is_null()).then(|| text::from_utf16(text::slice(text)).collect())
}
unsafe fn given_a(text: *const u8) -> Option<String> {
    (!text.is_null()).then(|| text::from_utf8(text::slice(text)).collect())
}
macro_rules! formats {
    ($($wide:ident $extended:ident($($more:ident)?) $narrow:ident $write:ident $usual:ident;)*) => { $(
        unsafe fn $write(land: Option<Land>, flags: u32, time: *const [u16; 8], format: *const u16, buffer: *mut u16, size: i32) -> i32 {
            let Some(land) = land else { return fail(ERROR_INVALID_PARAMETER) };
            let text: Vec<u16> = picture(&land, time, given_w(format), &$usual(&land, flags)).encode_utf16().collect();
            result(&text, buffer, size)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $wide(locale: u32, flags: u32, time: *const [u16; 8], format: *const u16,
            buffer: *mut u16, size: i32) -> i32 {
            $write(Land::of(locale), flags, time, format, buffer, size)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $extended(locale: *const u16, flags: u32, time: *const [u16; 8],
            format: *const u16, buffer: *mut u16, size: i32 $(, $more: *const u16)?) -> i32 {
            $write(Land::with_name(locale), flags, time, format, buffer, size)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $narrow(locale: u32, flags: u32, time: *const [u16; 8], format: *const u8,
            buffer: *mut u8, size: i32) -> i32 {
            let Some(land) = Land::of(locale) else { return fail(ERROR_INVALID_PARAMETER) };
            result(picture(&land, time, given_a(format), &$usual(&land, flags)).as_bytes(), buffer, size)
        }
    )* };
}
formats! {
    GetDateFormatW GetDateFormatEx(_calendar) GetDateFormatA write_date date_picture;
    GetTimeFormatW GetTimeFormatEx() GetTimeFormatA write_time time_picture;
}
#[bridge::export]
pub extern "system" fn GetSystemDefaultLangID() -> u16 {
    0x407
}
#[bridge::export]
pub extern "system" fn GetUserDefaultUILanguage() -> u16 {
    0x407
}
#[bridge::export]
pub extern "system" fn GetSystemDefaultUILanguage() -> u16 {
    0x407
}
#[bridge::export]
pub unsafe extern "system" fn EnumSystemLocalesW(work: extern "system" fn(*const u16) -> i32, _flags: u32) -> i32 {
    for (id, _) in language::all() {
        let name: Vec<u16> = format!("{id:08x}\0").encode_utf16().collect();
        if work(name.as_ptr()) == 0 {
            break;
        }
    }
    1
}

#[bridge::export]
pub unsafe extern "system" fn EnumSystemLocalesEx(work: extern "system" fn(*const u16, u32, Word) -> i32, flags: u32, value: Word, reserved: u64) -> i32 {
    // LOCALE_WINDOWS, LOCALE_NEUTRALDATA (nur die Sprache), LOCALE_SPECIFICDATA (mit Land)
    const WINDOWS: u32 = 1;
    const NEUTRAL: u32 = 0x10;
    const SPECIFIC: u32 = 0x20;
    if reserved != 0 || flags & 8 != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    // Die ohne Namen meldet Windows mit Land, zählt sie beim Suchen aber zu denen ohne.
    for (name, found, listed) in [("\0", SPECIFIC, NEUTRAL), ("de\0", NEUTRAL, NEUTRAL), ("de-DE\0", SPECIFIC, SPECIFIC)] {
        if flags != 0 && flags & (WINDOWS | listed) == 0 {
            continue;
        }
        let name: Vec<u16> = name.encode_utf16().collect();
        if work(name.as_ptr(), WINDOWS | found, value) == 0 {
            break;
        }
    }
    1
}
/// Programme aus dem Store haben einen Paketnamen, unsere nicht.
#[bridge::export]
pub extern "system" fn GetCurrentPackageFullName(_length: *mut u32, _name: *mut u16) -> u32 {
    15700 // APPMODEL_ERROR_NO_PACKAGE
}
#[bridge::export]
pub extern "system" fn GetCurrentPackageFamilyName(_length: *mut u32, _name: *mut u16) -> u32 {
    15700
}
#[bridge::export]
pub extern "system" fn GetCurrentPackagePath(_length: *mut u32, _path: *mut u16) -> u32 {
    15700
}
#[bridge::export]
pub extern "system" fn GetCurrentPackageId(_length: *mut u32, _id: *mut u8) -> u32 {
    15700
}
#[bridge::export]
pub extern "system" fn GetCurrentApplicationUserModelId(_length: *mut u32, _name: *mut u16) -> u32 {
    15703 // APPMODEL_ERROR_NO_APPLICATION
}
#[bridge::export]
pub extern "system" fn DebugBreak() {
    unsafe { core::arch::asm!("int3") }
}

/// CONSOLE_SCREEN_BUFFER_INFO: Größe, Stelle, Farbe, Ausschnitt, größter Ausschnitt
#[bridge::export]
pub unsafe extern "system" fn GetConsoleScreenBufferInfo(handle: u64, info: *mut [i16; 11]) -> i32 {
    let Some(state) = console::control(handle, nt::console::KEEP) else { return 0 };
    let [_, width, height, x, y, _] = state.map(|value| value as i16);
    info.write([width, height, x, y, console::colors(), 0, 0, width - 1, height - 1, width, height]);
    1
}
/// Wie ein Windows Pro. Vor Vista gab es die Frage noch nicht.
#[bridge::export]
pub unsafe extern "system" fn GetProductInfo(major: u32, _minor: u32, _pack: u32, _pack_minor: u32, kind: *mut u32) -> i32 {
    const PROFESSIONAL: u32 = 0x30;
    if kind.is_null() {
        return 0;
    }
    kind.write(if major < 6 { 0 } else { PROFESSIONAL });
    (major >= 6).into()
}

// Umleitung der Ordner für 32-Bit-Programme, siehe `file::redirect`

/// Frei im TEB: Dort merkt sich jeder Thread, ob er gerade ohne Umleitung arbeitet.
#[cfg(target_pointer_width = "32")]
const REDIRECTION_OFF: u64 = 0xf74;
#[cfg(target_pointer_width = "32")]
pub fn sees_everything() -> bool {
    unsafe { base::thread_field::<u32>(REDIRECTION_OFF).read() != 0 }
}
#[bridge::export]
pub unsafe extern "system" fn Wow64DisableWow64FsRedirection(old: *mut nt::Word) -> i32 {
    #[cfg(target_pointer_width = "32")]
    {
        let place = base::thread_field::<u32>(REDIRECTION_OFF);
        if old.is_null() {
            return fail(ERROR_INVALID_PARAMETER);
        }
        old.write(place.replace(1));
        1
    }
    #[cfg(target_pointer_width = "64")]
    {
        let _ = old;
        fail(1) // ERROR_INVALID_FUNCTION
    }
}
#[bridge::export]
pub unsafe extern "system" fn Wow64RevertWow64FsRedirection(old: u64) -> i32 {
    #[cfg(target_pointer_width = "32")]
    {
        base::thread_field::<u32>(REDIRECTION_OFF).write(old as u32);
        1
    }
    #[cfg(target_pointer_width = "64")]
    {
        let _ = old;
        fail(1)
    }
}
#[bridge::export]
pub unsafe extern "system" fn Wow64EnableWow64FsRedirection(on: u8) -> u8 {
    #[cfg(target_pointer_width = "32")]
    {
        base::thread_field::<u32>(REDIRECTION_OFF).write(u32::from(on == 0));
        1
    }
    #[cfg(target_pointer_width = "64")]
    {
        let _ = on;
        fail(1) as u8
    }
}
/// Gestartet wird NyuOS immer von UEFI.
#[bridge::export]
pub unsafe extern "system" fn GetFirmwareType(kind: *mut u32) -> i32 {
    const UEFI: u32 = 2;
    if kind.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    kind.write(UEFI);
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetMaximumProcessorCount(group: u16) -> u32 {
    GetActiveProcessorCount(group)
}
/// Pakete gibt es bei uns noch nicht, also auch keins mit diesem Namen.
#[bridge::export]
pub unsafe extern "system" fn GetPackagePathByFullName(name: *const u16, length: *mut u32, _path: *mut u16) -> u32 {
    if name.is_null() || length.is_null() { ERROR_INVALID_PARAMETER } else { 1168 } // ERROR_NOT_FOUND
}
/// Sonst nur Makros, aber viele Programme für .NET rufen sie unter diesem Namen.
#[bridge::export]
pub unsafe extern "system" fn RtlMoveMemory(target: *mut u8, source: *const u8, length: usize) {
    core::ptr::copy(source, target, length);
}
#[bridge::export]
pub unsafe extern "system" fn RtlFillMemory(target: *mut u8, length: usize, value: u8) {
    core::ptr::write_bytes(target, value, length);
}
#[bridge::export]
pub unsafe extern "system" fn RtlZeroMemory(target: *mut u8, length: usize) {
    core::ptr::write_bytes(target, 0, length);
}
