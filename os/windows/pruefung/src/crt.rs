// SPDX-License-Identifier: GPL-2.0-or-later
//! Die C-Bibliothek `msvcrt`.
use crate::{api::*, say, Random};
use alloc::{string::String, vec::Vec};
use core::{ffi::CStr, ptr::{null, null_mut}};

type File = *mut u8;
#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn sprintf(buffer: *mut u8, format: *const i8, ...) -> i32;
    fn _snprintf(buffer: *mut u8, size: usize, format: *const i8, ...) -> i32;
    fn printf(format: *const i8, ...) -> i32;
    fn strtol(text: *const i8, end: *mut *const i8, base: i32) -> i32;
    fn strtoul(text: *const i8, end: *mut *const i8, base: i32) -> u32;
    fn strtod(text: *const i8, end: *mut *const i8) -> f64;
    fn strtok(text: *mut u8, separators: *const i8) -> *mut i8;
    fn strncpy(to: *mut u8, from: *const i8, count: usize) -> *mut u8;
    fn strstr(text: *const i8, wanted: *const i8) -> *const i8;
    fn strrchr(text: *const i8, wanted: i32) -> *const i8;
    fn _stricmp(a: *const i8, b: *const i8) -> i32;
    fn qsort(start: *mut u32, count: usize, size: usize, order: unsafe extern "C" fn(*const u32, *const u32) -> i32);
    fn bsearch(key: *const u32, start: *const u32, count: usize, size: usize,
        order: unsafe extern "C" fn(*const u32, *const u32) -> i32) -> *const u32;
    fn _errno() -> *mut i32;
    fn malloc(size: usize) -> *mut u8;
    fn calloc(count: usize, size: usize) -> *mut u8;
    fn realloc(pointer: *mut u8, size: usize) -> *mut u8;
    fn free(pointer: *mut u8);
    fn _aligned_malloc(size: usize, align: usize) -> *mut u8;
    fn _aligned_free(pointer: *mut u8);
    fn fopen(name: *const i8, mode: *const i8) -> File;
    fn fclose(file: File) -> i32;
    fn fprintf(file: File, format: *const i8, ...) -> i32;
    fn fwrite(from: *const u8, size: usize, count: usize, file: File) -> usize;
    fn remove(name: *const i8) -> i32;
    fn rename(from: *const i8, to: *const i8) -> i32;
    fn _mkdir(name: *const i8) -> i32;
    fn _rmdir(name: *const i8) -> i32;
    fn fread(target: *mut u8, size: usize, count: usize, file: File) -> usize;
    fn fgets(target: *mut u8, size: i32, file: File) -> *mut u8;
    fn fgetc(file: File) -> i32;
    fn ungetc(c: i32, file: File) -> i32;
    fn fputc(c: i32, file: File) -> i32;
    fn feof(file: File) -> i32;
    fn ftell(file: File) -> i32;
    fn fseek(file: File, distance: i32, from: i32) -> i32;
    fn fflush(file: File) -> i32;
    fn __iob_func() -> File;
    fn _setmode(file: i32, mode: i32) -> i32;
    fn _isatty(file: i32) -> i32;
    fn __getmainargs(argc: *mut i32, argv: *mut *mut *mut i8, environment: *mut *mut *mut i8, wildcards: i32,
        start: *mut u32) -> i32;
    fn _onexit(work: unsafe extern "C" fn() -> i32) -> usize;
    fn exit(code: i32) -> !;
    fn _mktime64(parts: *mut [i32; 9]) -> nt::FullSigned;
    fn _mkgmtime64(parts: *mut [i32; 9]) -> nt::FullSigned;
    fn _localtime64(time: *const i64) -> *const [i32; 9];
    fn strftime(to: *mut u8, room: usize, format: *const u8, parts: *const [i32; 9]) -> usize;
    fn _gmtime64(time: *const i64) -> *const [i32; 9];
    fn _setjmp(state: *mut [u128; 16], frame: u64) -> i32;
    fn longjmp(state: *mut [u128; 16], value: i32) -> !;
}

