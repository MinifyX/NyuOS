// SPDX-License-Identifier: GPL-2.0-or-later
//! Baumansicht (SysTreeView32)
//!
//! `TREES` ist nie gesperrt, während ein Programm eine Nachricht bekommt. Danach kann alles
//! anders sein, deshalb wird jeder Eintrag neu gesucht.
use crate::{common::*, drag, drag::Press, field::chevron, images, list};
use alloc::{collections::BTreeMap, vec::Vec};
use grafik::{theme, Point, Rect};
use gui::*;
use gui::own_color as color;

const HAS_BUTTONS: u32 = 1;
const LINES_AT_ROOT: u32 = 4;
const NO_DRAG: u32 = 0x10;
const SHOW_ALWAYS: u32 = 0x20;
const CHECKS: u32 = 0x100;
const FULL_ROW: u32 = 0x1000;

/// Zustände eines Eintrags
const SELECTED: u32 = 2;
/// Ausgeschnitten, das Symbol ist blass
const CUT: u32 = 4;
const DROP: u32 = 8;
const BOLD: u32 = 0x10;
const EXPANDED: u32 = 0x20;
const EXPANDED_ONCE: u32 = 0x40;
/// Nummer des Zustandsbilds, 0 = keines
const STATE_IMAGE: u32 = 0xf000;

/// Was in `Item` gilt
const TEXT: u32 = 1;
const IMAGE: u32 = 2;
const DATA: u32 = 4;
const STATE: u32 = 8;
const HANDLE: u32 = 0x10;
const SELECTED_IMAGE: u32 = 0x20;
const CHILDREN: u32 = 0x40;
/// Die Antwort auf eine Frage gilt ab jetzt immer.
const KEEP: u32 = 0x1000;

/// Teile eines Eintrags unter der Maus
const ON_ICON: u32 = 2;
const ON_TEXT: u32 = 4;
const ON_BUTTON: u32 = 0x10;
const ON_STATE: u32 = 0x40;
const ON_ITEM: u32 = ON_ICON | ON_TEXT | ON_STATE;

const ROOT: u64 = 0;
/// TVI_ROOT, TVI_FIRST, TVI_LAST, TVI_SORT
const NAMED: [u64; 4] = [-0x1_0000_i64 as u64, -0xffff_i64 as u64, -0xfffe_i64 as u64, -0xfffd_i64 as u64];
/// Beim Text oder den Bildern: Das Programm wird gefragt.
const ASK: u64 = u64::MAX;

/// TVITEM
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Item {
    mask: u32,
    handle: nt::Word,
    state: u32,
    state_mask: u32,
    text: nt::Word,
    size: i32,
    image: i32,
    selected_image: i32,
    children: i32,
    data: nt::SignedWord,
}
/// NMTREEVIEW
#[repr(C)]
#[derive(Default)]
struct Changed {
    header: Header,
    action: u32,
    old: Item,
    new: Item,
    place: Point,
}
/// NMTVDISPINFO
#[repr(C)]
struct Question {
    header: Header,
    item: Item,
}
/// NMTVKEYDOWN
#[repr(C, packed)]
struct Key {
    header: Header,
    key: u16,
    flags: u32,
}

#[derive(Default)]
struct Node {
    parent: u64,
    children: Vec<u64>,
    /// `None`: Das Programm wird gefragt.
    text: Option<Vec<u16>>,
    state: u32,
    /// Symbol und das für einen gewählten Eintrag. -1: Das Programm wird gefragt.
    images: [i32; 2],
    /// Ob es Kinder gibt, auch wenn noch keine da sind. 0 = es zählen die vorhandenen, -1 = fragen
    more: i32,
    data: i64,
}
struct Tree {
    /// `ROOT` ist nicht zu sehen und enthält die oberste Ebene.
    nodes: BTreeMap<u64, Node>,
    next: u64,
    selected: u64,
    drop: u64,
    top: usize,
    row: i32,
    /// Die Höhe kommt vom Programm.
    fixed: bool,
    indent: i32,
    font: u64,
    colors: [Option<u32>; 2],
    /// Symbole und Zustandsbilder
    images: [u64; 2],
    wide: bool,
    /// Hier ist die Taste gedrückt, `true` = die rechte.
    press: Option<(Press<u64>, bool)>,
    /// Mit rechts wurde gezogen, das Loslassen ist kein Klick mehr.
    dragged: bool,
}
static TREES: Store<Tree> = Store::new();

fn with<T>(handle: u64, work: impl FnOnce(&mut Tree) -> T) -> Option<T> {
    TREES.with(handle, work)
}

