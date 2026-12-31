// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Archiv um ein Dokument und was fast jedes Format darin braucht
use crate::doc::{Picture, NONE};
use alloc::{format, string::String, vec::Vec};
use grafik::Color;
use ordner::zip::{self, Fault, Item, Source};
use xml::{Id, Tree};

/// Größer darf ausgepackt kein Teil sein.
const MOST: usize = 96 << 20;
/// Bilder werden so weit verkleinert, dass sie hier hineinpassen.
const SIDE: i32 = 1400;
/// So viele Bilder nimmt ein Dokument höchstens mit.
const PICTURES: usize = 60;

struct Bytes<'a>(&'a [u8]);
impl Source for Bytes<'_> {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }
    fn read(&mut self, at: u64, target: &mut [u8]) -> Result<(), u32> {
        let from = usize::try_from(at).ok().and_then(|at| self.0.get(at..)?.get(..target.len())).ok_or(38u32)?;
        target.copy_from_slice(from);
        Ok(())
    }
}
pub struct Store<'a> {
    source: Bytes<'a>,
    items: Vec<Item>,
    names: Vec<String>,
    pub pictures: Vec<Picture>,
    taken: Vec<(String, Option<u32>)>,
}
impl<'a> Store<'a> {
    pub fn new(data: &'a [u8]) -> Option<Self> {
        let mut source = Bytes(data);
        let items = data.starts_with(b"PK").then(|| zip::list(&mut source).ok())??;
        let names = items.iter().map(|item| String::from_utf16_lossy(&item.name).replace('\\', "/")).collect();
        Some(Store { source, items, names, pictures: Vec::new(), taken: Vec::new() })
    }
    fn find(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|one| one.eq_ignore_ascii_case(name))
    }
    pub fn has(&self, name: &str) -> bool {
        self.find(name).is_some()
    }
    pub fn load(&mut self, name: &str) -> Option<Vec<u8>> {
        let at = self.find(name)?;
        let mut out = Vec::new();
        zip::unpack(&mut self.source, &self.items[at], &mut |part| {
            out.extend_from_slice(part);
            if out.len() > MOST { Err(Fault::Bomb) } else { Ok(()) }
        }).ok()?;
        Some(out)
    }
    pub fn tree(&mut self, name: &str) -> Option<Tree> {
        let data = self.load(name)?;
        xml::parse(&xml::decode(&data).ok()?, true).ok()
    }
    /// Wohin die Nummern `rId…` in diesem Teil führen. Was nach draußen zeigt, fehlt.
    pub fn links(&mut self, name: &str) -> Vec<(String, String)> {
        let (folder, file) = name.rsplit_once('/').unwrap_or(("", name));
        let Some(tree) = self.tree(&format!("{folder}/_rels/{file}.rels")) else { return Vec::new() };
        let Some(root) = tree.root() else { return Vec::new() };
        tree.elements(root).filter(|&one| tree.attribute(one, "TargetMode") != Some("External")).filter_map(|one| {
            Some((tree.attribute(one, "Id")?.into(), join(folder, tree.attribute(one, "Target")?)))
        }).collect()
    }
    /// Nimmt ein Bild in die Liste auf und liefert seine Stelle darin.
    /// Je mehr Bilder schon da sind, desto kleiner bleibt das nächste.
    fn side(&self) -> i32 {
        let all: usize = self.pictures.iter().map(|one| one.pixels.len()).sum();
        if all < 12 << 20 { SIDE } else { SIDE / 3 }
    }
    pub fn picture(&mut self, name: &str) -> Option<u32> {
        if let Some(old) = self.taken.iter().find(|one| one.0 == name) {
            return old.1;
        }
        let at = (self.pictures.len() < PICTURES).then(|| self.load(name)).flatten().and_then(|data| image(&data, self.side())).map(|new| {
            self.pictures.push(new);
            self.pictures.len() as u32 - 1
        });
        self.taken.push((name.into(), at));
        at
    }
}
/// Liest ein Bild und verkleinert es, bis keine Seite länger als `side` ist.
fn image(data: &[u8], side: i32) -> Option<Picture> {
    let found = if grafik::png::is_png(data) {
        grafik::png::read_up_to(data, 16_384)
    } else if grafik::jpeg::is_jpeg(data) {
        grafik::jpeg::read_up_to(data, 16_384)
    } else if bilder::webp::is_webp(data) {
        bilder::webp::read_up_to(data, 16_384)
    } else if bilder::tiff::is_tiff(data) {
        grafik::jpeg::turned(bilder::tiff::read_up_to(data, 16_384)?, bilder::tiff::orientation(data))
    } else {
        None
    }?;
    let most = found.width.max(found.height);
    if most <= side {
        return Some(Picture { width: found.width, height: found.height, pixels: found.pixels });
    }
    // Jeder Punkt wird das Mittel der Punkte, die unter ihm liegen.
    let to = |length: i32| (i64::from(length) * i64::from(side) / i64::from(most)).max(1) as i32;
    let (width, height) = (to(found.width), to(found.height));
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        let rows = (i64::from(y) * i64::from(found.height) / i64::from(height)) as i32..((i64::from(y) + 1) * i64::from(found.height) / i64::from(height)) as i32;
        for x in 0..width {
            let columns = (i64::from(x) * i64::from(found.width) / i64::from(width)) as usize..((i64::from(x) + 1) * i64::from(found.width) / i64::from(width)) as usize;
            let (mut sums, mut count) = ([0u64; 4], 0);
            for row in rows.clone() {
                for &pixel in &found.pixels[row as usize * found.width as usize..][columns.clone()] {
                    let clear = u64::from(pixel >> 24);
                    sums[3] += clear;
                    (0..3).for_each(|at| sums[at] += u64::from(pixel >> (8 * at) & 255) * clear);
                    count += 1;
                }
            }
            let solid = sums[3].max(1);
            pixels.push((sums[3] / count.max(1)) as u32 * 0x100_0000 | (sums[2] / solid) as u32 * 0x1_0000 | (sums[1] / solid) as u32 * 0x100 | (sums[0] / solid) as u32);
        }
    }
    Some(Picture { width, height, pixels })
}
/// `../media/bild.png` von `word` aus
pub fn join(folder: &str, to: &str) -> String {
    if let Some(whole) = to.strip_prefix('/') {
        return whole.into();
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in to.split('/') {
        match part {
            ".." => _ = parts.pop(),
            "." | "" => {}
            _ => parts.push(part),
        }
    }
    parts.join("/")
}
/// Der Wert eines Merkmals, egal welches Kürzel davor steht
pub fn value<'a>(tree: &'a Tree, id: Id, name: &str) -> Option<&'a str> {
    tree.attributes(id).iter().find(|one| xml::split(&one.0).1 == name).map(|one| one.1.as_str())
}
pub fn number(tree: &Tree, id: Id, name: &str) -> Option<i32> {
    whole(value(tree, id, name)?)
}
/// Ganze Zahl vor dem Komma, begrenzt auf etwas, mit dem sich rechnen lässt
pub fn whole(text: &str) -> Option<i32> {
    let text = text.trim();
    let text = text.split_once('.').map_or(text, |parts| parts.0);
    Some(text.parse::<i64>().ok()?.clamp(-20_000_000, 20_000_000) as i32)
}
/// Das Merkmal `val` eines Unterelements
pub fn setting<'a>(tree: &'a Tree, of: Id, name: &str) -> Option<&'a str> {
    value(tree, tree.elements(of).find(|&one| tree.local(one) == name)?, "val")
}
pub fn child(tree: &Tree, of: Id, name: &str) -> Option<Id> {
    tree.elements(of).find(|&one| tree.local(one) == name)
}
/// `<w:b/>` und `<w:b w:val="0"/>`
pub fn switch(tree: &Tree, of: Id, name: &str) -> Option<bool> {
    child(tree, of, name).map(|one| !matches!(value(tree, one, "val"), Some("0" | "false" | "off" | "none")))
}
/// `RRGGBB` oder `AARRGGBB`
pub fn color(text: &str) -> Color {
    let text = text.trim_start_matches('#');
    match text.len() {
        6 | 8 => u32::from_str_radix(&text[text.len() - 6..], 16).unwrap_or(NONE),
        _ => NONE,
    }
}
/// Die zwölf Farben eines Designs: dunkel 1, hell 1, dunkel 2, hell 2, sechs Akzente, zwei für Verweise
pub struct Theme(pub [Color; 12]);
impl Theme {
    const NAMES: [&'static str; 12] = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
    pub fn read(tree: Option<Tree>) -> Theme {
        let mut colors = [0, 0xffffff, 0x44546a, 0xe7e6e6, 0x4472c4, 0xed7d31, 0xa5a5a5, 0xffc000, 0x5b9bd5, 0x70ad47, 0x0563c1, 0x954f72];
        if let Some((tree, root)) = tree.and_then(|tree| tree.root().map(|root| (tree, root))) {
            for one in tree.below(root).filter(|&one| tree.is_element(one)) {
                let Some(at) = Self::NAMES.iter().position(|&name| name == tree.local(one)) else { continue };
                let Some(inner) = tree.elements(one).next() else { continue };
                let new = color(value(&tree, inner, "lastClr").or(value(&tree, inner, "val")).unwrap_or(""));
                if new != NONE {
                    colors[at] = new;
                }
            }
        }
        Theme(colors)
    }
    pub fn named(&self, name: &str) -> Color {
        let name = match name {
            "tx1" | "dark1" | "text1" => "dk1",
            "bg1" | "light1" | "background1" => "lt1",
            "tx2" | "dark2" | "text2" => "dk2",
            "bg2" | "light2" | "background2" => "lt2",
            "hyperlink" => "hlink",
            "followedHyperlink" => "folHlink",
            _ => name,
        };
        Self::NAMES.iter().position(|&one| one == name).map_or(NONE, |at| self.0[at])
    }
}
/// Heller mit `parts` über 0, dunkler darunter, in Tausendsteln
pub fn tinted(color: Color, parts: i32) -> Color {
    if color == NONE { NONE } else { grafik::mix(color, if parts > 0 { 0xffffff } else { 0 }, (parts.abs().min(1000) * 255 / 1000) as u32) }
}
