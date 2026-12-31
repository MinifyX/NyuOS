// SPDX-License-Identifier: GPL-2.0-or-later
//! C++-Ausnahmen mit den kleineren Tabellen, die Microsofts Compiler seit 2019 für x64 schreibt.
//!
//! Zahlen stehen darin mit wechselnder Länge. Jeder `catch`-Block hat eine eigene Tabelle und zählt seine Zustände
//! selbst. Eine Hilfsvariable im Rahmen gibt es nicht mehr: Läuft zu einem Rahmen gerade ein `catch`, steht das in
//! `Catching`, und wurde es eben verlassen, in `Own::left`.
use crate::{cpp::*, *};

#[derive(Clone, Copy)]
struct Reader(u64);
impl Reader {
    unsafe fn byte(&mut self) -> u8 {
        let value = load(self.0);
        self.0 += 1;
        value
    }
    unsafe fn word(&mut self) -> u32 {
        let value = load(self.0);
        self.0 += 4;
        value
    }
    /// Die untersten Bits des ersten Bytes sagen, wie viele folgen.
    unsafe fn number(&mut self) -> u32 {
        let first = self.byte();
        let more = first.trailing_ones().min(4);
        if more == 4 {
            return self.word();
        }
        let whole = (0..more).fold(u32::from(first), |value, i| value | u32::from(self.byte()) << (8 * (i + 1)));
        whole >> (more + 1)
    }
}

const IS_CATCH: u8 = 1;
const SEPARATED: u8 = 2;
const HAS_FLAGS: u8 = 4;
const HAS_UNWINDS: u8 = 8;
const HAS_TRIES: u8 = 0x10;
const ONLY_CPP: u8 = 0x20;
const NOTHING_ESCAPES: u8 = 0x40;
/// Tabelle einer Funktion oder eines `catch`-Blocks. 0 heißt: hat sie nicht.
struct Table {
    base: u64,
    /// Anfang der Funktion im Modul
    start: u32,
    header: u8,
    unwinds: u32,
    tries: u32,
    places: u32,
    /// Wo ein `catch`-Block den Rahmen der ursprünglichen Funktion aufhebt
    root: u32,
}
#[derive(Clone, Copy)]
struct Try {
    low: i32,
    high: i32,
    catches: u32,
}
impl Table {
    unsafe fn new(found: &Dispatcher) -> Table {
        let base = found.base;
        // Teile einer Funktion verweisen auf ihren Anfang.
        let mut entry = found.function;
        let segment = *entry;
        loop {
            let info = base + u64::from(entry.add(2).read_unaligned());
            let [head, _, codes, _]: [u8; 4] = load(info);
            if head >> 3 & 4 == 0 {
                break;
            }
            entry = (info + 4 + 2 * u64::from(codes.next_multiple_of(2))) as *const u32;
        }
        let mut data = Reader(base + u64::from(found.data.read()));
        let header = data.byte();
        if header & HAS_FLAGS != 0 {
            data.number();
        }
        let unwinds = if header & HAS_UNWINDS != 0 { data.word() } else { 0 };
        let tries = if header & HAS_TRIES != 0 { data.word() } else { 0 };
        let mut places = data.word();
        if header & SEPARATED != 0 {
            // Eine Liste von Teilen, jeder mit eigenen Stellen
            let mut parts = Reader(base + u64::from(places));
            places = 0;
            for _ in 0..parts.number() {
                let (first, list) = (parts.word(), parts.word());
                if first == segment {
                    places = list;
                }
            }
        }
        let root = if header & IS_CATCH != 0 { data.number() } else { 0 };
        Table { base, start: entry.read_unaligned(), header, unwinds, tries, places, root }
    }
    unsafe fn list(&self, offset: u32) -> (u32, Reader) {
        if offset == 0 {
            return (0, Reader(0));
        }
        let mut list = Reader(self.base + u64::from(offset));
        (list.number(), list)
    }
    /// Zustand an einer Stelle im Code
    unsafe fn state_at(&self, pc: u64) -> i32 {
        let (count, mut list) = self.list(self.places);
        let (mut at, mut state) = (self.base + u64::from(self.start), -1);
        for _ in 0..count {
            at += u64::from(list.number());
            if at > pc {
                break;
            }
            state = list.number() as i32 - 1;
        }
        state
    }
    /// Geht vom Zustand `from` bis `end` zurück und räumt dabei auf, wenn `root` angegeben ist. Liefert den Zustand
    /// nach dem ersten Schritt.
    unsafe fn unwind(&self, from: i32, end: i32, root: Option<u64>) -> i32 {
        const OBJECT: u32 = 1;
        const POINTER: u32 = 2;
        let (count, first) = self.list(self.unwinds);
        if from < 0 || from as u32 >= count {
            return -1;
        }
        // Jeder Eintrag nennt, wie viele Bytes davor sein Nachfolger steht.
        let read = |mut entry: Reader| {
            let start = entry.0;
            let head = entry.number();
            let code = if head & 3 != 0 { entry.word() } else { 0 };
            let object = if matches!(head & 3, OBJECT | POINTER) { entry.number() } else { 0 };
            (start - u64::from(head >> 2), head & 3, code, object, entry)
        };
        let state_of = |place: u64| {
            let (mut entry, mut state) = (first, 0);
            while entry.0 < place {
                (entry, state) = (read(entry).4, state + 1);
            }
            if place < first.0 { -1 } else { state }
        };
        let mut entry = first;
        for _ in 0..from {
            entry = read(entry).4;
        }
        let (mut state, mut after) = (from, None);
        while state > end {
            let (next, kind, code, object, _) = read(entry);
            if let (Some(root), 1..) = (root, kind) {
                let code = self.base + u64::from(code);
                let place = root + u64::from(object);
                let first = match kind {
                    OBJECT => place,
                    POINTER => load(place),
                    _ => code,
                };
                own().uncaught += 1;
                core::mem::transmute::<nt::Word, extern "system" fn(nt::Word, nt::Word)>(code)(first, root);
                own().uncaught -= 1;
            }
            state = if next < entry.0 { state_of(next) } else { -1 };
            entry = Reader(next);
            after.get_or_insert(state);
            if root.is_none() {
                break;
            }
        }
        after.unwrap_or(from)
    }
    /// Zustand außerhalb eines `try`
    unsafe fn outside(&self, block: Try) -> i32 {
        self.unwind(block.low, -1, None)
    }
    /// Sucht den `catch`-Block, der die Ausnahme nimmt: Block, Umwandlung, wo es danach weitergeht.
    unsafe fn find(&self, state: i32, record: &Record) -> Option<(Try, [i32; 5], u64, [u64; 2])> {
        let (count, mut list) = self.list(self.tries);
        for _ in 0..count {
            let (low, high) = (list.number() as i32, list.number() as i32);
            list.number(); // letzter Zustand der `catch`-Blöcke, die zählen aber selbst
            let block = Try { low, high, catches: list.word() };
            if !(block.low..=block.high).contains(&state) {
                continue;
            }
            let (count, mut list) = self.list(block.catches);
            for _ in 0..count {
                let head = list.byte();
                let qualifiers = if head & 1 != 0 { list.number() } else { 0 };
                let wanted = if head & 2 != 0 { list.word() } else { 0 };
                let object = if head & 4 != 0 { list.number() } else { 0 };
                let code = list.word();
                let mut after = [0; 2];
                for place in after.iter_mut().take(usize::from(head >> 4 & 3)) {
                    *place = self.base + match head & 8 {
                        0 => u64::from(self.start) + u64::from(list.number()),
                        _ => u64::from(list.word()),
                    };
                }
                let catch = [qualifiers as i32, wanted as i32, object as i32, code as i32, 0];
                if let Some(kind) = matches(self.base, self.header & ONLY_CPP != 0, &catch, record) {
                    return Some((block, catch, kind, after));
                }
            }
        }
        None
    }
}