macro_rules! check {
    ($($wanted:literal, $format:literal $(, $value:expr)*;)*) => { $( {
        let mut buffer = [0x55u8; 512];
        let length = sprintf(buffer.as_mut_ptr(), $format.as_ptr() $(, $value)*);
        let text = CStr::from_bytes_until_nul(&buffer).unwrap().to_str().unwrap();
        assert!(text == $wanted && length as usize == text.len(), "{:?}: {text:?} statt {:?}", $format, $wanted);
    } )* };
}

pub unsafe extern "C" fn by_value(a: *const u32, b: *const u32) -> i32 {
    a.read().cmp(&b.read()) as i32
}
unsafe extern "C" fn at_exit() -> i32 {
    printf(c"Ende: %s".as_ptr(), c"ohne Zeilenende".as_ptr());
    0
}

#[repr(align(16))]
struct Jump([u128; 16]);
#[inline(never)]
unsafe fn jump_out(state: *mut [u128; 16]) {
    longjmp(state, 5);
}

unsafe fn writing() {
    let name = c"gepr\u{fc}ft.txt".as_ptr();
    let read = |mode: &CStr| {
        let file = fopen(name, mode.as_ptr());
        let mut buffer = [0u8; 100];
        let used = fread(buffer.as_mut_ptr(), 1, 100, file);
        assert!(fclose(file) == 0);
        buffer[..used].to_vec()
    };
    let file = fopen(name, c"w".as_ptr());
    assert!(!file.is_null() && fprintf(file, c"Zeile %d\n".as_ptr(), 1) == 8 && fclose(file) == 0);
    assert!(read(c"rb") == b"Zeile 1\r\n" && read(c"r") == b"Zeile 1\n");
    let file = fopen(name, c"r+b".as_ptr());
    assert!(fgetc(file) == 'Z' as i32 && fseek(file, 6, 0) == 0 && fputc('2' as i32, file) == '2' as i32);
    assert!(fclose(file) == 0);
    let file = fopen(name, c"ab".as_ptr());
    assert!(fwrite(c"und das bleibt\n".as_ptr().cast(), 1, 15, file) == 15 && fclose(file) == 0);
    assert!(read(c"rb") == b"Zeile 2\r\nund das bleibt\n");
    // Programs built with MinGW lock an open file themselves, right behind what was public of FILE.
    let files: [File; 4] = core::array::from_fn(|_| fopen(name, c"rb".as_ptr()));
    for file in files {
        let section = file.add(if size_of::<usize>() == 8 { 48 } else { 32 }).cast();
        EnterCriticalSection(section);
        assert!(fgetc(file) == 'Z' as i32);
        LeaveCriticalSection(section);
    }
    assert!(files.into_iter().all(|file| fclose(file) == 0));
    assert!(fopen(name, c"wx".as_ptr()).is_null() && _errno().read() == 17);
    assert!(fopen(c"C:\\Windows\\x".as_ptr(), c"w".as_ptr()).is_null() && _errno().read() == 13);
    assert!(rename(name, c"anders".as_ptr()) == 0 && remove(name) == -1 && _errno().read() == 2);
    assert!(rename(c"anders".as_ptr(), name) == 0 && _mkdir(c"Ordner".as_ptr()) == 0 && _rmdir(c"Ordner".as_ptr()) == 0);
}