impl Tree {
    /// Alle Einträge, die nicht zugeklappt sind, mit ihrer Tiefe
    fn rows(&self) -> Vec<(u64, i32)> {
        let mut rows = Vec::new();
        let mut open: Vec<(u64, i32)> = Vec::new();
        let push = |open: &mut Vec<(u64, i32)>, node: &Node, depth| open.extend(node.children.iter().rev().map(|&c| (c, depth)));
        push(&mut open, &self.nodes[&ROOT], 0);
        while let Some((handle, depth)) = open.pop() {
            rows.push((handle, depth));
            let node = &self.nodes[&handle];
            if node.state & EXPANDED != 0 {
                push(&mut open, node, depth + 1);
            }
        }
        rows
    }
    fn inside(&self, handle: u64, above: u64) -> bool {
        let mut at = handle;
        while at != ROOT {
            if at == above {
                return true;
            }
            at = self.nodes.get(&at).map_or(ROOT, |node| node.parent);
        }
        above == ROOT
    }
    fn has_children(&self, handle: u64) -> bool {
        self.nodes.get(&handle).is_some_and(|node| node.more > 0 || !node.children.is_empty())
    }
    fn beside(&self, handle: u64, step: isize) -> u64 {
        let Some(node) = self.nodes.get(&handle).filter(|_| handle != ROOT) else { return 0 };
        let all = &self.nodes[&node.parent].children;
        let at = all.iter().position(|&other| other == handle).and_then(|at| at.checked_add_signed(step));
        at.and_then(|at| all.get(at)).copied().unwrap_or(0)
    }
    /// Alles, was eine Meldung über einen Eintrag nennt
    fn item(&self, handle: u64) -> Item {
        let Some(node) = self.nodes.get(&handle).filter(|_| handle != ROOT) else { return Item::default() };
        Item { mask: DATA | STATE | HANDLE | IMAGE | SELECTED_IMAGE, handle: handle as nt::Word, state: self.state(handle), state_mask: !0, text: 0,
            size: 0, image: node.images[0], selected_image: node.images[1], children: self.has_children(handle).into(),
            data: node.data as nt::SignedWord }
    }
    fn state(&self, handle: u64) -> u32 {
        let state = self.nodes.get(&handle).map_or(0, |node| node.state);
        state | if handle == self.selected { SELECTED } else { 0 } | if handle == self.drop { DROP } else { 0 }
    }
    /// Linke Kante des Eintrags
    fn left(&self, depth: i32, style: u32) -> i32 {
        let button = i32::from(style & HAS_BUTTONS != 0 && style & LINES_AT_ROOT != 0);
        8 + (depth + button) * self.indent
    }
    /// Linke Kanten von Zustandsbild, Symbol und Text. Was es nicht gibt, ist 0 breit.
    fn edges(&self, item: u64, depth: i32, style: u32) -> [i32; 3] {
        let start = self.left(depth, style);
        let side = |which: usize| images::size_of(self.images[which]).map(|side| side.0);
        let marked = self.nodes.get(&item).is_some_and(|node| node.state & STATE_IMAGE != 0);
        let state = side(1).or((style & CHECKS != 0).then_some(16)).filter(|_| marked).map_or(0, |width| width + if side(1).is_some() { 0 } else { 6 });
        [start, start + state, start + state + side(0).map_or(0, |width| width + 3)]
    }
    fn page(&self, area: &Rect) -> usize {
        (area.height() / self.row).max(1) as usize
    }
}

/// Höhe einer Zeile zur Schrift
unsafe fn row_height(font: u64) -> i32 {
    measure(font, &[32])[1] + 8
}

/// Passt die Zeilen an Schrift und Bilder an, wenn das Programm keine eigene Höhe will.
unsafe fn fit(handle: u64) {
    let Some((font, lists)) = with(handle, |tree| (tree.font, tree.images)) else { return };
    let high = lists.iter().filter_map(|&list| images::size_of(list)).map(|side| side.1).fold(row_height(font), i32::max);
    with(handle, |tree| if !tree.fixed {
        tree.row = high;
    });
    update(handle);
}