#[bridge::export]
pub unsafe extern "system" fn __CxxFrameHandler4(record: *mut Record, frame: u64, context: u64,
    found: *mut Dispatcher) -> i32 {
    let (record, found) = (&mut *record, &*found);
    let table = Table::new(found);
    let root = if table.header & IS_CATCH != 0 { load(frame + u64::from(table.root)) } else { frame };
    let left = core::mem::take(&mut own().left);
    if only_cpp(table.header & ONLY_CPP != 0, record) {
        return 1;
    }
    if record.flags & ANY_UNWIND != 0 {
        let state = if left.frame == frame { left.state } else { table.state_at(found.pc) };
        let end = match record.flags & TARGET_UNWIND != 0 {
            false => -1,
            true if record.code == CONSOLIDATE => record.information[3] as i64 as i32,
            true => table.state_at(found.target),
        };
        table.unwind(state, end, Some(root));
        return 1;
    }
    if table.tries != 0 {
        translate(record, context, &Ask { handler: __CxxFrameHandler4, frame, found });
    }
    // Kommt die Ausnahme aus einem `catch` zu diesem Rahmen, zählt der Zustand außerhalb davon.
    let state = running_in(frame).unwrap_or_else(|| table.state_at(found.pc));
    if let Some((block, catch, kind, after)) = table.find(state, record) {
        give_object(&catch, kind, root, record.information[1]);
        start_catch(Start { frame, root, pc: found.pc, code: table.base + catch[3] as u32 as u64, state: block.low,
            outside: table.outside(block), after, help: core::ptr::null_mut(), normal: 0 }, record);
    }
    if table.header & NOTHING_ESCAPES != 0 && table.header & IS_CATCH == 0 && record.code == THROWN {
        terminate();
    }
    1
}
