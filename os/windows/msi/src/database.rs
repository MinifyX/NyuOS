// SPDX-License-Identifier: GPL-2.0-or-later
//! Datenbanken, Abfragen und die Zusammenfassung
use crate::{both, files, handles::{self, add_record, call, with_record, Item, LAST, STORE}, put};
use alloc::{format, rc::Rc, string::String, vec::Vec};
use client::letters::Letters;
use core::cell::RefCell;
use msikern::{calls::{Answer, Op, Shared}, code, exchange, summary::Summary, transform, Database, Fault, Mode};
use verbund::Size;

/// Größer ist keine Textdatei mit einer Tabelle.
const MOST_TEXT: u64 = 1 << 28;

fn shared(handle: u32) -> Option<Shared> {
    handles::database(handle)
}
fn new_handle(answer: Answer, target: *mut u32) -> u32 {
    if answer.code == code::SUCCESS {
        unsafe { target.write(answer.handle) };
    }
    answer.code
}
/// Merkt sich, was schiefging.
fn told<T>(done: Result<T, Fault>) -> Result<T, u32> {
    done.map_err(|fault| {
        let answer = Answer::from(fault);
        *LAST.lock() = answer.record;
        answer.code
    })
}
fn code_of(done: Result<(), u32>) -> u32 {
    done.err().unwrap_or(code::SUCCESS)
}

/// Öffnet ein Paket. Ein Weg dahinter statt einer Zahl heißt: Änderungen kommen in eine neue Datei.
pub fn open(path: &str, mode: Mode) -> Result<Database, u32> {
    let access = if mode == Mode::Read { files::READ } else { files::READ | files::WRITE };
    let source = files::source(path, access, files::OPEN).map_err(|error| if error == 2 || error == 3 { code::OPEN_FAILED } else { error })?;
    let mut head = [0; verbund::HEAD];
    if !source.read(0, &mut head).is_ok_and(|count| verbund::is_one(&head[..count])) {
        return Err(code::OPEN_FAILED);
    }
    told(Database::open(source, path, mode))
}
fn create(path: &str, database: &mut Database) -> Result<(), u32> {
    let target = files::source(path, files::READ | files::WRITE, files::CREATE).map_err(|_| code::OPEN_FAILED)?;
    told(database.save_as(target, Size::Large))
}
unsafe fn open_database(letters: Letters, path: *const u8, mode: u64, target: *mut u32) -> u32 {
    let Some(path) = letters.read(path, None).filter(|_| !target.is_null()) else { return code::INVALID_PARAMETER };
    let path = files::full(&path);
    // MSIDBOPEN_PATCHFILE. Alles ab 0x10000 ist ein Zeiger.
    let mode = if mode > 0xffff { mode } else { mode & !16 };
    let database = match mode {
        0 => open(&path, Mode::Read),
        1 => open(&path, Mode::Transact),
        2 => open(&path, Mode::Direct),
        3 | 4 => {
            let mut new = Database::new(&path, Mode::Transact);
            create(&path, &mut new).map(|()| new)
        }
        5..=0xffff => Err(code::INVALID_PARAMETER),
        name => {
            let Some(new) = letters.read(name as *const u8, None) else { return code::INVALID_PARAMETER };
            open(&path, Mode::Read).and_then(|mut database| {
                create(&files::full(&new), &mut database)?;
                // Meldungen nennen weiter das Vorbild.
                database.mode = Mode::Transact;
                Ok(database)
            })
        }
    };
    match database {
        Ok(database) => {
            let answer = STORE.lock().add_database(Rc::new(RefCell::new(database)));
            new_handle(handles::taken(answer, Item::Own), target)
        }
        Err(code) => {
            target.write(0);
            code
        }
    }
}
unsafe fn open_view(letters: Letters, database: u32, query: *const u8, target: *mut u32) -> u32 {
    let Some(query) = letters.read(query, None).filter(|_| !target.is_null()) else { return code::INVALID_PARAMETER };
    new_handle(call(Op::OpenView, database, &[], &[&query], None), target)
}
#[bridge::export]
pub extern "system" fn MsiViewExecute(view: u32, record: u32) -> u32 {
    let copy = with_record(record, |record| record.clone());
    if record != 0 && copy.is_none() {
        return code::INVALID_HANDLE;
    }
    call(Op::Execute, view, &[], &[], copy).code
}
/// Ein Datensatz aus der Antwort als neues Handle
unsafe fn new_record(answer: Answer, target: *mut u32) -> u32 {
    if target.is_null() {
        return code::INVALID_PARAMETER;
    }
    // Ein falsches Handle lässt das Ziel, wie es ist.
    if answer.code == code::INVALID_HANDLE {
        return answer.code;
    }
    target.write(answer.record.filter(|_| answer.code == code::SUCCESS).map_or(0, add_record));
    answer.code
}
#[bridge::export]
pub unsafe extern "system" fn MsiViewFetch(view: u32, record: *mut u32) -> u32 {
    if record.is_null() {
        return code::INVALID_PARAMETER;
    }
    new_record(call(Op::Fetch, view, &[], &[], None), record)
}
#[bridge::export]
pub unsafe extern "system" fn MsiViewGetColumnInfo(view: u32, kind: i32, record: *mut u32) -> u32 {
    if record.is_null() {
        return code::INVALID_PARAMETER;
    }
    new_record(call(Op::Columns, view, &[kind.into()], &[], None), record)
}
#[bridge::export]
pub extern "system" fn MsiViewModify(view: u32, kind: i32, record: u32) -> u32 {
    let Some(copy) = with_record(record, |record| record.clone()) else { return code::INVALID_HANDLE };
    let answer = call(Op::Modify, view, &[kind.into()], &[], Some(copy));
    if let Some(new) = answer.record.filter(|_| answer.code == code::SUCCESS) {
        with_record(record, |record| *record = new);
    }
    answer.code
}
#[bridge::export]
pub extern "system" fn MsiViewClose(view: u32) -> u32 {
    call(Op::CloseView, view, &[], &[], None).code
}
/// Liefert die Art des Fehlers selbst, -3 bei einer falschen Angabe.
unsafe fn view_error(letters: Letters, view: u32, buffer: *mut u8, size: *mut u32) -> u32 {
    let answer = call(Op::ViewError, view, &[], &[], None);
    if answer.code != code::SUCCESS || size.is_null() {
        return -3i32 as u32;
    }
    match put(letters, &answer.texts[0], buffer, size) {
        code::SUCCESS => answer.numbers[0] as u32,
        _ => -2i32 as u32,
    }
}
#[bridge::export]
pub extern "system" fn MsiDatabaseCommit(database: u32) -> u32 {
    call(Op::Commit, database, &[], &[], None).code
}
#[bridge::export]
pub extern "system" fn MsiGetDatabaseState(database: u32) -> i32 {
    call(Op::State, database, &[], &[], None).numbers.first().map_or(-1, |&state| state as i32)
}
unsafe fn is_persistent(letters: Letters, database: u32, table: *const u8) -> u32 {
    let Some(table) = letters.read(table, None) else { return 2 };
    call(Op::IsPersistent, database, &[], &[&table], None).numbers.first().map_or(3, |&state| state as u32)
}
unsafe fn primary_keys(letters: Letters, database: u32, table: *const u8, record: *mut u32) -> u32 {
    let Some(table) = letters.read(table, None).filter(|_| !record.is_null()) else { return code::INVALID_PARAMETER };
    new_record(call(Op::Keys, database, &[], &[&table], None), record)
}

