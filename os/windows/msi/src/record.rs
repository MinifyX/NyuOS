// SPDX-License-Identifier: GPL-2.0-or-later
//! Datensätze
use crate::{both, files, handles::{self, add_record, with_record}, put};
use alloc::{rc::Rc, vec::Vec};
use client::{letters::Letters, Mutex};
use msikern::{calls::Op, code, format, Field, Record};

/// Steht für eine leere Zahl.
const NO_NUMBER: i32 = i32::MIN;
const MOST_FIELDS: u32 = 65535;
/// So groß darf eine Datei sein, die jemand in einen Datensatz legt.
const MOST_DATA: u64 = 1 << 30;

/// Wie weit ein Strom schon gelesen ist
static PLACES: Mutex<Vec<((u32, u32), usize)>> = Mutex::new(Vec::new());
fn rewind(record: u32) {
    PLACES.lock().retain(|place| place.0 .0 != record);
}

#[bridge::export]
pub extern "system" fn MsiCreateRecord(count: u32) -> u32 {
    if count > MOST_FIELDS { 0 } else { add_record(Record::new(count as usize)) }
}
#[bridge::export]
pub extern "system" fn MsiCloseHandle(handle: u32) -> u32 {
    rewind(handle);
    handles::close(handle)
}
/// Liefert, wie viele es waren.
#[bridge::export]
pub extern "system" fn MsiCloseAllHandles() -> u32 {
    let all: Vec<u32> = handles::HANDLES.lock().0.keys().copied().collect();
    all.into_iter().filter(|&handle| MsiCloseHandle(handle) == code::SUCCESS).count() as u32
}
#[bridge::export]
pub extern "system" fn MsiGetLastErrorRecord() -> u32 {
    let last = handles::LAST.lock().take();
    last.map_or(0, add_record)
}
#[bridge::export]
pub extern "system" fn MsiRecordGetFieldCount(record: u32) -> u32 {
    with_record(record, |record| record.count() as u32).unwrap_or(u32::MAX)
}
#[bridge::export]
pub extern "system" fn MsiRecordIsNull(record: u32, field: u32) -> i32 {
    with_record(record, |record| i32::from(*record.get(field as usize) == Field::Null)).unwrap_or(0)
}
#[bridge::export]
pub extern "system" fn MsiRecordDataSize(record: u32, field: u32) -> u32 {
    with_record(record, |record| match record.get(field as usize) {
        Field::Null => 0,
        Field::Int(_) => 4,
        Field::Text(text) => text.encode_utf16().count() as u32,
        Field::Data(data) => data.len() as u32,
    }).unwrap_or(0)
}
#[bridge::export]
pub extern "system" fn MsiRecordGetInteger(record: u32, field: u32) -> i32 {
    with_record(record, |record| match record.get(field as usize) {
        msikern::Field::Data(data) => Some(data.len() as i32),
        field => field.to_int(),
    }).flatten().unwrap_or(NO_NUMBER)
}
fn set(record: u32, field: u32, value: Field) -> u32 {
    rewind(record);
    match with_record(record, |record| record.set(field as usize, value)) {
        None => code::INVALID_HANDLE,
        Some(true) => code::SUCCESS,
        Some(false) => code::INVALID_PARAMETER,
    }
}
#[bridge::export]
pub extern "system" fn MsiRecordSetInteger(record: u32, field: u32, value: i32) -> u32 {
    set(record, field, if value == NO_NUMBER { Field::Null } else { Field::Int(value) })
}
#[bridge::export]
pub extern "system" fn MsiRecordClearData(record: u32) -> u32 {
    rewind(record);
    with_record(record, Record::clear).map_or(code::INVALID_HANDLE, |()| code::SUCCESS)
}
/// Ohne Puffer fängt der Strom von vorn an, und die Größe steht in `size`.
#[bridge::export]
pub unsafe extern "system" fn MsiRecordReadStream(record: u32, field: u32, buffer: *mut u8, size: *mut u32) -> u32 {
    if size.is_null() {
        return code::INVALID_PARAMETER;
    }
    let data = match with_record(record, |record| record.get(field as usize).clone()) {
        None => return code::INVALID_HANDLE,
        Some(Field::Data(data)) => data,
        Some(Field::Null) => {
            size.write(0);
            return code::INVALID_DATA;
        }
        Some(_) => return code::INVALID_DATA_TYPE,
    };
    let mut places = PLACES.lock();
    let key = (record, field);
    let at = places.iter().position(|place| place.0 == key).unwrap_or_else(|| {
        places.push((key, 0));
        places.len() - 1
    });
    if buffer.is_null() {
        places[at].1 = 0;
        size.write(data.len() as u32);
        return code::SUCCESS;
    }
    let from = places[at].1;
    let count = (size.read() as usize).min(data.len() - from);
    core::ptr::copy_nonoverlapping(data[from..].as_ptr(), buffer, count);
    places[at].1 += count;
    size.write(count as u32);
    code::SUCCESS
}
unsafe fn get_text(letters: Letters, record: u32, field: u32, buffer: *mut u8, size: *mut u32) -> u32 {
    match with_record(record, |record| record.get(field as usize).to_text()) {
        None => code::INVALID_HANDLE,
        Some(None) => code::INVALID_DATA_TYPE,
        Some(Some(text)) => put(letters, &text, buffer, size),
    }
}
unsafe fn set_text(letters: Letters, record: u32, field: u32, text: *const u8) -> u32 {
    set(record, field, letters.read(text, None).map_or(Field::Null, |text| Field::text(&text)))
}
/// Ohne Datei beginnt der Strom, der schon da ist, von vorn.
unsafe fn set_stream(letters: Letters, record: u32, field: u32, path: *const u8) -> u32 {
    let Some(path) = letters.read(path, None) else {
        rewind(record);
        return code::SUCCESS;
    };
    match files::read(&path, MOST_DATA) {
        Some(data) => set(record, field, Field::Data(Rc::new(data))),
        None => code::BAD_PATHNAME,
    }
}
unsafe fn format_record(letters: Letters, install: u32, record: u32, buffer: *mut u8, size: *mut u32) -> u32 {
    let Some(copy) = with_record(record, |record| record.clone()) else { return code::INVALID_HANDLE };
    let text = if install == 0 {
        format::record(&copy, &format::Nothing)
    } else {
        let answer = handles::call(Op::Format, install, &[], &[], Some(copy));
        if answer.code != code::SUCCESS {
            return answer.code;
        }
        answer.texts.into_iter().next().unwrap_or_default()
    };
    put(letters, &text, buffer, size)
}
both! {
    MsiRecordGetStringA MsiRecordGetStringW get_text => (record: [u32], field: [u32], buffer: [*mut u8], size: [*mut u32]);
    MsiRecordSetStringA MsiRecordSetStringW set_text => (record: [u32], field: [u32], text: [*const u8]);
    MsiRecordSetStreamA MsiRecordSetStreamW set_stream => (record: [u32], field: [u32], path: [*const u8]);
    MsiFormatRecordA MsiFormatRecordW format_record => (install: [u32], record: [u32], buffer: [*mut u8], size: [*mut u32]);
}