/// Text eines Eintrags. Kennt ihn nur das Programm, wird es gefragt.
unsafe fn text(handle: u64, item: u64) -> Vec<u16> {
    let Some((text, data, wide)) = with(handle, |tree| {
        tree.nodes.get(&item).map(|node| (node.text.clone(), node.data, tree.wide))
    }).flatten() else {
        return Vec::new();
    };
    if let Some(text) = text {
        return text;
    }
    let mut buffer = [0u16; 260];
    let mut question = Question { header: Header::default(),
        item: Item { mask: TEXT, handle: item as nt::Word, text: (buffer.as_mut_ptr() as u64) as nt::Word, size: 260, data: data as nt::SignedWord, ..Item::default() } };
    notify(handle, if wide { -452 } else { -403 }, &mut question);
    read_text(client::sign(question.item.text), wide)
}
/// Symbol eines Eintrags, `chosen`: das für einen gewählten
unsafe fn image(handle: u64, item: u64, chosen: bool) -> i32 {
    let Some((image, mut asked, wide)) = with(handle, |tree| {
        tree.nodes.get(&item).map(|node| (node.images[usize::from(chosen)], tree.item(item), tree.wide))
    }).flatten() else {
        return -2;
    };
    if image != -1 {
        return image;
    }
    asked.mask = if chosen { SELECTED_IMAGE } else { IMAGE };
    let mut question = Question { header: Header::default(), item: asked };
    notify(handle, if wide { -452 } else { -403 }, &mut question);
    let image = if chosen { question.item.selected_image } else { question.item.image };
    if question.item.mask & KEEP != 0 {
        with(handle, |tree| tree.nodes.get_mut(&item).map(|node| node.images[usize::from(chosen)] = image));
    }
    image
}
/// Bildlaufleiste und Bild an den neuen Inhalt anpassen
unsafe fn update(handle: u64) {
    let area = size(handle);
    let bar = with(handle, |tree| {
        let (count, page) = (tree.rows().len(), tree.page(&area));
        tree.top = tree.top.min(count.saturating_sub(page));
        (count, page, tree.top)
    });
    let Some((count, page, top)) = bar else { return };
    SetScrollInfo(handle, 1, &Scroll { size: 28, mask: 7, min: 0, max: count.max(1) as i32 - 1, page: page as u32,
        position: top as i32, track: 0 }, 1);
    InvalidateRect(handle, core::ptr::null(), 1);
}
/// Klappt alles darüber auf und rollt hin.
unsafe fn show(handle: u64, item: u64) {
    let area = size(handle);
    with(handle, |tree| {
        let mut at = tree.nodes.get(&item).map_or(ROOT, |node| node.parent);
        while at != ROOT {
            let node = tree.nodes.get_mut(&at).unwrap();
            node.state |= EXPANDED | EXPANDED_ONCE;
            at = node.parent;
        }
        let Some(at) = tree.rows().iter().position(|row| row.0 == item) else { return };
        tree.top = tree.top.clamp((at + 1).saturating_sub(tree.page(&area)), at);
    });
    update(handle);
}
/// `action`: 0 durch das Programm, 1 mit der Maus, 2 mit der Tastatur
unsafe fn select(handle: u64, item: u64, action: u32) -> bool {
    let entry = with(handle, |tree| {
        if tree.selected == item || item != 0 && !tree.nodes.contains_key(&item) {
            return Err(tree.selected == item);
        }
        Ok((Changed { action, old: tree.item(tree.selected), new: tree.item(item), ..Changed::default() }, tree.wide))
    });
    let (mut entry, wide) = match entry {
        Some(Ok(entry)) => entry,
        Some(Err(same)) => return same,
        None => return false,
    };
    if notify(handle, if wide { -450 } else { -401 }, &mut entry) != 0 {
        return false; // Das Programm will es nicht.
    }
    let changed = with(handle, |tree| {
        let there = item == 0 || tree.nodes.contains_key(&item);
        if there {
            tree.selected = item;
        }
        there
    });
    if changed != Some(true) {
        return false;
    }
    if item != 0 {
        show(handle, item);
    } else {
        update(handle);
    }
    notify(handle, if wide { -451 } else { -402 }, &mut entry);
    true
}
/// `how`: 1 zu, 2 auf, 3 wechseln, dazu 0x8000 Kinder löschen
unsafe fn expand(handle: u64, item: u64, how: u32, ask: bool) -> bool {
    let entry = with(handle, |tree| {
        let node = tree.nodes.get(&item).filter(|_| item != ROOT && tree.has_children(item))?;
        let open = node.state & EXPANDED != 0;
        let to = match how & 3 {
            1 => false,
            2 => true,
            _ => !open,
        };
        // Macht es das Programm selbst, gibt es nur beim ersten Aufklappen eine Meldung.
        let ask = ask || node.state & EXPANDED_ONCE == 0;
        (open != to).then(|| (to, ask, tree.wide, tree.item(item)))
    }).flatten();
    let Some((to, ask, wide, new)) = entry else { return false };
    let mut entry = Changed { action: if to { 2 } else { 1 }, new, ..Changed::default() };
    if ask && notify(handle, if wide { -454 } else { -405 }, &mut entry) != 0 {
        return false;
    }
    let inside = with(handle, |tree| {
        let inside = tree.selected != item && tree.inside(tree.selected, item);
        if let Some(node) = tree.nodes.get_mut(&item) {
            node.state = if to { node.state | EXPANDED | EXPANDED_ONCE } else { node.state & !EXPANDED };
        }
        inside
    });
    // Die Auswahl darf nicht verschwinden.
    if !to && inside == Some(true) {
        select(handle, item, 0);
    }
    if ask {
        entry.new = with(handle, |tree| tree.item(item)).unwrap_or_default();
        notify(handle, if wide { -455 } else { -406 }, &mut entry);
    }
    if !to && how & 0x8000 != 0 {
        let children = with(handle, |tree| tree.nodes.get_mut(&item).map(|node| {
            node.state &= !EXPANDED_ONCE;
            node.children.clone()
        })).flatten();
        children.unwrap_or_default().into_iter().for_each(|child| delete(handle, child));
    }
    update(handle);
    true
}
/// Löscht einen Eintrag mit allem darunter, die Kinder zuerst.
unsafe fn delete(handle: u64, item: u64) {
    let Some((gone, next, wide)) = with(handle, |tree| {
        if !tree.nodes.contains_key(&item) {
            return None;
        }
        let mut gone = Vec::new();
        let mut open = alloc::vec![item];
        while let Some(at) = open.pop() {
            gone.push(at);
            open.extend(&tree.nodes[&at].children);
        }
        gone.reverse();
        gone.retain(|&at| at != ROOT);
        // Verliert die Auswahl ihren Eintrag, geht sie zum Nachbarn oder darüber.
        let near = [tree.beside(item, 1), tree.beside(item, -1), tree.nodes[&item].parent];
        let next = tree.inside(tree.selected, item).then(|| near.into_iter().find(|&at| at != 0).unwrap_or(0));
        Some((gone, next.filter(|_| tree.selected != 0), tree.wide))
    }).flatten() else {
        return;
    };
    if let Some(next) = next {
        if !select(handle, next, 0) {
            with(handle, |tree| tree.selected = 0);
        }
    }
    for at in gone {
        let Some(old) = with(handle, |tree| {
            let old = tree.item(at);
            let node = tree.nodes.remove(&at)?;
            if let Some(parent) = tree.nodes.get_mut(&node.parent) {
                parent.children.retain(|&child| child != at);
            }
            // Was das Programm inzwischen darunter eingefügt hat, hinge sonst in der Luft.
            for child in &node.children {
                if let Some(child) = tree.nodes.get_mut(child) {
                    child.parent = ROOT;
                }
            }
            tree.nodes.get_mut(&ROOT).unwrap().children.extend(node.children);
            if tree.selected == at {
                tree.selected = 0;
            }
            if tree.drop == at {
                tree.drop = 0;
            }
            Some(old)
        }).flatten() else {
            continue;
        };
        notify(handle, if wide { -458 } else { -409 }, &mut Changed { old, ..Changed::default() });
    }
    update(handle);
}