pub unsafe fn run() {
    writing();
    let text = c"Text".as_ptr();
    check! {
        "42|-42|  42|42  |0042|+42| 42", c"%d|%d|%4d|%-4d|%04d|%+d|% d", 42, -42, 42, 42, 42, 42, 42;
        "4294967295|ffffffff|FF|0xff|377|0377", c"%u|%x|%X|%#x|%o|%#o", -1i32, -1i32, 255, 255, 255, 255;
        "-9223372036854775808 18446744073709551615", c"%lld %I64u", i64::MIN, u64::MAX;
        "123456789012345 7", c"%I64d %d", 123_456_789_012_345i64, 7;
        "255 255 65535 -1", c"%hhd %hhu %hu %hd", 255, 255, 65535, 65535;
        "-1", c"%ld", 0xffff_ffffu64;
        "  007|007  |", c"%5.3d|%-5.3d|%.0d", 7, 7, 0;
        "Text|  Text|Text  |Te|   Te", c"%s|%6s|%-6s|%.2s|%5.2s", text, text, text, text, text;
        "(null) A   B%", c"%s %c%4c%%", null::<u8>(), 65, 66;
        "   7|7   |0.50", c"%*d|%*d|%.*f", 4, 7, -4, 7, 2, 0.5f64;
        "3.141593 3.14 3 3. -0.000000", c"%f %.2f %.0f %#.0f %f", 3.14159265f64, 3.14159265f64, 3.14f64, 3.14f64, -0.0f64;
        "0.1000000000000000100000000000000000", c"%.34f", 0.1f64;
        "1.500000e+000 1.5E-010 1e+100", c"%e %.1E %.0e", 1.5f64, 1.5e-10f64, 1e100f64;
        "100000 1e+006 0.0001 1e-005 0.5 0.50000", c"%g %g %g %g %g %#.5g", 1e5f64, 1e6f64, 1e-4f64, 1e-5f64, 0.5f64, 0.5f64;
        "0002.500|  +2.5|2.5   |", c"%08.3f|%+6.1f|%-6.1f|", 2.5f64, 2.5f64, 2.5f64;
        "3 4 0.13", c"%.0f %.0f %.2f", 2.5f64, 3.5f64, 0.125f64;
        "1.#INF00 -1.#INF00 1.#QNAN0", c"%f %f %5f", f64::INFINITY, f64::NEG_INFINITY, f64::NAN;
        "Grüße Grü", c"%ls %.4ls", [71u16, 114, 252, 223, 101, 0].as_ptr(), [71u16, 114, 252, 223, 101, 0].as_ptr();
        "1 2 3 4 5 6 7.5 8", c"%d %d %d %d %d %d %.1f %s", 1, 2, 3, 4, 5, 6, 7.5f64, c"8".as_ptr();
    }
    #[cfg(target_pointer_width = "64")]
    check! {
        "123456789012345 123456789012345", c"%zu %Id", 123_456_789_012_345i64, 123_456_789_012_345i64;
        "00000000DEADBEEF", c"%p", 0xdead_beefu64;
    }
    #[cfg(target_pointer_width = "32")]
    check! {
        "4000000000 -7 7 -1", c"%zu %Id %d %jd", 4_000_000_000u32, -7, 7, -1i64;
        "DEADBEEF", c"%p", 0xdead_beefu32;
    }
    let mut small = [0x55u8; 8];
    assert!(_snprintf(small.as_mut_ptr(), 4, c"%s".as_ptr(), c"abc".as_ptr()) == 3 && &small[..5] == b"abc\0U");
    assert!(_snprintf(small.as_mut_ptr(), 4, c"%s".as_ptr(), c"abcdef".as_ptr()) == -1 && &small[..5] == b"abcdU");
    assert!(sprintf(small.as_mut_ptr(), c"%n".as_ptr(), small.as_ptr()) == -1);
    say!("printf: OK");

    let mut end = null();
    let number = c"  -0x1Fz".as_ptr();
    assert!(strtol(number, &mut end, 0) == -31 && end == number.add(7));
    assert!(strtol(c"0778".as_ptr(), &mut end, 0) == 63 && strtol(c"zz".as_ptr(), &mut end, 36) == 1295);
    *_errno() = 0;
    assert!(strtol(c"2147483648".as_ptr(), null_mut(), 10) == i32::MAX && *_errno() == 34);
    *_errno() = 0;
    assert!(strtol(c"-2147483648".as_ptr(), null_mut(), 10) == i32::MIN && *_errno() == 0);
    assert!(strtol(c"-99999999999999999999".as_ptr(), null_mut(), 10) == i32::MIN && *_errno() == 34);
    assert!(strtoul(c"-1".as_ptr(), null_mut(), 10) == u32::MAX);
    assert!(strtoul(c"4294967296".as_ptr(), null_mut(), 10) == u32::MAX);
    let number = c" -12.5e-1x".as_ptr();
    assert!(strtod(number, &mut end) == -1.25 && end == number.add(9));
    let number = c"5e+".as_ptr();
    assert!(strtod(number, &mut end) == 5.0 && end == number.add(1));
    assert!(strtod(c".".as_ptr(), &mut end) == 0.0 && strtod(c".5".as_ptr(), &mut end) == 0.5);

    let mut words = *b",,eins, zwei;;drei\0";
    let next = |start| {
        let word = strtok(start, c",; ".as_ptr());
        if word.is_null() { "" } else { CStr::from_ptr(word).to_str().unwrap() }
    };
    assert!([next(words.as_mut_ptr()), next(null_mut()), next(null_mut()), next(null_mut())] == ["eins", "zwei", "drei", ""]);
    let mut field = [9u8; 6];
    strncpy(field.as_mut_ptr(), c"ab".as_ptr(), 5);
    assert!(field == [97, 98, 0, 0, 0, 9]);
    let path = c"C:\\a\\b.txt".as_ptr();
    assert!(strrchr(path, 92) == path.add(4) && strstr(path, c"b.t".as_ptr()) == path.add(5));
    assert!(strstr(path, c"zz".as_ptr()).is_null() && _stricmp(c"ABc".as_ptr(), c"abD".as_ptr()) < 0);

    let mut random = Random(7);
    for count in [0, 1, 2, 3, 100, 5000] {
        let mut numbers: Vec<u32> = (0..count).map(|_| random.below(3000) as u32).collect();
        let mut sorted = numbers.clone();
        sorted.sort_unstable();
        qsort(numbers.as_mut_ptr(), count, 4, by_value);
        assert!(numbers == sorted);
        if count > 3 {
            let found = bsearch(&sorted[count / 2], numbers.as_ptr(), count, 4, by_value);
            assert!(*found == sorted[count / 2] && bsearch(&9999, numbers.as_ptr(), count, 4, by_value).is_null());
        }
    }
    // Der Übersetzer kennt diese Namen und würde die Vergleiche sonst wegrechnen.
    use core::hint::black_box;
    let block = black_box(realloc(black_box(malloc(10)), 100_000));
    assert!(!block.is_null() && black_box(realloc(block, 0)).is_null());
    *_errno() = 0;
    assert!(black_box(calloc(usize::MAX / 2, 3)).is_null() && *_errno() == 12);
    let block = _aligned_malloc(100, 4096);
    assert!(block as usize % 4096 == 0);
    _aligned_free(block);
    free(null_mut());
    say!("Texte: OK");

    // Textmodus: aus \r\n wird \n, Strg+Z beendet, einzelne \r bleiben.
    let mut line = [0u8; 40];
    let file = fopen(c"C:\\Test\\zeilen.txt".as_ptr(), c"r".as_ptr());
    assert!(!file.is_null());
    let mut read = || {
        let result = fgets(line.as_mut_ptr(), 40, file);
        if result.is_null() { Vec::new() } else { base::text::slice(result).to_vec() }
    };
    assert!(read() == b"eins\n" && ftell(file) == 6);
    assert!(read() == b"zw\rei\n" && read() == b"\n" && read() == b"letzte" && feof(file) != 0 && read() == b"");
    assert!(fseek(file, 6, 0) == 0 && feof(file) == 0 && fgetc(file) == 'z' as i32 && ungetc('Z' as i32, file) == 'Z' as i32);
    assert!(read() == b"Zw\rei\n" && fclose(file) == 0);
    // Zeilenenden genau auf den Grenzen des Puffers
    let file = fopen(c"C:\\Test\\lang.txt".as_ptr(), c"r".as_ptr());
    let mut lines = 0;
    while !fgets(line.as_mut_ptr(), 40, file).is_null() {
        let text = base::text::slice(line.as_ptr());
        assert!(text.len() == lines % 23 + 1 && text.ends_with(b"\n"), "Zeile {lines}: {text:?}");
        lines += 1;
    }
    assert!(lines == 3000 && fclose(file) == 0);
    let file = fopen(c"C:\\Test\\muster.bin".as_ptr(), c"rb".as_ptr());
    let mut bytes = alloc::vec![0u8; 50_000];
    let (mut at, mut random) = (0u32, Random(3));
    while at < 1_000_000 {
        let size = random.below(50_000) as usize;
        assert!(fread(bytes.as_mut_ptr(), 1, size, file) == size);
        let right = |i: u32| (i / 4).wrapping_mul(0x9e37_79b1).to_le_bytes()[i as usize % 4];
        assert!(bytes[..size].iter().zip(at..).all(|(&b, i)| b == right(i)), "falsch ab {at}");
        at += size as u32;
        assert!(ftell(file) == at as i32);
    }
    assert!(fclose(file) == 0);
    *_errno() = 0;
    assert!(fopen(c"C:\\nix".as_ptr(), c"r".as_ptr()).is_null() && *_errno() == 2);
    assert!(fopen(c"C:\\neu".as_ptr(), c"w".as_ptr()).is_null() && *_errno() == 13);
    assert!(_isatty(1) != 0 && _isatty(77) == 0 && *_errno() == 9);
    assert!(_setmode(1, 0x8000) == 0x4000 && _setmode(1, 0x4000) == 0x8000);
    say!("Dateien: OK");

    let time = 951_825_599i64; // 29.2.2000 11:59:59
    let mut parts = _gmtime64(&time).read();
    assert!(parts == [59, 59, 11, 29, 1, 100, 2, 59, 0], "{parts:?}");
    assert!(_mkgmtime64(&mut parts) == time);
    let mut parts = [0, 0, 0, 32, 12, 99, 0, 0, 0]; // 32.13.1999, in Deutschland eine Stunde vor UTC
    assert!(_mktime64(&mut parts) == 949_359_600 && parts[3..6] == [1, 1, 100]);
    // Sommerzeit vom 29.3. bis 25.10.2026, jeweils ab 1 Uhr UTC. Danach: Stunde, Sommerzeit, zurück
    for (time, hour, summer) in [(1_774_745_999i64, 1, 0), (1_774_746_000, 3, 1), (1_792_889_999, 2, 1), (1_792_890_000, 2, 0)] {
        let mut parts = _localtime64(&time).read();
        assert!((parts[2], parts[8]) == (hour, summer), "{parts:?}");
        assert!(_mktime64(&mut parts) == time, "{parts:?}");
    }
    let mut parts = [0, 0, 12, 1, 6, 126, 0, 0, -1]; // 1.7.2026, ohne Angabe zur Sommerzeit
    assert!(_mktime64(&mut parts) == 1_782_900_000 && parts[8] == 1);
    let mut text = [0u8; 60];
    let length = strftime(text.as_mut_ptr(), 60, c"%H %z".as_ptr().cast(), &parts);
    assert!(&text[..length] == b"12 +0200");

    let mut state = Jump([0; 16]);
    let value = _setjmp(&mut state.0, 0);
    if value == 0 {
        jump_out(&mut state.0);
    }
    assert!(value == 5);

    // Befehlszeile: siehe windows.rs im Kernel
    let (mut count, mut list, mut environment) = (0, null_mut(), null_mut());
    __getmainargs(&mut count, &mut list, &mut environment, 0, &mut 0);
    assert!(count == 2 && CStr::from_ptr(*list.add(1)) == c"crt" && (*list.add(2)).is_null());
    assert!(!(*environment).is_null());

    _onexit(at_exit);
    say!("crt: OK");
    exit(0);
}

