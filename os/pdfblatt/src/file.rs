// SPDX-License-Identifier: GPL-2.0-or-later
//! Findet die Stücke in der Datei. Vorn steht fast immer ein Verzeichnis, wo was liegt. Stimmt es nicht, sucht [`File::search`] alles selbst.
use crate::{filter, lock::Key, object::{is_space, Dict, Lexer, Object, Stream}, Fault};
use alloc::{collections::{BTreeMap, BTreeSet}, rc::Rc, string::String, vec, vec::Vec};
use core::cell::{Cell, RefCell};

/// Mehr Stücke hat keine Datei, die wir ansehen.
const MOST: u32 = 4_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    At(usize),
    /// In einem gepackten Stück mit anderen zusammen: dessen Nummer und die Stelle darin
    In(u32, u32),
}
/// Mehrere Stücke in einem: der Inhalt und wo welche Nummer beginnt
type Packed = Rc<(Vec<u8>, Vec<(u32, usize)>)>;

pub struct File<'a> {
    data: &'a [u8],
    places: BTreeMap<u32, Place>,
    pub trailer: Dict,
    key: Option<Key>,
    known: RefCell<BTreeMap<u32, Object>>,
    packed: RefCell<BTreeMap<u32, Packed>>,
    /// Schutz vor Stücken, die auf sich selbst zeigen
    deep: Cell<u32>,
}
/// Ein Bildformat, das erst beim Zeichnen gelesen wird
pub struct Coded {
    pub name: String,
    pub params: Option<Rc<Dict>>,
}