/// Übernimmt, was `item.mask` nennt.
unsafe fn apply(node: &mut Node, item: &Item, text: Option<Vec<u16>>) {
    if item.mask & TEXT != 0 {
        node.text = text;
    }
    if item.mask & IMAGE != 0 {
        node.images[0] = item.image;
    }
    if item.mask & SELECTED_IMAGE != 0 {
        node.images[1] = item.selected_image;
    }
    if item.mask & DATA != 0 {
        node.data = i64::from(item.data);
    }
    if item.mask & CHILDREN != 0 {
        node.more = item.children;
    }
    if item.mask & STATE != 0 {
        node.state = (node.state & !item.state_mask | item.state & item.state_mask) & !(SELECTED | DROP);
    }
}
unsafe fn given_text(item: &Item, wide: bool) -> Option<Vec<u16>> {
    (item.mask & TEXT != 0 && item.text != ASK as nt::Word).then(|| read_text(client::sign(item.text), wide))
}
/// TVINSERTSTRUCT: worunter, wohinter, dann der Eintrag
unsafe fn insert(handle: u64, data: i64, wide: bool) -> u64 {
    let data = data as *const nt::Word;
    let (parent, after, item) = (client::sign(data.read()), client::sign(data.add(1).read()), data.add(2).cast::<Item>().read());
    let parent = if parent == NAMED[0] { ROOT } else { parent };
    let text = given_text(&item, wide);
    let sorted = after == NAMED[3];
    let checks = style(handle) & CHECKS != 0;
    let key = |text: &Option<Vec<u16>>| -> Vec<u16> { text.iter().flatten().flat_map(|&c| lower(c)).collect() };
    let new = with(handle, |tree| {
        let siblings = &tree.nodes.get(&parent)?.children;
        let at = match after {
            after if after == NAMED[1] => 0,
            _ if sorted => siblings.iter().position(|child| key(&tree.nodes[child].text) > key(&text)).unwrap_or(siblings.len()),
            _ => siblings.iter().position(|&child| child == after).map_or(siblings.len(), |at| at + 1),
        };
        let new = tree.next;
        tree.next += 16;
        let mut node = Node { parent, text: Some(Vec::new()), ..Node::default() };
        apply(&mut node, &item, text);
        if checks && node.state & STATE_IMAGE == 0 {
            node.state |= 0x1000; // ein leeres Kästchen
        }
        tree.nodes.insert(new, node);
        tree.nodes.get_mut(&parent).unwrap().children.insert(at, new);
        Some(new)
    }).flatten().unwrap_or(0);
    update(handle);
    if new != 0 && item.mask & STATE != 0 && item.state & item.state_mask & SELECTED != 0 {
        select(handle, new, 0);
    }
    new
}
unsafe fn get(handle: u64, item: *mut Item, wide: bool) -> bool {
    let item = &mut *item;
    let Some(found) = with(handle, |tree| tree.nodes.contains_key(&client::sign(item.handle)).then(|| tree.item(client::sign(item.handle)))).flatten() else {
        return false;
    };
    if item.mask & TEXT != 0 && item.text != 0 && item.size > 0 {
        let text = text(handle, client::sign(item.handle));
        let room = item.size as usize - 1;
        write_text(&text, client::sign(item.text), room + 1, wide);
    }
    if item.mask & IMAGE != 0 {
        item.image = image(handle, client::sign(item.handle), false);
    }
    if item.mask & SELECTED_IMAGE != 0 {
        item.selected_image = image(handle, client::sign(item.handle), true);
    }
    if item.mask & CHILDREN != 0 {
        item.children = found.children;
    }
    if item.mask & DATA != 0 {
        item.data = found.data;
    }
    item.state = if item.mask & STATE != 0 { found.state & item.state_mask } else { found.state };
    true
}
unsafe fn set(handle: u64, item: *const Item, wide: bool) -> bool {
    let item = item.read();
    let text = given_text(&item, wide);
    let done = with(handle, |tree| {
        let node = tree.nodes.get_mut(&client::sign(item.handle)).filter(|_| item.handle != ROOT as nt::Word)?;
        apply(node, &item, text);
        if item.mask & STATE != 0 && item.state_mask & DROP != 0 {
            tree.drop = if item.state & DROP != 0 { client::sign(item.handle) } else { 0 };
        }
        Some(())
    }).flatten();
    if done.is_some() && item.mask & STATE != 0 && item.state_mask & item.state & SELECTED != 0 {
        select(handle, client::sign(item.handle), 0);
    }
    update(handle);
    done.is_some()
}
unsafe fn next(handle: u64, how: u64, item: u64) -> u64 {
    let area = size(handle);
    with(handle, |tree| {
        let item = if item == NAMED[0] { ROOT } else { item };
        let first = |handle: u64| tree.nodes.get(&handle).and_then(|node| node.children.first()).copied().unwrap_or(0);
        let rows = |step: isize| {
            let rows = tree.rows();
            let at = rows.iter().position(|row| row.0 == item).and_then(|at| at.checked_add_signed(step));
            at.and_then(|at| rows.get(at)).map_or(0, |row| row.0)
        };
        match how {
            0 => first(ROOT),
            1 => tree.beside(item, 1),
            2 => tree.beside(item, -1),
            3 => tree.nodes.get(&item).map_or(0, |node| node.parent),
            4 => first(item),
            5 => tree.rows().get(tree.top).map_or(0, |row| row.0),
            6 => rows(1),
            7 => rows(-1),
            8 => tree.drop,
            9 => tree.selected,
            10 => tree.rows().iter().take(tree.top + tree.page(&area)).last().map_or(0, |row| row.0),
            _ => 0,
        }
    }).unwrap_or(0)
}
/// Fläche der Zeile oder nur ihres Texts
unsafe fn area(handle: u64, item: u64, only_text: bool) -> Option<Rect> {
    let (all, style) = (size(handle), style(handle));
    let label = text(handle, item);
    let (row, left, font) = with(handle, |tree| {
        let (at, depth) = tree.rows().iter().enumerate().find(|(_, row)| row.0 == item).map(|(at, row)| (at, row.1))?;
        let top = (at as i32 - tree.top as i32) * tree.row;
        let row = Rect { top, bottom: top + tree.row, ..all };
        (row.bottom > 0 && row.top < all.bottom).then(|| (row, tree.edges(item, depth, style)[2], tree.font))
    }).flatten()?;
    Some(if only_text { Rect { left, right: left + measure(font, &label)[0] + 12, ..row } } else { row })
}
/// Eintrag unter der Maus und welcher Teil davon: `ON_…`, 8 davor, 0x20 dahinter
unsafe fn hit(handle: u64, x: i32, y: i32) -> (u64, u32) {
    let (all, style) = (size(handle), style(handle));
    if !all.contains(x, y) {
        let across = if x < 0 { 0x800 } else if x >= all.right { 0x400 } else { 0 };
        return (0, across | if y < 0 { 0x100 } else if y >= all.bottom { 0x200 } else { 0 });
    }
    let found = with(handle, |tree| {
        let rows = tree.rows();
        let &(item, depth) = rows.get(tree.top + (y / tree.row) as usize)?;
        let button = style & HAS_BUTTONS != 0 && tree.has_children(item);
        Some((item, tree.edges(item, depth, style), tree.indent, button))
    }).flatten();
    let Some((item, [start, icon, left], indent, button)) = found else { return (0, 1) };
    let right = area(handle, item, true).map_or(left, |area| area.right);
    (item, match x {
        x if x >= right => 0x20,
        x if x >= left => ON_TEXT,
        x if x >= icon => ON_ICON,
        x if x >= start => ON_STATE,
        x if button && x >= start - indent => ON_BUTTON,
        _ => 8,
    })
}