/// Ein Ordner und ein Name darin
fn join(folder: &str, name: &str) -> String {
    format!("{}\\{name}", folder.trim_end_matches('\\'))
}
/// Namen aus der Datei bleiben in ihrem Ordner.
fn is_plain(name: &str) -> bool {
    !name.contains(['\\', '/', ':']) && name != ".."
}
unsafe fn export(letters: Letters, database: u32, table: *const u8, folder: *const u8, file: *const u8) -> u32 {
    let (Some(table), Some(folder), Some(file)) = (letters.read(table, None), letters.read(folder, None), letters.read(file, None)) else { return code::INVALID_PARAMETER };
    let Some(database) = shared(database) else { return code::INVALID_HANDLE };
    let (data, streams) = match told(exchange::export(&mut database.borrow_mut(), &table)) {
        Ok(all) => all,
        Err(code) => return code,
    };
    if !files::write(&join(&folder, &file), &data) {
        return code::BAD_PATHNAME;
    }
    if streams.is_empty() {
        return code::SUCCESS;
    }
    let inner = join(&folder, &table);
    client::kernel32::CreateDirectoryW(files::wide(&inner).as_ptr(), 0);
    if streams.iter().all(|(name, data)| is_plain(name) && files::write(&join(&inner, name), data)) { code::SUCCESS } else { code::FUNCTION_FAILED }
}
unsafe fn import(letters: Letters, database: u32, folder: *const u8, file: *const u8) -> u32 {
    let (Some(folder), Some(file)) = (letters.read(folder, None), letters.read(file, None)) else { return code::INVALID_PARAMETER };
    let Some(database) = shared(database) else { return code::INVALID_HANDLE };
    let name = database.borrow().name.clone();
    let Some(data) = files::read(&join(&folder, &file), MOST_TEXT) else { return code_of(told(Err(Fault::new(code::FUNCTION_FAILED, 2215, &[&name, &file, ""])))) };
    // Der Ordner mit den Strömen heißt wie die Tabelle, und die steht in der dritten Zeile.
    let line = data.split(|&byte| byte == b'\n').nth(2).unwrap_or_default();
    let words: Vec<String> = line.split(|&byte| byte == b'\t' || byte == b'\r').map(|word| String::from_utf8_lossy(word).into_owned()).collect();
    let table = words.iter().take(2).find(|word| word.parse::<u32>().is_err()).cloned().unwrap_or_default();
    let mut read = |name: &str| if is_plain(name) && is_plain(&table) { files::read(&join(&join(&folder, &table), name), 1 << 30) } else { None };
    // Der Fehler nennt die Zeile.
    let done = exchange::import(&mut database.borrow_mut(), &data, &mut read).map_err(|line| Fault::new(code::FUNCTION_FAILED, 2216, &[&name, &file, &format!("{line}")]));
    code_of(told(done))
}
unsafe fn merge(letters: Letters, database: u32, other: u32, table: *const u8) -> u32 {
    let Some((database, other)) = shared(database).zip(shared(other)).filter(|(one, other)| !Rc::ptr_eq(one, other)) else { return code::INVALID_HANDLE };
    let name = letters.read(table, None);
    let done = transform::merge(&mut database.borrow_mut(), &mut other.borrow_mut());
    let conflicts = match told(done) {
        Ok(conflicts) if conflicts.is_empty() => return code::SUCCESS,
        Ok(conflicts) => conflicts,
        Err(code) => return code,
    };
    if let Some(name) = name {
        let mut database = database.borrow_mut();
        let run = |database: &mut Database, sql: &str, values: &[msikern::Field]| msikern::View::all(database, sql, values).is_ok();
        run(&mut database, &format!("CREATE TABLE `{name}` (`Table` CHAR(255) NOT NULL, `NumRowMergeConflicts` SHORT NOT NULL PRIMARY KEY `Table`)"), &[]);
        for (table, count) in conflicts {
            run(&mut database, &format!("INSERT INTO `{name}` (`Table`, `NumRowMergeConflicts`) VALUES (?, ?)"), &[msikern::Field::text(&table), msikern::Field::Int(count.min(32767) as i32)]);
        }
    }
    code::FUNCTION_FAILED
}
unsafe fn generate(letters: Letters, database: u32, base: u32, path: *const u8, _: i32, _: i32) -> u32 {
    let Some((new, old)) = shared(database).zip(shared(base)) else { return code::INVALID_HANDLE };
    if Rc::ptr_eq(&new, &old) {
        return code::SUCCESS;
    }
    let target = match letters.read(path, None) {
        None => None,
        Some(path) => match files::source(&files::full(&path), files::READ | files::WRITE, files::CREATE) {
            Ok(file) => Some(file),
            Err(_) => return code::CREATE_FAILED,
        },
    };
    let done = transform::generate(&mut new.borrow_mut(), &mut old.borrow_mut(), target);
    // Auch ohne Unterschied meldet Windows keinen Fehler.
    code_of(told(done).map(|_| ()))
}
unsafe fn apply(letters: Letters, database: u32, path: *const u8, errors: i32) -> u32 {
    let Some(path) = letters.read(path, None) else { return code::INVALID_PARAMETER };
    let Some(database) = shared(database) else { return code::INVALID_HANDLE };
    // Mit einem Doppelpunkt davor steckt sie im Paket selbst.
    let transform = match path.strip_prefix(':') {
        Some(name) => told(database.borrow().open_storage(name)),
        None => open(&files::full(&path), Mode::Read),
    };
    match transform {
        Ok(transform) => code_of(told(transform::apply(&mut database.borrow_mut(), &transform, errors as u32))),
        Err(code) => code,
    }
}
unsafe fn describe(letters: Letters, database: u32, base: u32, path: *const u8, errors: i32, checks: i32) -> u32 {
    let Some(path) = letters.read(path, None) else { return code::INVALID_PARAMETER };
    let Some((new, old)) = shared(database).zip(shared(base)).filter(|(one, other)| !Rc::ptr_eq(one, other)) else { return code::INVALID_HANDLE };
    let mut transform = match open(&files::full(&path), Mode::Transact) {
        Ok(transform) => transform,
        Err(code) => return code,
    };
    let done = transform::describe(&mut new.borrow_mut(), &mut old.borrow_mut(), &mut transform, errors as u32, checks as u32).and_then(|()| transform.commit());
    code_of(told(done))
}

