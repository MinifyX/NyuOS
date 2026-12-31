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
/// So viele Punkte dürfen alle Seiten zusammen haben.
const DOTS: usize = 64 << 20;
/// Seiten sind meist weiß. Darum steht vor gleichen Punkten nur, wie viele es sind: unter 128 folgen so viele verschiedene und einer mehr,
/// ab 128 kommt einer so oft und zweimal mehr.
impl Pack for Drawn {
    fn put(&self, out: &mut Vec<u8>) {
        self.count.put(out);
        (self.pages.len() as u32).put(out);
        for page in &self.pages {
            (page.width, page.height).put(out);
            let mut rest = &page.pixels[..];
            while let Some(&first) = rest.first() {
                let same = rest.iter().take(129).take_while(|&&one| one == first).count();
                let taken = if same > 1 {
                    out.push((126 + same) as u8);
                    out.extend(&first.to_le_bytes()[..3]);
                    same
                } else {
                    let other = rest.windows(2).take(127).take_while(|two| two[0] != two[1]).count().max(1);
                    out.push((other - 1) as u8);
                    rest[..other].iter().for_each(|one| out.extend(&one.to_le_bytes()[..3]));
                    other
                };
                rest = &rest[taken..];
            }
        }
    }
    fn get(from: &mut Reader) -> Option<Self> {
        let (count, own) = (u32::get(from)?, u32::get(from)?);
        let (mut pages, mut all) = (Vec::new(), 0);
        for _ in 0..own {
            let (width, height) = <(i32, i32)>::get(from)?;
            if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
                return None;
            }
            let dots = (width * height) as usize;
            all += dots;
            if all > DOTS {
                return None;
            }
            let mut pixels = Vec::new();
            pixels.try_reserve_exact(dots).ok()?;
            while pixels.len() < dots {
                let mark = usize::from(u8::get(from)?);
                let (own, times) = if mark < 128 { (mark + 1, 1) } else { (1, mark - 126) };
                if pixels.len() + own * times > dots {
                    return None;
                }
                let (colors, rest) = from.rest.split_at_checked(3 * own)?;
                from.rest = rest;
                for three in colors.chunks_exact(3) {
                    let color = u32::from_le_bytes([three[0], three[1], three[2], 255]);
                    pixels.resize(pixels.len() + times, color);
                }
            }
            pages.push(Picture { width, height, pixels });
        }
        (!pages.is_empty() && count >= own).then_some(Drawn { count, pages })
    }
}
pub fn pack(doc: &Doc) -> Vec<u8> {
    let mut out = Vec::new();
    match doc {
        Doc::Pages(pages) => { out.push(0); pages.put(&mut out) }
        Doc::Sheets(sheets) => { out.push(1); sheets.put(&mut out) }
        Doc::Drawn(drawn) => { out.push(2); drawn.put(&mut out) }
    }
    out
}
pub fn unpack(data: &[u8]) -> Option<Doc> {
    let mut from = Reader { rest: data, deep: 0 };
    let doc = match u8::get(&mut from)? {
        0 => Doc::Pages(Pack::get(&mut from)?),
        1 => Doc::Sheets(Pack::get(&mut from)?),
        2 => Doc::Drawn(Pack::get(&mut from)?),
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