/// Das nächste Zustandsbild, bei Kästchen an oder aus
unsafe fn toggle(handle: u64, item: u64) {
    with(handle, |tree| {
        let count = if tree.images[1] != 0 { images::ImageList_GetImageCount(tree.images[1]) as u32 } else { 3 };
        if let Some(node) = tree.nodes.get_mut(&item) {
            let next = (node.state >> 12 & 15) % count.clamp(2, 16).saturating_sub(1) + 1;
            node.state = node.state & !STATE_IMAGE | next << 12;
        }
    });
    repaint(handle);
}
/// TVN_BEGINDRAG und TVN_BEGINRDRAG, das Programm übernimmt.
unsafe fn begin_drag(handle: u64, press: Press<u64>, right: bool) {
    let Some((new, wide)) = with(handle, |tree| (tree.item(press.item), tree.wide)) else { return };
    if new.handle != 0 {
        let place = Point { x: press.x, y: press.y };
        notify(handle, if wide { -456 } else { -407 } - i32::from(right), &mut Changed { new, place, ..Changed::default() });
    }
}

unsafe fn paint(handle: u64) {
    let (all, style) = (size(handle), style(handle));
    let rows = with(handle, |tree| {
        let rows = tree.rows().into_iter().skip(tree.top).take(tree.page(&all) + 1);
        let rows: Vec<_> = rows.map(|(item, depth)| {
            let button = style & HAS_BUTTONS != 0 && tree.has_children(item);
            (item, tree.edges(item, depth, style), tree.state(item), button)
        }).collect();
        (rows, tree.row, tree.indent, tree.font, tree.colors, tree.drop != 0, tree.images)
    });
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    if let Some((rows, height, indent, font, colors, dropping, lists)) = rows {
        let back = colors[0].unwrap_or(color(theme::SURFACE));
        fill(dc, &all, back);
        SetBkMode(dc, 1);
        let old = SelectObject(dc, font);
        let focus = GetFocus() == handle;
        for (i, (item, [start, icon, left], state, button)) in rows.into_iter().enumerate() {
            let label = text(handle, item);
            let row = Rect { top: i as i32 * height, bottom: (i as i32 + 1) * height, ..all };
            let mut size = [0; 2];
            GetTextExtentPoint32W(dc, label.as_ptr(), label.len() as i32, &mut size);
            let mut place = Rect { left, right: left + size[0] + 12, ..row };
            let mut ink = colors[1].unwrap_or(color(theme::INK));
            let marked = state & DROP != 0 || state & SELECTED != 0 && (focus || style & SHOW_ALWAYS != 0);
            // Beim Ziehen ist nur das Ziel gefüllt.
            let strong = marked && (state & DROP != 0 || focus && !dropping);
            if marked {
                let mark = if strong { crate::accent() } else { theme::HAIRLINE };
                let wide = if style & FULL_ROW != 0 { row } else { place };
                let mark = color(mark);
                round(dc, &Rect { top: wide.top + 1, bottom: wide.bottom - 1, ..wide }, 6, mark, mark);
                if strong {
                    ink = color(theme::ON_ACCENT);
                }
            }
            if IsWindowEnabled(handle) == 0 {
                ink = color(theme::FAINT);
            }
            if button {
                arrow(dc, start - indent / 2, row.top + height / 2, state & EXPANDED != 0, strong && style & FULL_ROW != 0);
            }
            if icon > start {
                let number = (state >> 12 & 15) as i32;
                match images::size_of(lists[1]) {
                    Some(side) => drop(images::draw(dc, lists[1], number, start, row.top + (height - side.1) / 2, false)),
                    None => list::check(dc, start, row.top + (height - 16) / 2, number > 1),
                }
            }
            if let Some(side) = images::size_of(lists[0]) {
                let number = image(handle, item, state & SELECTED != 0);
                images::draw(dc, lists[0], number, icon, row.top + (height - side.1) / 2, state & CUT != 0);
            }
            SetTextColor(dc, ink);
            place.left += 6;
            DrawTextW(dc, label.as_ptr(), label.len() as i32, &mut place, 0x924); // links, mittig, eine Zeile, & bleibt
            if state & BOLD != 0 {
                // Fett heißt hier: noch einmal, einen Punkt daneben
                place.left += 1;
                DrawTextW(dc, label.as_ptr(), label.len() as i32, &mut place, 0x924);
            }
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}
/// Kleiner Winkel nach rechts oder unten
unsafe fn arrow(dc: u64, x: i32, y: i32, open: bool, on_mark: bool) {
    let ink = if on_mark { theme::ON_ACCENT } else { theme::MUTED };
    chevron(dc, x, y, if open { &[(-4, -2), (0, 2), (4, -2)] } else { &[(-2, -4), (2, 0), (-2, 4)] }, ink);
}

unsafe fn key(handle: u64, key: u64) {
    notify(handle, -412, &mut Key { header: Header::default(), key: key as u16, flags: 0 });
    let area = size(handle);
    let Some((rows, now, page)) = with(handle, |tree| (tree.rows(), tree.selected, tree.page(&area))) else { return };
    let Some(last) = rows.len().checked_sub(1) else { return };
    let at = rows.iter().position(|row| row.0 == now);
    let to = match key {
        0x26 => at.map_or(0, |at| at.saturating_sub(1)),
        0x28 => at.map_or(0, |at| at + 1),
        0x21 => at.map_or(0, |at| at.saturating_sub(page - 1)),
        0x22 => at.map_or(0, |at| at + (page - 1).max(1)),
        0x24 => 0,
        0x23 => last,
        0x20 if style(handle) & CHECKS != 0 => return toggle(handle, now),
        // Links klappt zu oder geht nach oben, rechts klappt auf oder geht hinein.
        0x25 => {
            if !expand(handle, now, 1, true) {
                let parent = next(handle, 3, now);
                if parent != 0 {
                    select(handle, parent, 2);
                }
            }
            return;
        }
        0x27 => {
            if !expand(handle, now, 2, true) {
                let child = next(handle, 4, now);
                if child != 0 {
                    select(handle, child, 2);
                }
            }
            return;
        }
        0x6b | 0x6d => {
            expand(handle, now, if key == 0x6b { 2 } else { 1 }, true);
            return;
        }
        0x0d => {
            simple(handle, -4);
            return;
        }
        _ => return,
    };
    select(handle, rows[to.min(last)].0, 2);
}
/// Getippter Buchstabe: der nächste Eintrag, der so anfängt
unsafe fn typed(handle: u64, unit: u16) {
    let Some((rows, now)) = with(handle, |tree| (tree.rows(), tree.selected)) else { return };
    let at = rows.iter().position(|row| row.0 == now).map_or(0, |at| at + 1);
    let wanted: Vec<u16> = lower(unit).collect();
    for i in 0..rows.len() {
        let item = rows[(at + i) % rows.len()].0;
        let label = text(handle, item);
        if label.first().is_some_and(|&first| lower(first).eq(wanted.iter().copied())) {
            select(handle, item, 2);
            return;
        }
    }
}

#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    const TRUE: i64 = 1;
    match message {
        // WM_NCCREATE
        0x81 => {
            let font = GetStockObject(17);
            let nodes = BTreeMap::from([(ROOT, Node { state: EXPANDED, ..Node::default() })]);
            let tree = Tree { nodes, next: 0x1_0000, selected: 0, drop: 0, top: 0, row: row_height(font), fixed: false, indent: 20, font,
                colors: [None; 2], images: [0; 2], wide: true, press: None, dragged: false };
            TREES.add(handle, tree);
            DefWindowProcW(handle, message, first, second)
        }
        // WM_CREATE
        1 => {
            let wide = wants_wide(handle);
            with(handle, |tree| tree.wide = wide);
            0
        }
        // WM_NOTIFYFORMAT mit NF_REQUERY
        0x55 if second == 4 => {
            let wide = wants_wide(handle);
            with(handle, |tree| tree.wide = wide);
            if wide { 2 } else { 1 }
        }
        // WM_DESTROY
        2 => {
            // Erst leeren, dabei erfährt das Programm von jedem Eintrag.
            with(handle, |tree| tree.selected = 0);
            delete(handle, ROOT);
            0
        }
        // WM_NCDESTROY
        0x82 => {
            TREES.remove(handle);
            DefWindowProcW(handle, message, first, second)
        }
        // WM_SIZE, WM_ENABLE
        5 | 0xa => {
            update(handle);
            0
        }
        // WM_PAINT, WM_ERASEBKGND
        0xf => {
            paint(handle);
            0
        }
        0x14 => TRUE,
        // WM_SETFONT, WM_GETFONT
        0x30 => {
            let font = if first == 0 { GetStockObject(17) } else { first };
            with(handle, |tree| tree.font = font);
            fit(handle);
            0
        }
        0x31 => with(handle, |tree| tree.font).unwrap_or(0) as i64,
        // WM_GETDLGCODE: Pfeile und Buchstaben
        0x87 => 0x81,
        // WM_SETFOCUS, WM_KILLFOCUS
        7 | 8 => {
            InvalidateRect(handle, core::ptr::null(), 1);
            simple(handle, if message == 7 { -7 } else { -8 });
            0
        }
        // WM_KEYDOWN, WM_CHAR
        0x100 => {
            key(handle, first);
            0
        }
        // Die Leertaste hat schon beim Drücken umgeschaltet.
        0x102 if first == 0x20 && style(handle) & CHECKS != 0 => 0,
        0x102 => {
            typed(handle, first as u16);
            0
        }
        // WM_LBUTTONDOWN, WM_LBUTTONDBLCLK
        0x201 | 0x203 => {
            SetFocus(handle);
            let (item, part) = hit(handle, low(second), high(second));
            if simple(handle, if message == 0x201 { -2 } else { -3 }) != 0 {
                return 0;
            }
            let row = style(handle) & FULL_ROW != 0;
            if part & ON_BUTTON != 0 {
                expand(handle, item, 3, true);
            } else if part & ON_STATE != 0 && style(handle) & CHECKS != 0 {
                toggle(handle, item);
            } else if part & ON_ITEM != 0 || row && item != 0 {
                select(handle, item, 1);
                if message == 0x203 {
                    expand(handle, item, 3, true);
                } else if style(handle) & NO_DRAG == 0 && GetCapture() == 0 {
                    // Ab hier kann es ein Ziehen werden.
                    if with(handle, |tree| tree.press = Some((Press { item, x: low(second), y: high(second) }, false))).is_some() {
                        SetCapture(handle);
                    }
                }
            }
            0
        }
        // WM_MOUSEMOVE, WM_LBUTTONUP, WM_CAPTURECHANGED
        0x200 | 0x202 | 0x215 => {
            let (x, y) = (low(second), high(second));
            let held = |right: bool| message == 0x200 && first & if right { 2 } else { 1 } != 0;
            let press = with(handle, |tree| tree.press.take_if(|(press, right)| !held(*right) || press.is_far(x, y))).flatten();
            if let Some((press, right)) = press.filter(|_| message != 0x215) {
                with(handle, |tree| tree.dragged = right && held(right));
                ReleaseCapture();
                if held(right) {
                    begin_drag(handle, press, right);
                }
            }
            DefWindowProcW(handle, message, first, second)
        }
        // WM_RBUTTONDOWN: Ob es ein Klick wird oder ein Ziehen, zeigt sich erst danach.
        0x204 => {
            SetFocus(handle);
            let (item, part) = hit(handle, low(second), high(second));
            let grabbed = style(handle) & NO_DRAG == 0 && GetCapture() == 0
                && (part & ON_ITEM != 0 || style(handle) & FULL_ROW != 0 && item != 0);
            with(handle, |tree| {
                tree.dragged = false;
                tree.press = grabbed.then_some((Press { item, x: low(second), y: high(second) }, true));
            });
            if grabbed {
                SetCapture(handle);
            }
            DefWindowProcW(handle, message, first, second)
        }
        // WM_RBUTTONUP
        0x205 => {
            if with(handle, |tree| tree.press.take()).flatten().is_some() {
                ReleaseCapture();
            }
            if with(handle, |tree| core::mem::take(&mut tree.dragged)) == Some(true) || simple(handle, -5) != 0 {
                return 0;
            }
            DefWindowProcW(handle, message, first, second) // schickt WM_CONTEXTMENU
        }
        // WM_VSCROLL, WM_MOUSEWHEEL
        0x115 | 0x20a => {
            let area = size(handle);
            let mut bar = Scroll { size: 28, mask: 0x10, ..Scroll::default() };
            GetScrollInfo(handle, 1, &mut bar);
            with(handle, |tree| {
                let page = tree.page(&area) as i64;
                let (now, far) = (tree.top as i64, tree.rows().len() as i64 - page);
                let to = match first & 0xffff {
                    _ if message == 0x20a => now - i64::from(high(first as i64)) * 3 / 120,
                    0 => now - 1,
                    1 => now + 1,
                    2 => now - page,
                    3 => now + page,
                    4 | 5 => bar.track.into(),
                    6 => 0,
                    7 => far,
                    _ => now,
                };
                tree.top = to.min(far).max(0) as usize;
            });
            update(handle);
            0
        }
        // TVM_INSERTITEM
        0x1100 | 0x1132 => insert(handle, second, message == 0x1132) as i64,
        // TVM_DELETEITEM
        0x1101 => {
            let item = second as u64;
            delete(handle, if item == NAMED[0] || item == 0 { ROOT } else { item });
            TRUE
        }
        // TVM_EXPAND
        0x1102 => expand(handle, second as u64, first as u32, false).into(),
        // TVM_GETITEMRECT: Der Eintrag steht dort, wo das Ergebnis hinkommt.
        0x1104 => {
            let item = client::sign((second as *const nt::Word).read_unaligned());
            let Some(area) = area(handle, item, first != 0) else { return 0 };
            (second as *mut Rect).write_unaligned(area);
            TRUE
        }
        0x1105 => with(handle, |tree| tree.nodes.len() as i64 - 1).unwrap_or(0),
        0x1106 => with(handle, |tree| tree.indent.into()).unwrap_or(0),
        0x1107 => {
            with(handle, |tree| tree.indent = (first as i32).clamp(20, 400));
            update(handle);
            0
        }
        // TVM_GETIMAGELIST, TVM_SETIMAGELIST: 0 Symbole, 2 Zustandsbilder
        0x1108 | 0x1109 if first != 0 && first != 2 => 0,
        0x1108 => with(handle, |tree| tree.images[first as usize / 2] as i64).unwrap_or(0),
        0x1109 => {
            let old = with(handle, |tree| core::mem::replace(&mut tree.images[first as usize / 2], second as u64)).unwrap_or(0);
            fit(handle);
            old as i64
        }
        // TVM_GETNEXTITEM
        0x110a => next(handle, first, second as u64) as i64,
        // TVM_SELECTITEM: auswählen, Ziel beim Ziehen, nach oben rollen
        0x110b => match first & 0xff {
            9 => select(handle, second as u64, 0).into(),
            8 => {
                with(handle, |tree| tree.drop = second as u64);
                update(handle);
                TRUE
            }
            5 => {
                show(handle, second as u64);
                with(handle, |tree| {
                    tree.top = tree.rows().iter().position(|row| row.0 == second as u64).unwrap_or(tree.top);
                });
                update(handle);
                TRUE
            }
            _ => 0,
        },
        // TVM_CREATEDRAGIMAGE
        0x1112 => {
            let (label, font) = (text(handle, second as u64), with(handle, |tree| tree.font).unwrap_or(0));
            if with(handle, |tree| tree.nodes.contains_key(&(second as u64)) && second != 0) != Some(true) {
                return 0;
            }
            let list = with(handle, |tree| tree.images[0]).unwrap_or(0);
            let icon = if list != 0 { image(handle, second as u64, false) } else { -2 };
            drag::card(font, &label, (icon >= 0).then_some((list, icon))) as i64
        }
        // TVM_GETITEM, TVM_SETITEM
        0x110c | 0x113e => get(handle, second as *mut Item, message == 0x113e).into(),
        0x110d | 0x113f => set(handle, second as *const Item, message == 0x113f).into(),
        // TVM_GETVISIBLECOUNT
        0x1110 => {
            let area = size(handle);
            with(handle, |tree| tree.page(&area) as i64).unwrap_or(0)
        }
        // TVM_HITTEST: Stelle, Teil, Eintrag
        0x1111 => {
            let place = second as *mut i32;
            let (item, part) = hit(handle, place.read(), place.add(1).read());
            place.add(2).write(part as i32);
            (second as *mut u8).add(8 + size_of::<nt::Word>()).cast::<nt::Word>().write(item as nt::Word);
            item as i64
        }
        // TVM_SORTCHILDREN
        0x1113 => {
            with(handle, |tree| {
                let parent = if second as u64 == NAMED[0] { ROOT } else { second as u64 };
                let Some(mut all) = tree.nodes.get(&parent).map(|node| node.children.clone()) else { return };
                all.sort_by_cached_key(|child| -> Vec<u16> {
                    tree.nodes[child].text.iter().flatten().flat_map(|&c| lower(c)).collect()
                });
                tree.nodes.get_mut(&parent).unwrap().children = all;
            });
            update(handle);
            TRUE
        }
        // TVM_ENSUREVISIBLE
        0x1114 => {
            show(handle, second as u64);
            TRUE
        }
        // TVM_SETITEMHEIGHT, TVM_GETITEMHEIGHT
        0x111b => {
            let old = with(handle, |tree| {
                tree.fixed = first as i32 != -1;
                core::mem::replace(&mut tree.row, (first as i32).clamp(1, 1000))
            });
            fit(handle);
            old.unwrap_or(0).into()
        }
        0x111c => with(handle, |tree| tree.row.into()).unwrap_or(0),
        // Farben für Hintergrund und Text, -1 = die üblichen
        0x111d | 0x111e => {
            let new = Some(second as u32).filter(|&color| color != u32::MAX);
            let old = with(handle, |tree| core::mem::replace(&mut tree.colors[message as usize - 0x111d], new)).flatten();
            InvalidateRect(handle, core::ptr::null(), 1);
            old.map_or(-1, i64::from)
        }
        0x111f | 0x1120 => with(handle, |tree| tree.colors[message as usize - 0x111f]).flatten().map_or(-1, i64::from),
        // TVM_GETITEMSTATE: Die neue Fassung bei Windows übergeht die Maske, die alte und die Beschreibung nicht.
        0x1127 => with(handle, |tree| i64::from(tree.state(first) & second as u32)).unwrap_or(0),
        // CCM_SETUNICODEFORMAT, CCM_GETUNICODEFORMAT
        0x2005 => with(handle, |tree| core::mem::replace(&mut tree.wide, first != 0).into()).unwrap_or(0),
        0x2006 => with(handle, |tree| tree.wide.into()).unwrap_or(0),
        _ => DefWindowProcW(handle, message, first, second),
    }
}
