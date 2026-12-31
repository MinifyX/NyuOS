// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Dokument als Bytes für die Leitung zwischen zwei Prozessen. Der andere hat fremde Daten gelesen, darum glaubt [`unpack`] ihm nichts:
//! Jede Länge muss zu dem passen, was wirklich kam.
use crate::doc::*;
use alloc::{string::String, vec::Vec};
use grafik::Rect;

/// So tief dürfen Tabellen in Tabellen stecken.
const DEEP: u32 = 12;

struct Reader<'a> {
    rest: &'a [u8],
    deep: u32,
}
trait Pack: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(from: &mut Reader) -> Option<Self>;
}
macro_rules! numbers {
    ($($kind:ty)*) => {$(impl Pack for $kind {
        fn put(&self, out: &mut Vec<u8>) {
            out.extend(self.to_le_bytes());
        }
        fn get(from: &mut Reader) -> Option<Self> {
            let (one, rest) = from.rest.split_first_chunk()?;
            from.rest = rest;
            Some(<$kind>::from_le_bytes(*one))
        }
    })*};
}
macro_rules! records {
    ($($name:ident { $($field:ident),* })*) => {$(impl Pack for $name {
        fn put(&self, out: &mut Vec<u8>) {
            $(self.$field.put(out);)*
        }
        fn get(from: &mut Reader) -> Option<Self> {
            Some($name { $($field: Pack::get(from)?),* })
        }
    })*};
}
numbers!(u8 u32 i32);
records! {
    Span { text, bold, italic, under, strike, color, fill, size, raised }
    Paragraph { spans, align, before, after, line, left, right, first, mark, fill }
    Table { columns, rows }
    Field { blocks, fill, span }
    Placed { at, width, height, align }
    Frame { area, fill, blocks, down }
    Rect { left, top, right, bottom }
    Picture { width, height, pixels }
    Pages { size, edges, blocks, pictures, slides }
    Sheet { name, widths, rows }
    Row { number, cells }
    Cell { column, text, bold, italic, align, color, fill, span }
}
impl Pack for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push((*self).into());
    }
    fn get(from: &mut Reader) -> Option<Self> {
        Some(u8::get(from)? != 0)
    }
}
impl Pack for String {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        out.extend(self.as_bytes());
    }
    fn get(from: &mut Reader) -> Option<Self> {
        let length = u32::get(from)? as usize;
        let (text, rest) = from.rest.split_at_checked(length)?;
        from.rest = rest;
        Some(core::str::from_utf8(text).ok()?.into())
    }
}
impl<T: Pack> Pack for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        self.iter().for_each(|one| one.put(out));
    }
    fn get(from: &mut Reader) -> Option<Self> {
        let count = u32::get(from)?;
        // Kein Eintrag ist kleiner als ein Byte. Angelegt wird erst, was wirklich da ist.
        let mut all = Vec::new();
        for _ in 0..count {
            all.push(T::get(from)?);
        }
        Some(all)
    }
}
impl<A: Pack, B: Pack> Pack for (A, B) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }
    fn get(from: &mut Reader) -> Option<Self> {
        Some((A::get(from)?, B::get(from)?))
    }
}
impl Pack for (i32, i32, i32, i32) {
    fn put(&self, out: &mut Vec<u8>) {
        ((self.0, self.1), (self.2, self.3)).put(out);
    }
    fn get(from: &mut Reader) -> Option<Self> {
        let ((a, b), (c, d)) = Pack::get(from)?;
        Some((a, b, c, d))
    }
}
impl Pack for Align {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(*self as u8);
    }
    fn get(from: &mut Reader) -> Option<Self> {
        Some(match u8::get(from)? {
            0 => Align::Left,
            1 => Align::Middle,
            _ => Align::Right,
        })
    }
}
impl Pack for Block {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Block::Text(one) => { out.push(0); one.put(out) }
            Block::Table(one) => { out.push(1); one.put(out) }
            Block::Picture(one) => { out.push(2); one.put(out) }
            Block::Frame(one) => { out.push(3); one.put(out) }
            Block::Break => out.push(4),
        }
    }
    fn get(from: &mut Reader) -> Option<Self> {
        if from.deep == DEEP {
            return None;
        }
        from.deep += 1;
        let one = match u8::get(from)? {
            0 => Block::Text(Pack::get(from)?),
            1 => Block::Table(Pack::get(from)?),
            2 => Block::Picture(Pack::get(from)?),
            3 => Block::Frame(Pack::get(from)?),
            4 => Block::Break,
            _ => return None,
        };
        from.deep -= 1;
        Some(one)
    }
}
pub fn pack(doc: &Doc) -> Vec<u8> {
    let mut out = Vec::new();
    match doc {
        Doc::Pages(pages) => { out.push(0); pages.put(&mut out) }
        Doc::Sheets(sheets) => { out.push(1); sheets.put(&mut out) }
    }
    out
}
pub fn unpack(data: &[u8]) -> Option<Doc> {
    let mut from = Reader { rest: data, deep: 0 };
    let doc = match u8::get(&mut from)? {
        0 => Doc::Pages(Pack::get(&mut from)?),
        1 => Doc::Sheets(Pack::get(&mut from)?),
        _ => return None,
    };
    if let Doc::Pages(pages) = &doc {
        let sides = |(wide, high): (i32, i32)| (300..=100_000).contains(&wide) && (300..=100_000).contains(&high);
        let whole = |one: &Picture| one.width > 0 && one.height > 0 && i64::from(one.width) * i64::from(one.height) == one.pixels.len() as i64;
        if !sides(pages.size) || !pages.pictures.iter().all(whole) {
            return None;
        }
    }
    Some(doc)
}