unsafe fn open_summary(letters: Letters, database: u32, path: *const u8, changes: u32, target: *mut u32) -> u32 {
    if target.is_null() {
        return code::INVALID_PARAMETER;
    }
    if database != 0 {
        return new_handle(call(Op::OpenSummary, database, &[changes.into()], &[], None), target);
    }
    let Some(path) = letters.read(path, None) else { return code::INVALID_PARAMETER };
    let mode = if changes == 0 { Mode::Read } else { Mode::Transact };
    match open(&files::full(&path), mode) {
        Ok(database) => {
            let summary = Summary::of(&database);
            let answer = STORE.lock().add_summary(summary, Some(Rc::new(RefCell::new(database))), changes);
            new_handle(handles::taken(answer, Item::Own), target)
        }
        Err(code) => code,
    }
}
#[bridge::export]
pub unsafe extern "system" fn MsiSummaryInfoGetPropertyCount(summary: u32, count: *mut u32) -> u32 {
    let answer = call(Op::SummaryCount, summary, &[], &[], None);
    if let Some(&number) = answer.numbers.first().filter(|_| !count.is_null()) {
        count.write(number as u32);
    }
    answer.code
}
unsafe fn summary_get(letters: Letters, summary: u32, id: u32, kind: *mut u32, number: *mut i32, time: *mut [u32; 2], buffer: *mut u8, size: *mut u32) -> u32 {
    let answer = call(Op::SummaryGet, summary, &[id.into()], &[], None);
    if answer.code != code::SUCCESS {
        return answer.code;
    }
    let art = answer.numbers[0] as u32;
    if !kind.is_null() {
        kind.write(art);
    }
    match art {
        2 | 3 if !number.is_null() => number.write(answer.numbers[1] as i32),
        64 if !time.is_null() => time.write([answer.numbers[2] as u32, (answer.numbers[2] >> 32) as u32]),
        30 => return put(letters, &answer.texts[0], buffer, size),
        _ => {}
    }
    code::SUCCESS
}
unsafe fn summary_set(letters: Letters, summary: u32, id: u32, kind: u32, number: i32, time: *const [u32; 2], text: *const u8) -> u32 {
    let text = letters.read(text, None).unwrap_or_default();
    let time = if kind == 64 && !time.is_null() { time.read_unaligned() } else { [0; 2] };
    let time = i64::from(time[0]) | i64::from(time[1]) << 32;
    call(Op::SummarySet, summary, &[id.into(), kind.into(), number.into(), time], &[&text], None).code
}
#[bridge::export]
pub extern "system" fn MsiSummaryInfoPersist(summary: u32) -> u32 {
    call(Op::SummarySave, summary, &[], &[], None).code
}
both! {
    MsiOpenDatabaseA MsiOpenDatabaseW open_database => (path: [*const u8], mode: [u64], target: [*mut u32]);
    MsiDatabaseOpenViewA MsiDatabaseOpenViewW open_view => (database: [u32], query: [*const u8], view: [*mut u32]);
    MsiViewGetErrorA MsiViewGetErrorW view_error => (view: [u32], buffer: [*mut u8], size: [*mut u32]);
    MsiDatabaseIsTablePersistentA MsiDatabaseIsTablePersistentW is_persistent => (database: [u32], table: [*const u8]);
    MsiDatabaseGetPrimaryKeysA MsiDatabaseGetPrimaryKeysW primary_keys => (database: [u32], table: [*const u8], record: [*mut u32]);
    MsiDatabaseExportA MsiDatabaseExportW export => (database: [u32], table: [*const u8], folder: [*const u8], file: [*const u8]);
    MsiDatabaseImportA MsiDatabaseImportW import => (database: [u32], folder: [*const u8], file: [*const u8]);
    MsiDatabaseMergeA MsiDatabaseMergeW merge => (database: [u32], other: [u32], table: [*const u8]);
    MsiDatabaseGenerateTransformA MsiDatabaseGenerateTransformW generate => (database: [u32], base: [u32], path: [*const u8], one: [i32], two: [i32]);
    MsiDatabaseApplyTransformA MsiDatabaseApplyTransformW apply => (database: [u32], path: [*const u8], errors: [i32]);
    MsiCreateTransformSummaryInfoA MsiCreateTransformSummaryInfoW describe => (database: [u32], base: [u32], path: [*const u8], errors: [i32], checks: [i32]);
    MsiGetSummaryInformationA MsiGetSummaryInformationW open_summary => (database: [u32], path: [*const u8], changes: [u32], target: [*mut u32]);
    MsiSummaryInfoGetPropertyA MsiSummaryInfoGetPropertyW summary_get => (summary: [u32], id: [u32], kind: [*mut u32], number: [*mut i32], time: [*mut [u32; 2]], buffer: [*mut u8], size: [*mut u32]);
    MsiSummaryInfoSetPropertyA MsiSummaryInfoSetPropertyW summary_set => (summary: [u32], id: [u32], kind: [u32], number: [i32], time: [*const [u32; 2]], text: [*const u8]);
}
