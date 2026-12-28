// SPDX-License-Identifier: GPL-2.0-or-later
//! Welche Methoden eine Schnittstelle hat und was sie nehmen. Das steht in ihrer Typbibliothek, den Weg dorthin nennt die Registry.
//! Beide Seiten eines Aufrufs sehen selbst nach, keine glaubt der anderen.
use super::*;
use crate::classes::setting;
use alloc::{collections::BTreeMap, sync::Arc};
use typen::{Library, Type, Value};

pub struct Method {
    pub result: Type,
    pub values: Vec<Value>,
}
pub struct Shape {
    pub guid: Guid,
    /// Nach dem Platz in der Tabelle. Die ersten drei gehören zu `IUnknown`.
    pub methods: Vec<Option<Method>>,
    /// Beginnt sie mit den Methoden von `IDispatch`?
    pub is_dispatch: bool,
}
/// So viele Wörter belegt ein Wert beim Aufruf.
pub fn words(kind: &Type) -> Result<usize, u32> {
    Ok(match kind {
        Type::Pointer(_) => 1,
        kind if size_of::<usize>() == 8 => values::size(kind).map(|_| 1)?,
        kind => values::size(kind)?.div_ceil(size_of::<usize>()),
    })
}
/// So viele Methoden hat keine echte Schnittstelle, und für mehr gibt es keine Einsprünge.
pub const MOST: usize = thunk::COUNT;
/// Beide stehen für die Übersetzung nach der Typbibliothek, die zweite für `IDispatch`.
const BY_LIBRARY: [Guid; 2] = [guid(0x2_0424, 0, 0, SYSTEM), guid(0x2_0420, 0, 0, SYSTEM)];
/// Was niemand abholen kann, wäre sonst endlos.
const LARGEST: u64 = 256 << 20;

static KNOWN: Mutex<BTreeMap<Guid, Arc<Shape>>> = Mutex::new(BTreeMap::new());
/// Typbibliotheken nach ihrem Pfad. Mehrere Schnittstellen stehen meist in derselben.
static LIBRARIES: Mutex<Vec<(String, Arc<Vec<u8>>)>> = Mutex::new(Vec::new());

/// `None`: Niemand hat gesagt, wie sie aussieht.
pub unsafe fn shape(wanted: &Guid) -> Option<Arc<Shape>> {
    find(wanted, 0)
}
unsafe fn find(wanted: &Guid, depth: usize) -> Option<Arc<Shape>> {
    if let Some(known) = KNOWN.lock().get(wanted) {
        return Some(known.clone());
    }
    let mut is_dispatch = false;
    let methods = match *wanted {
        UNKNOWN => (0..3).map(|_| None).collect(),
        FACTORY => {
            // `CreateInstance` braucht eine Sonderbehandlung: Was herauskommt, steht erst im Aufruf.
            let lock = Method { result: Type::Plain(25), values: Vec::from([Value { kind: Type::Plain(3), flags: typen::IN }]) };
            [None, None, None, None, Some(lock)].into()
        }
        // Aufrufe über Namen gehen noch nicht durch.
        typen::DISPATCH => {
            is_dispatch = true;
            (0..7).map(|_| None).collect()
        }
        _ => described(wanted, depth, &mut is_dispatch)?,
    };
    let shape = Arc::new(Shape { guid: *wanted, methods, is_dispatch });
    KNOWN.lock().insert(*wanted, shape.clone());
    Some(shape)
}
fn string(text: Vec<u16>) -> String {
    String::from_utf16_lossy(&text)
}
unsafe fn described(wanted: &Guid, depth: usize, is_dispatch: &mut bool) -> Option<Vec<Option<Method>>> {
    if depth > 16 {
        return None;
    }
    let key = format!(r"Interface\{}", text(wanted));
    let proxy = parse(&setting(&format!(r"{key}\ProxyStubClsid32"), "")?).ok()?;
    if !BY_LIBRARY.contains(&proxy) {
        return None;
    }
    let library = format!(r"{key}\TypeLib");
    let version = setting(&library, "Version").map_or("1.0".into(), string);
    let version = format!(r"TypeLib\{}\{version}\0\win", string(setting(&library, "")?));
    let (own, other) = if size_of::<usize>() == 8 { ("64", "32") } else { ("32", "64") };
    let path = [own, other].iter().find_map(|bits| setting(&format!("{version}{bits}"), "").filter(|path| !path.is_empty()))?;
    let data = load(string(path))?;
    let interface = Library::read(&data)?.interface(wanted)?;
    let base = find(&interface.base?, depth + 1)?;
    *is_dispatch = base.is_dispatch;
    // Die Methoden der Grundlage kommen zuerst.
    let mut methods: Vec<Option<Method>> = base.methods.iter().map(|method| method.as_ref().map(|method| Method { result: method.result.clone(), values: method.values.clone() })).collect();
    for method in interface.methods {
        // Was sich nicht aufrufen lässt, verdirbt die ganze Schnittstelle: Mit 32 Bit muss jede Methode wissen, was sie vom Stapel nimmt.
        let simple = matches!(method.result, Type::Plain(2 | 3 | 10 | 11 | 16..=19 | 22..=25) | Type::Enum);
        if method.place >= MOST || !simple || method.values.iter().any(|value| words(&value.kind).is_err()) {
            return None;
        }
        while methods.len() <= method.place {
            methods.push(None);
        }
        methods[method.place] = Some(Method { result: method.result, values: method.values });
    }
    Some(methods)
}
/// Eine Datei `.tlb`, oder ein Programm und dahinter `\Nummer`
unsafe fn load(path: String) -> Option<Arc<Vec<u8>>> {
    if let Some((_, data)) = LIBRARIES.lock().iter().find(|(known, _)| *known == path) {
        return Some(data.clone());
    }
    let whole = read(&path);
    let data = match whole {
        Some(data) if data.starts_with(b"MSFT") => data,
        Some(data) => typen::in_program(&data, 1)?.to_vec(),
        None => {
            let (file, number) = path.rsplit_once('\\')?;
            typen::in_program(&read(file)?, number.parse().ok()?)?.to_vec()
        }
    };
    let data = Arc::new(data);
    LIBRARIES.lock().push((path, data.clone()));
    Some(data)
}
unsafe fn read(path: &str) -> Option<Vec<u8>> {
    const READ: u32 = 0x8000_0000;
    const SHARED: u32 = 1 | 4;
    const EXISTING: u32 = 3;
    let file = CreateFileW(zero(path.trim_matches('"')).as_ptr(), READ, SHARED, 0, EXISTING, 0, 0);
    if file == u64::MAX {
        return None;
    }
    let mut size: nt::Full = 0;
    let mut data = Vec::new();
    let mut good = GetFileSizeEx(file, &mut size) != 0 && size <= LARGEST && data.try_reserve_exact(size as usize).is_ok();
    if good {
        data.resize(size as usize, 0);
        let mut count = 0;
        good = ReadFile(file, data.as_mut_ptr(), size as u32, &mut count, 0) != 0 && u64::from(count) == size;
    }
    CloseHandle(file);
    good.then_some(data)
}