/// Gibt jede eingegebene Zeile und jeden Parameter zurück, bis die Eingabe endet.
/// Verdeckt lesen, dann einzelne Tasten bis q. `test_console` tippt und vergleicht.
pub unsafe fn keys() {
    let input = GetStdHandle(-10i32 as u32);
    let (mut units, mut used, mut mode) = ([0u16; 200], 0, 0);
    // Keys as sequences may be wished for with lines too.
    assert!(SetConsoleMode(input, 0x207) == 1 && GetConsoleMode(input, &mut mode) == 1 && mode == 0x207);
    assert!(SetConsoleMode(input, 4) == 0 && SetConsoleMode(input, 3) == 1 && GetConsoleMode(input, &mut mode) == 1 && mode == 3);
    assert!(ReadConsoleW(input, units.as_mut_ptr(), 200, &mut used, 0) == 1);
    printf(c"Verdeckt: %ls".as_ptr(), units.as_ptr());
    assert!(SetConsoleMode(input, 0x200) == 1);
    printf(c"Tasten:".as_ptr());
    while units[0] != 'q' as u16 {
        assert!(ReadConsoleW(input, units.as_mut_ptr(), 1, &mut used, 0) == 1 && used == 1);
        let end = if units[0] == 'q' as u16 { c"\n" } else { c"" };
        printf(c" %x%s".as_ptr(), u32::from(units[0]), end.as_ptr());
    }
    assert!(SetConsoleMode(input, 7) == 1);
    fflush(null_mut());
}
#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn _getch() -> i32;
    fn _getwch() -> u16;
    fn _kbhit() -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn GetNumberOfConsoleInputEvents(handle: u64, count: *mut u32) -> i32;
    fn ReadConsoleInputW(handle: u64, records: *mut [u16; 10], length: u32, count: *mut u32) -> i32;
    fn PeekConsoleInputW(handle: u64, records: *mut [u16; 10], length: u32, count: *mut u32) -> i32;
    fn WriteConsoleInputW(handle: u64, records: *const [u16; 10], length: u32, count: *mut u32) -> i32;
    fn FlushConsoleInputBuffer(handle: u64) -> i32;
    fn GetConsoleCursorInfo(handle: u64, info: *mut [u32; 2]) -> i32;
    fn SetConsoleCursorInfo(handle: u64, info: *const [u32; 2]) -> i32;
    fn SetConsoleTitleW(title: *const u16) -> i32;
    fn GetConsoleTitleW(title: *mut u16, length: u32) -> u32;
    fn GetConsoleWindow() -> nt::Word;
    fn GetConsoleProcessList(list: *mut u32, length: u32) -> u32;
    fn GetCurrentProcessId() -> u32;
}
/// Tasten einzeln holen, darauf warten und sich selbst welche hineinlegen. `test_console` drückt dazu. Die Ausgabe geht in eine Datei,
/// die Konsole muss es also selbst öffnen.
pub unsafe fn strokes() {
    let [input, output] = [("CONIN$", 0xc000_0000), ("CONOUT$", 0xc000_0000)].map(|(name, access)| CreateFileW(crate::wide(name).as_ptr(), access, 3, 0, 3, 0, 0));
    assert!(input != u64::MAX && output != u64::MAX && input != output);
    let (mut count, mut records) = (0, [[0u16; 10]; 32]);
    assert!(GetNumberOfConsoleInputEvents(output, &mut count) == 0 && GetLastError() == 6);
    assert!(GetNumberOfConsoleInputEvents(input, &mut count) == 1 && count == 0);
    assert!(PeekConsoleInputW(input, records.as_mut_ptr(), 32, &mut count) == 1 && count == 0);
    // Schreibstelle und Titel
    let mut cursor = [0; 2];
    assert!(GetConsoleCursorInfo(input, &mut cursor) == 0 && GetLastError() == 6);
    assert!(GetConsoleCursorInfo(output, &mut cursor) == 1 && cursor == [25, 1]);
    assert!(SetConsoleCursorInfo(output, &[0, 1]) == 0 && GetLastError() == 87 && SetConsoleCursorInfo(output, &[101, 1]) == 0);
    for wanted in [[100, 0], [30, 1]] {
        assert!(SetConsoleCursorInfo(output, &wanted) == 1 && GetConsoleCursorInfo(output, &mut cursor) == 1 && cursor == wanted);
    }
    let mut title = [0xffffu16; 8];
    assert!(SetConsoleTitleW(crate::wide("Tastenprobe").as_ptr()) == 1);
    assert!(GetConsoleTitleW(title.as_mut_ptr(), 8) == 7 && String::from_utf16_lossy(&title) == "Tastenp\0");
    // Which console this is and who is in it: at least the shell and this program, the newest first
    let mut company = [0u32; 32];
    let all = GetConsoleProcessList(company.as_mut_ptr(), 32);
    assert!((2..=32).contains(&all) && company[0] == GetCurrentProcessId() && GetConsoleWindow() != 0);
    company = [7; 32];
    assert!(GetConsoleProcessList(company.as_mut_ptr(), 1) == all && company == [7; 32]);
    assert!(GetConsoleProcessList(company.as_mut_ptr(), 0) == 0 && GetLastError() == 87);
    // Solange nichts getippt ist, wartet man vergeblich.
    assert!(SetConsoleMode(input, 8) == 1 && WaitForSingleObject(input, 30) == 258);
    // Wüsste der Übersetzer, dass nur ein fester Text kommt, nähme er `puts`, und das fehlt mit 32 Bit beim Binden.
    printf(core::hint::black_box(c"Bereit\n".as_ptr()));
    fflush(null_mut());
    let mut last = 0;
    while last != 'q' as u16 {
        assert!(WaitForSingleObject(input, 15_000) == 0);
        assert!(GetNumberOfConsoleInputEvents(input, &mut count) == 1 && count > 0);
        assert!(ReadConsoleInputW(input, records.as_mut_ptr(), 1, &mut count) == 1 && count == 1);
        let [kind, _, down, _, times, code, scan, unit, held, _] = records[0];
        if kind == 1 {
            assert!(times == 1);
            printf(c"%d %x %x %x %x\n".as_ptr(), u32::from(down), u32::from(code), u32::from(scan), u32::from(unit), u32::from(held));
        }
        last = if down != 0 { unit } else { 0 };
    }
    // Bei `_getch` kommt eine Taste ohne Zeichen in zwei Teilen.
    while _kbhit() == 0 {}
    let first = _getch();
    assert!(_kbhit() == 1);
    printf(c"getch %x %x".as_ptr(), first, _getch());
    printf(c" %x".as_ptr(), u32::from(_getwch()));
    let (first, second) = (_getch(), _getch());
    printf(c" %x %x\n".as_ptr(), first, second);
    // Was es sich selbst hineinlegt, liest es als Zeile.
    assert!(SetConsoleMode(input, 7) == 1 && FlushConsoleInputBuffer(input) == 1);
    let key = |down: u16, unit: u16| [1, 0, down, 0, 1, 0, 0, unit, 0, 0];
    let own = [key(1, 'o' as u16), key(0, 'o' as u16), key(1, 'k' as u16), key(1, 13), key(0, 13)];
    assert!(WriteConsoleInputW(input, own.as_ptr(), 5, &mut count) == 1 && count == 5);
    let mut units = [0u16; 20];
    assert!(ReadConsoleW(input, units.as_mut_ptr(), 20, &mut count, 0) == 1 && count == 4 && units[..5] == [111, 107, 13, 10, 0]);
    // Liegen Gebliebenes darf die Eingabezeile danach nicht ausführen.
    let evil: Vec<_> = "echo falsch> ka.txt\r".encode_utf16().map(|unit| key(1, unit)).collect();
    assert!(WriteConsoleInputW(input, evil.as_ptr(), evil.len() as u32, &mut count) == 1);
    printf(core::hint::black_box(c"Fertig\n".as_ptr()));
    fflush(null_mut());
}
pub unsafe fn echo() {
    let mut line = [0u8; 200];
    let input = __iob_func();
    // Aus einer Datei gelesen ist es keine Konsole, das müssen beide gleich sehen.
    assert!((_isatty(0) != 0) == (GetConsoleMode(GetStdHandle(-10i32 as u32), &mut 0) == 1));
    while !fgets(line.as_mut_ptr(), 200, input).is_null() {
        printf(c"Gelesen: %s".as_ptr(), line.as_ptr());
    }
    fputc('!' as i32, input.add(if cfg!(target_pointer_width = "64") { 48 } else { 32 }));
    fflush(null_mut());
    say!("\nEingabe zu Ende");
}