fn find(data: &[u8], what: &[u8], from: usize) -> Option<usize> {
    let first = *what.first()?;
    let mut at = from;
    while let Some(next) = data.get(at..)?.iter().position(|&c| c == first) {
        at += next;
        if data[at..].starts_with(what) {
            return Some(at);
        }
        at += 1;
    }
    None
}
fn find_last(data: &[u8], what: &[u8]) -> Option<usize> {
    (0..=data.len().checked_sub(what.len())?).rev().take(1 << 16).find(|&at| data[at..].starts_with(what))
}
impl<'a> File<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Fault> {
        // Vor dem Anfang darf etwas stehen, dann zählt alles von hier.
        let start = find(&data[..data.len().min(4096)], b"%PDF-", 0).ok_or(Fault::Broken)?;
        let mut file = File { data: &data[start..], places: BTreeMap::new(), trailer: Dict::new(), key: None, known: Default::default(), packed: Default::default(), deep: Cell::new(0) };
        if !file.listed() || file.unlock().is_err() || file.count_quick() == 0 {
            file.search();
            file.unlock()?;
        }
        Ok(file)
    }
    /// Gibt es einen Anfang und mindestens eine Seite?
    fn count_quick(&self) -> usize {
        let root = self.of(&self.trailer, "Root");
        let pages = root.dict().map(|root| self.of(root, "Pages")).unwrap_or_default();
        let Some(pages) = pages.dict() else { return 0 };
        let kids = self.of(pages, "Kids");
        kids.list().map_or(0, |kids| kids.iter().filter(|kid| self.get(kid).dict().is_some()).count())
    }
    /// Folgt dem Verzeichnis vom Ende der Datei aus.
    fn listed(&mut self) -> bool {
        let Some(at) = find_last(self.data, b"startxref") else { return false };
        let mut lexer = Lexer::new(self.data, at + 9);
        let Some(first) = lexer.next().and_then(|one| one.whole()) else { return false };
        let (mut next, mut seen) = (vec![first as usize], BTreeSet::new());
        while let Some(at) = next.pop() {
            if !seen.insert(at) || seen.len() > 4000 {
                continue;
            }
            let mut lexer = Lexer::new(self.data, at);
            let dict = match lexer.next() {
                Some(Object::Word(word)) if word == "xref" => self.table(&mut lexer),
                Some(Object::Number(_)) => self.stream_table(at),
                _ => None,
            };
            let Some(dict) = dict else { return false };
            let to = |name: &str| dict.get(name).and_then(Object::whole).map(|at| at as usize);
            // Zuerst das, was neuer ist: Zuletzt hineingelegt kommt zuerst dran.
            next.extend(to("Prev"));
            next.extend(to("XRefStm"));
            for (name, value) in dict {
                self.trailer.entry(name).or_insert(value);
            }
        }
        self.trailer.contains_key("Root")
    }
    fn table(&mut self, lexer: &mut Lexer) -> Option<Dict> {
        loop {
            match lexer.next_plain()? {
                Object::Word(word) if word == "trailer" => return lexer.next()?.dict().cloned(),
                Object::Number(first) => {
                    let (mut first, count) = (first as u32, lexer.next_plain()?.whole()?);
                    for i in 0..count {
                        let (at, turn, word) = (lexer.next_plain()?.whole()?, lexer.next_plain()?.whole()?, lexer.next_plain()?);
                        // Manche zählen ab 1, obwohl es bei 0 losgeht.
                        if i == 0 && first == 1 && at == 0 && turn == 65535 {
                            first = 0;
                        }
                        let Object::Word(word) = word else { return None };
                        let number = first.checked_add(i as u32).filter(|&number| number < MOST)?;
                        if word == "n" && at > 0 {
                            self.places.entry(number).or_insert(Place::At(at as usize));
                        }
                    }
                }
                _ => return None,
            }
        }
    }
    fn stream_table(&mut self, at: usize) -> Option<Dict> {
        let (_, object) = self.object_at(at, None)?;
        let Object::Stream(stream) = object else { return None };
        self.take_table(&stream)
    }
    fn take_table(&mut self, stream: &Stream) -> Option<Dict> {
        let dict = stream.dict.clone();
        let wide: Vec<usize> = dict.get("W")?.list()?.iter().map(|one| one.whole().unwrap_or(0).clamp(0, 8) as usize).collect();
        let &[a, b, c] = wide.get(..3)? else { return None };
        let size = dict.get("Size")?.whole()?;
        let parts: Vec<i64> = match dict.get("Index").and_then(Object::list) {
            Some(all) => all.iter().filter_map(Object::whole).collect(),
            None => vec![0, size],
        };
        let (data, _) = self.unpacked(stream, None);
        let mut rows = data.chunks_exact((a + b + c).max(1));
        let value = |bytes: &[u8]| bytes.iter().fold(0u64, |all, &byte| all << 8 | u64::from(byte));
        for part in parts.chunks_exact(2) {
            for i in 0..part[1] {
                let Some(row) = rows.next() else { break };
                let Some(number) = u32::try_from(part[0] + i).ok().filter(|&number| number < MOST) else { break };
                let kind = if a == 0 { 1 } else { value(&row[..a]) };
                let (first, second) = (value(&row[a..a + b]), value(&row[a + b..]));
                match kind {
                    1 => _ = self.places.entry(number).or_insert(Place::At(first as usize)),
                    2 => _ = self.places.entry(number).or_insert(Place::In(first as u32, second as u32)),
                    _ => {}
                }
            }
        }
        Some(dict)
    }
    /// Geht die ganze Datei durch und nimmt, was wie ein Stück aussieht. Das letzte mit einer Nummer gilt.
    fn search(&mut self) {
        (self.places, self.trailer, self.key) = (BTreeMap::new(), Dict::new(), None);
        self.known.borrow_mut().clear();
        self.packed.borrow_mut().clear();
        let mut at = 0;
        while let Some(found) = find(self.data, b"obj", at) {
            at = found + 3;
            // Davor stehen zwei Zahlen.
            let back = |mut end: usize| {
                let from = end;
                while end > 0 && is_space(self.data[end - 1]) {
                    end -= 1;
                }
                let stop = end;
                while end > 0 && self.data[end - 1].is_ascii_digit() {
                    end -= 1;
                }
                (end < stop && (from > stop || from == found)).then_some(end)
            };
            let Some(start) = back(found).and_then(back) else { continue };
            if let Some(number) = Lexer::new(self.data, start).next_plain().and_then(|one| one.whole()).filter(|&number| number < i64::from(MOST)) {
                self.places.insert(number as u32, Place::At(start));
            }
        }
        let mut at = 0;
        while let Some(found) = find(self.data, b"trailer", at) {
            at = found + 7;
            if let Some(Object::Dict(dict)) = Lexer::new(self.data, at).next() {
                self.trailer.extend(dict.iter().map(|(name, value)| (name.clone(), value.clone())));
            }
        }
        let numbers: Vec<(u32, usize)> = self.places.iter().filter_map(|(&number, &place)| if let Place::At(at) = place { Some((number, at)) } else { None }).collect();
        let (mut root, mut inside) = (None, Vec::new());
        for &(number, at) in &numbers {
            let Some((_, object)) = self.object_at(at, None) else { continue };
            let Some(dict) = object.dict() else { continue };
            match dict.get("Type").and_then(Object::name) {
                Some("Catalog") => root = Some(number),
                Some("XRef") => dict.iter().for_each(|(name, value)| _ = self.trailer.insert(name.clone(), value.clone())),
                Some("ObjStm") => inside.push(number),
                _ => {}
            }
        }
        if let Some(root) = root {
            self.trailer.insert("Root".into(), Object::Ref(root));
        }
        // Erst mit dem Schlüssel lässt sich lesen, was in gepackten Stücken steckt.
        let _ = self.unlock();
        for number in inside {
            let Some(packed) = self.open_packed(number) else { continue };
            for (i, &(one, at)) in packed.1.iter().enumerate() {
                self.places.entry(one).or_insert(Place::In(number, i as u32));
                if root.is_none() {
                    let object = Lexer::new(&packed.0, at).next().unwrap_or_default();
                    if object.dict().and_then(|dict| dict.get("Type")?.name()) == Some("Catalog") {
                        self.trailer.insert("Root".into(), Object::Ref(one));
                    }
                }
            }
        }
    }
    fn unlock(&mut self) -> Result<(), Fault> {
        self.key = None;
        let lock = self.of(&self.trailer, "Encrypt");
        let Some(lock) = lock.dict() else { return Ok(()) };
        // Darin selbst ist nichts verschlüsselt.
        let lock: Dict = lock.iter().map(|(name, value)| (name.clone(), self.get(value))).collect();
        let id = self.of(&self.trailer, "ID");
        let first = id.list().and_then(|all| all.first()).map(|one| self.get(one)).and_then(|one| one.text().map(<[u8]>::to_vec)).unwrap_or_default();
        self.key = Some(Key::open(&lock, &first).ok_or(Fault::Locked)?);
        self.known.borrow_mut().clear();
        self.packed.borrow_mut().clear();
        if let Some(Object::Ref(own)) = self.trailer.get("Encrypt") {
            self.known.borrow_mut().insert(*own, Object::Dict(Rc::new(lock)));
        }
        Ok(())
    }
    /// Das Stück an dieser Stelle und seine Nummer
    fn object_at(&self, at: usize, key: Option<&Key>) -> Option<(u32, Object)> {
        let mut lexer = Lexer::new(self.data, at);
        let (number, turn) = (lexer.next_plain()?.whole()? as u32, lexer.next_plain()?.whole()? as u32);
        match lexer.next_plain()? {
            Object::Word(word) if word == "obj" => {}
            _ => return None,
        }
        let mut object = lexer.next()?;
        if let Some(key) = key {
            object = key.object(object, number, turn);
        }
        let Object::Dict(dict) = &object else { return Some((number, object)) };
        lexer.skip();
        if !self.data[lexer.at.min(self.data.len())..].starts_with(b"stream") {
            return Some((number, object));
        }
        let mut from = lexer.at + 6;
        from += usize::from(self.data.get(from) == Some(&13));
        from += usize::from(self.data.get(from) == Some(&10));
        // Stimmt die Länge, steht danach das Ende.
        let ends = |to: usize| {
            let mut lexer = Lexer::new(self.data, to);
            while lexer.peek().is_some_and(is_space) {
                lexer.at += 1;
            }
            self.data.get(lexer.at..).is_some_and(|rest| rest.starts_with(b"endstream") || rest.starts_with(b"endobj"))
        };
        let length = self.of(dict, "Length").whole().and_then(|length| from.checked_add(usize::try_from(length).ok()?)).filter(|&to| ends(to));
        let to = length.unwrap_or_else(|| {
            let end = find(self.data, b"endstream", from).unwrap_or(self.data.len());
            // Der Umbruch davor gehört nicht dazu.
            let end = end - usize::from(end > from && self.data[end - 1] == 10);
            end - usize::from(end > from && self.data[end - 1] == 13)
        });
        Some((number, Object::Stream(Rc::new(Stream { dict: (**dict).clone(), from, to, number, turn }))))
    }
    fn open_packed(&self, number: u32) -> Option<Packed> {
        if let Some(found) = self.packed.borrow().get(&number) {
            return Some(found.clone());
        }
        let Some(&Place::At(at)) = self.places.get(&number) else { return None };
        let Object::Stream(stream) = self.object_at(at, self.key.as_ref())?.1 else { return None };
        let (count, first) = (self.of(&stream.dict, "N").whole()?, self.of(&stream.dict, "First").whole()? as usize);
        let data = self.unpacked(&stream, self.key.as_ref()).0;
        let mut lexer = Lexer::new(&data, 0);
        let mut all = Vec::new();
        for _ in 0..count.clamp(0, MOST.into()) {
            let (Some(number), Some(at)) = (lexer.next_plain().and_then(|one| one.whole()), lexer.next_plain().and_then(|one| one.whole())) else { break };
            all.push((number as u32, first.saturating_add(at as usize)));
        }
        let packed = Rc::new((data, all));
        self.packed.borrow_mut().insert(number, packed.clone());
        Some(packed)
    }
    fn load(&self, number: u32) -> Object {
        if let Some(known) = self.known.borrow().get(&number) {
            return known.clone();
        }
        if self.deep.get() > 30 {
            return Object::Null;
        }
        self.deep.set(self.deep.get() + 1);
        let object = match self.places.get(&number) {
            Some(&Place::At(at)) => self.object_at(at, self.key.as_ref()).filter(|found| found.0 == number).map(|found| found.1),
            Some(&Place::In(outer, at)) => self.open_packed(outer).and_then(|packed| {
                // Die Stelle stimmt manchmal nicht, die Nummer immer.
                let at = packed.1.get(at as usize).filter(|one| one.0 == number).or_else(|| packed.1.iter().find(|one| one.0 == number))?.1;
                Lexer::new(&packed.0, at).next()
            }),
            None => None,
        }.unwrap_or_default();
        self.deep.set(self.deep.get() - 1);
        self.known.borrow_mut().insert(number, object.clone());
        object
    }
    /// Folgt Verweisen, bis etwas Richtiges kommt.
    pub fn get(&self, object: &Object) -> Object {
        let mut object = object.clone();
        for _ in 0..20 {
            match object {
                Object::Ref(number) => object = self.load(number),
                _ => return object,
            }
        }
        Object::Null
    }
    pub fn of(&self, dict: &Dict, name: &str) -> Object {
        dict.get(name).map(|one| self.get(one)).unwrap_or_default()
    }
    pub fn numbers(&self, object: &Object) -> Vec<f32> {
        self.get(object).list().map(|all| all.iter().filter_map(|one| self.get(one).number()).collect()).unwrap_or_default()
    }
    pub fn numbers_of(&self, dict: &Dict, name: &str) -> Vec<f32> {
        dict.get(name).map(|one| self.numbers(one)).unwrap_or_default()
    }
    /// Die Daten, so weit es ohne ein Bildformat geht. Das nennt es dann.
    pub fn content(&self, stream: &Stream) -> (Vec<u8>, Option<Coded>) {
        self.unpacked(stream, self.key.as_ref())
    }
    fn unpacked(&self, stream: &Stream, key: Option<&Key>) -> (Vec<u8>, Option<Coded>) {
        let raw = self.data.get(stream.from..stream.to).unwrap_or(&[]);
        // Ein Verzeichnis der Stücke ist nie verschlüsselt.
        let plain = stream.dict.get("Type").and_then(Object::name) == Some("XRef");
        let mut data = match key.filter(|_| !plain) {
            Some(key) => key.stream(raw, stream.number, stream.turn),
            None => raw.to_vec(),
        };
        let coded = self.steps(&stream.dict, &mut data);
        (data, coded)
    }
    /// Wendet die Filter aus einem Verzeichnis an, auch aus dem kurzen eines Bilds mitten in der Seite.
    pub fn steps(&self, dict: &Dict, data: &mut Vec<u8>) -> Option<Coded> {
        let of = |long: &str, short: &str| match self.of(dict, long) {
            Object::Null => self.of(dict, short),
            found => found,
        };
        let (names, params) = (of("Filter", "F"), of("DecodeParms", "DP"));
        let all: Vec<Object> = match &names {
            Object::Name(_) => vec![names.clone()],
            Object::List(all) => all.iter().map(|one| self.get(one)).collect(),
            _ => Vec::new(),
        };
        for (at, name) in all.iter().take(12).enumerate() {
            let Some(name) = name.name() else { continue };
            let params = match &params {
                Object::List(all) => all.get(at).map(|one| self.get(one)).unwrap_or_default(),
                one => one.clone(),
            };
            let params = params.dict().map(|dict| Rc::new(dict.iter().map(|(name, value)| (name.clone(), if name.starts_with("JBIG2") { value.clone() } else { self.get(value) })).collect::<Dict>()));
            match filter::unpack(name, data, params.as_deref()) {
                Some(new) => *data = new,
                None => return Some(Coded { name: name.into(), params }),
            }
        }
        None
    }
    /// Alle Seiten mit dem, was sie von den Ebenen darüber erben
    pub fn pages(&self) -> Vec<Rc<Dict>> {
        let root = self.of(&self.trailer, "Root");
        let mut out = Vec::new();
        let Some(first) = root.dict().and_then(|root| root.get("Pages")) else { return out };
        let mut seen = BTreeSet::new();
        self.walk(first, &Dict::new(), &mut seen, &mut out, 0);
        out
    }
    fn walk(&self, node: &Object, above: &Dict, seen: &mut BTreeSet<u32>, out: &mut Vec<Rc<Dict>>, deep: u32) {
        if let Object::Ref(number) = node {
            if !seen.insert(*number) {
                return;
            }
        }
        let object = self.get(node);
        let Some(dict) = object.dict() else { return };
        let mut dict = dict.clone();
        for name in ["Resources", "MediaBox", "CropBox", "Rotate"] {
            if let Some(value) = above.get(name).filter(|_| !dict.contains_key(name)) {
                dict.insert(name.into(), value.clone());
            }
        }
        let kids = self.of(&dict, "Kids");
        match kids.list() {
            Some(kids) if dict.get("Type").and_then(Object::name) != Some("Page") => {
                if deep < 50 {
                    kids.iter().for_each(|kid| self.walk(kid, &dict, seen, out, deep + 1));
                }
            }
            _ => out.push(Rc::new(dict)),
        }
    }
}
