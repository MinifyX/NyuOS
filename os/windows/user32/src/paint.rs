// SPDX-License-Identifier: GPL-2.0-or-later
//! Was neu gezeichnet werden muss, DCs für Fenster und der Weg auf den Bildschirm
use crate::{message::*, window::{Window, WS_CHILD, WS_VISIBLE}, *};

const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;

pub struct Context {
    pub dc: u64,
    pub window: u64,
    /// Von `BeginPaint`, sonst von `GetDC`
    painting: bool,
    /// Auch der Rahmen, der Ursprung ist die Ecke des ganzen Fensters.
    whole: bool,
}

impl State {
    /// `rect` gilt im Inhalt des Fensters.
    pub fn invalidate(&mut self, handle: u64, rect: &Rect, erase: bool) {
        if !self.is_visible(handle) {
            return; // Beim Zeigen wird ohnehin alles neu.
        }
        let Some(window) = self.windows.get_mut(&handle) else { return };
        let rect = rect.meet(&window.size());
        if rect.is_empty() {
            return;
        }
        window.update = window.update.join(&rect);
        window.erase |= erase;
        let (owner, clips) = (window.thread, window.has(WS_CLIPCHILDREN));
        if !clips {
            // Das Fenster zeichnet gleich über seine Kinder.
            for child in window.children.clone() {
                let Some(client) = self.windows.get(&child).map(|child| child.client) else { continue };
                self.invalidate(child, &rect.moved(-client.left, -client.top), erase);
                let child = self.windows.get_mut(&child).unwrap();
                child.frame_dirty |= child.framed && !child.frame.meet(&rect).is_empty();
            }
        }
        if owner != thread() {
            wake(owner);
        }
    }
    /// Alles samt Kindern
    pub fn invalidate_tree(&mut self, handle: u64) {
        let Some(window) = self.windows.get(&handle) else { return };
        let (size, children) = (window.size(), window.children.clone());
        self.invalidate(handle, &size, true);
        let window = self.windows.get_mut(&handle).unwrap();
        window.frame_dirty = window.framed;
        children.into_iter().for_each(|child| self.invalidate_tree(child));
    }
    /// Nächstes Fenster, das zeichnen soll: erst das äußere, dann wie bei Windows Kinder von vorn nach hinten. Überlappen sich zwei ohne
    /// WS_CLIPSIBLINGS, ist also das hintere zu sehen
    pub fn to_paint(&self) -> Option<u64> {
        let thread = thread();
        self.windows.iter().filter(|(_, window)| !window.is_child()).find_map(|(&root, _)| self.pending(root, thread))
    }
    fn pending(&self, handle: u64, thread: u32) -> Option<u64> {
        let window = self.windows.get(&handle).filter(|window| window.has(WS_VISIBLE))?;
        if (!window.update.is_empty() || window.frame_dirty) && window.thread == thread {
            return Some(handle);
        }
        window.children.iter().find_map(|&child| self.pending(child, thread))
    }
    /// Bild, Ursprung darin und sichtbarer Teil eines Fensters. `whole` heißt nur der Rahmen, der
    /// Ursprung liegt dann an seiner Ecke.
    fn visible(&self, handle: u64, whole: bool) -> Option<(u64, (i32, i32), Vec<Rect>)> {
        let (root, corner) = self.root(handle)?;
        let window = &self.windows[&handle];
        let mut area = window.size();
        let mut origin = corner;
        if !self.is_visible(handle) {
            area = Rect::default();
        }
        let (mut current, mut offset) = (handle, (0, 0));
        let mut holes = Vec::new();
        if whole {
            holes.push(area);
            area = window.outer().moved(-window.client.left, -window.client.top);
            origin = (corner.0 + area.left, corner.1 + area.top);
        }
        let hole = |child: &u64, x: i32, y: i32| match self.windows.get(child).filter(|child| child.has(WS_VISIBLE)) {
            Some(Window { shape: Some(shape), frame, .. }) => shape.iter().map(|part| part.moved(frame.left, frame.top).meet(frame).moved(x, y)).collect(),
            Some(child) => Vec::from([child.frame.moved(x, y)]),
            None => Vec::new(),
        };
        if window.has(WS_CLIPCHILDREN) && !whole {
            holes.extend(window.children.iter().flat_map(|child| hole(child, 0, 0)));
        }
        let mut shapes = Vec::new();
        while current != root {
            let inner = &self.windows[&current];
            if let Some(shape) = &inner.shape {
                let (x, y) = (inner.frame.left - inner.client.left - offset.0, inner.frame.top - inner.client.top - offset.1);
                shapes.push(shape.iter().map(|part| part.moved(x, y)).collect::<Vec<_>>());
            }
            offset = (offset.0 + inner.client.left, offset.1 + inner.client.top);
            let parent = &self.windows[&inner.parent];
            area = area.meet(&parent.size().moved(-offset.0, -offset.1));
            if inner.has(WS_CLIPSIBLINGS) {
                let front = parent.children.iter().take_while(|&&child| child != current);
                holes.extend(front.flat_map(|child| hole(child, -offset.0, -offset.1)));
            }
            current = inner.parent;
        }
        let mut parts: Vec<Rect> = [area].into_iter().filter(|area| !area.is_empty()).collect();
        for shape in &shapes {
            parts = parts.iter().flat_map(|part| shape.iter().map(|piece| part.meet(piece))).filter(|part| !part.is_empty()).collect();
        }
        for hole in &holes {
            // Leere Reste sofort weg, sonst vervierfacht jedes Loch die Liste.
            parts = parts.iter().flat_map(|part| cut(part, hole)).filter(|part| !part.is_empty()).collect();
        }
        parts.iter_mut().for_each(|part| *part = part.moved(corner.0, corner.1));
        Some((self.windows[&root].bitmap, origin, parts))
    }
    /// Übernimmt, was über einen DC gezeichnet wurde.
    unsafe fn collect(&mut self, dc: u64, window: u64) {
        let (mut bitmap, mut area) = (0, Rect::default());
        if gdi::NyuTakeChanged(dc, &mut bitmap, &mut area) == 0 {
            return;
        }
        if let Some((root, _)) = self.root(window) {
            let root = self.windows.get_mut(&root).unwrap();
            root.dirty = root.dirty.join(&area);
        } else if self.lent.iter().any(|lent| lent.0 == window && lent.2 == bitmap) {
            hand_in((window >> 4) as u32, bitmap, area);
        }
    }
    /// Bild, in dem sammelt, was dieser Prozess in das Fenster eines anderen zeichnet. Was dort schon zu sehen ist, steht nicht darin.
    unsafe fn lend(&mut self, handle: u64, size: (i32, i32, i32), shown: bool) -> (u64, (i32, i32), Vec<Rect>) {
        let visible = if shown { Vec::from([Rect::new(0, 0, size.0, size.1)]) } else { Vec::new() };
        if let Some(lent) = self.lent.iter_mut().find(|lent| lent.0 == handle) {
            if core::mem::replace(&mut lent.1, size) != size {
                gdi::NyuResizeWindowBitmap(lent.2, size.0, size.1, size.2);
            }
            return (lent.2, (0, 0), visible);
        }
        self.lent.retain(|&(window, _, bitmap)| {
            let there = NyuQueryWindowOwner((window >> 4) as u32, &mut [0; 2]) == Status::SUCCESS;
            if !there {
                gdi::DeleteObject(bitmap);
            }
            there
        });
        let bitmap = gdi::NyuCreateWindowBitmap(size.0, size.1, size.2);
        self.lent.push((handle, size, bitmap));
        (bitmap, (0, 0), visible)
    }
}
fn cut(area: &Rect, hole: &Rect) -> [Rect; 4] {
    let inner = area.meet(hole);
    if inner.is_empty() {
        return [*area, Rect::default(), Rect::default(), Rect::default()];
    }
    let row = Rect { top: inner.top, bottom: inner.bottom, ..*area };
    [Rect { bottom: inner.top, ..*area }, Rect { top: inner.bottom, ..*area }, Rect { right: inner.left, ..row },
        Rect { left: inner.right, ..row }]
}

/// Zeigt alles Gezeichnete. Solange noch Teile eines Fensters fehlen, wartet es, damit nie
/// ein halb fertiges Bild zu sehen ist.
pub unsafe fn flush(state: &mut State) {
    let thread = thread();
    let ready: Vec<u64> = state.windows.iter()
        .filter(|(&handle, window)| !window.dirty.is_empty() && state.pending(handle, thread).is_none())
        .map(|(&handle, _)| handle).collect();
    ready.into_iter().for_each(|handle| show(state, handle));
}
unsafe fn show(state: &mut State, root: u64) {
    let Some(window) = state.windows.get_mut(&root) else { return };
    if window.picture.is_some() || window.ex_style & crate::window::WS_EX_NOREDIRECTIONBITMAP != 0 {
        window.dirty = Rect::default();
        return;
    }
    let area = core::mem::take(&mut window.dirty);
    let Some(shape) = &window.shape else { return hand_in(window.kernel, window.bitmap, area) };
    let mut size = [0; 2];
    let bits = gdi::NyuBitmapBits(window.bitmap, &mut size);
    let area = area.meet(&Rect::new(0, 0, size[0], size[1]));
    if area.is_empty() || bits.is_null() {
        return;
    }
    // Außerhalb der Form ist nichts. Gezeichnetes hat keine Deckkraft, nur auf Glas bringt es eine mit.
    let mut pixels = alloc::vec![0u32; (area.width() * area.height()) as usize];
    let (scale, corner) = (grafik::Scale::new(window.percent), (window.frame.left - window.surface.left, window.frame.top - window.surface.top));
    for part in shape {
        let part = scale.rect(&part.moved(corner.0, corner.1)).meet(&area);
        let width = part.width().max(0) as usize;
        for y in part.top..part.bottom {
            let from = core::slice::from_raw_parts(bits.add((y * size[0] + part.left) as usize), width);
            let start = ((y - area.top) * area.width() + part.left - area.left) as usize;
            for (to, &pixel) in pixels[start..start + width].iter_mut().zip(from) {
                *to = if window.glass { pixel } else { pixel | 0xff00_0000 };
            }
        }
    }
    NtUserPresent(window.kernel, &[area.left, area.top, area.right, area.bottom], pixels.as_ptr(), area.width() as u32);
}
unsafe fn hand_in(window: u32, bitmap: u64, area: Rect) {
    let mut size = [0; 2];
    let bits = gdi::NyuBitmapBits(bitmap, &mut size);
    let area = area.meet(&Rect::new(0, 0, size[0], size[1]));
    if area.is_empty() || bits.is_null() {
        return;
    }
    let first = bits.add(area.top as usize * size[0] as usize + area.left as usize);
    NtUserPresent(window, &[area.left, area.top, area.right, area.bottom], first, size[0] as u32);
}
/// DCs, die das Programm behält: Gezeichnetes übernehmen und an neue Größen anpassen
pub unsafe fn collect_open(state: &mut State) {
    let open: Vec<(u64, u64, bool)> = state.contexts.iter().filter(|context| !context.painting)
        .map(|context| (context.dc, context.window, context.whole)).collect();
    for (dc, window, whole) in open {
        if state.windows.get(&window).is_none_or(|window| window.thread != thread()) {
            continue;
        }
        state.collect(dc, window);
        if let Some((_, (x, y), visible)) = state.visible(window, whole) {
            gdi::NyuMoveWindowDC(dc, x, y, visible.as_ptr(), visible.len());
        }
    }
}

#[bridge::export]
pub unsafe extern "system" fn GetDC(handle: u64) -> u64 {
    if handle == 0 || handle == window::GetDesktopWindow() {
        // Auf den Bildschirm selbst zeichnet kein Programm. Bilder, die zu ihm passen, haben aber alle Farben.
        return gdi::CreateDCA(b"DISPLAY\0".as_ptr(), core::ptr::null(), core::ptr::null(), core::ptr::null());
    }
    open(handle, None, false)
}
/// Der äußere Rahmen und die Titelleiste gehören dem System.
#[bridge::export]
pub unsafe extern "system" fn GetWindowDC(handle: u64) -> u64 {
    if handle == 0 { GetDC(0) } else { open(handle, None, true) }
}
#[bridge::export]
pub unsafe extern "system" fn GetDCEx(handle: u64, _region: u64, _flags: u32) -> u64 {
    GetDC(handle)
}
pub unsafe fn open(handle: u64, update: Option<Rect>, whole: bool) -> u64 {
    // Browser zeichnen aus einem Hilfsprozess in ihr Fenster. Ob er das darf, entscheidet der Kernel.
    let elsewhere = window::elsewhere(handle).filter(|_| update.is_none() && !whole);
    let mut state = state();
    let part = match elsewhere {
        Some((_, inner, style, percent)) => Some(state.lend(handle, (inner.width(), inner.height(), percent), style & nt::window::VISIBLE != 0)),
        None => state.visible(handle, whole),
    };
    let Some((bitmap, (x, y), mut visible)) = part else { return fail(ERROR_INVALID_WINDOW) as u64 };
    if let Some(update) = update {
        visible.iter_mut().for_each(|part| *part = part.meet(&update.moved(x, y)));
        visible.retain(|part| !part.is_empty());
    }
    let dc = gdi::NyuCreateWindowDC(bitmap, x, y, visible.as_ptr(), visible.len());
    if dc != 0 {
        state.contexts.push(Context { dc, window: handle, painting: update.is_some(), whole });
    }
    dc
}
unsafe fn close(dc: u64) -> i32 {
    let mut state = state();
    if let Some(at) = state.contexts.iter().position(|context| context.dc == dc) {
        let window = state.contexts.swap_remove(at).window;
        state.collect(dc, window);
        flush(&mut state);
    }
    drop(state);
    gdi::DeleteDC(dc)
}
#[bridge::export]
pub unsafe extern "system" fn ReleaseDC(_window: u64, dc: u64) -> i32 {
    close(dc)
}
#[bridge::export]
pub extern "system" fn WindowFromDC(dc: u64) -> u64 {
    state().contexts.iter().find(|context| context.dc == dc).map_or(0, |context| context.window)
}

/// PAINTSTRUCT
#[repr(C)]
#[derive(Default)]
pub struct Paint {
    pub dc: nt::Word,
    erase: i32,
    pub area: Rect,
    restore: i32,
    update: i32,
    reserved: [u8; 32],
}
fn printing(handle: u64) -> Option<(u64, Rect)> {
    state().windows.get(&handle).filter(|window| window.printing != 0).map(|window| (window.printing, window.size()))
}
/// WM_PRINTCLIENT: Eingebaute Steuerelemente zeichnen in einen fremden DC, was sonst auf den Bildschirm käme.
pub unsafe fn print(handle: u64, dc: u64) {
    const GLOBAL: u32 = 0x4000; // CS_GLOBALCLASS, so meldet comctl32 ihre an
    let proc = state().windows.get_mut(&handle).and_then(|window| {
        let class = window.class.clone();
        let ours = class.instance == 0 && class.atom != class::DIALOG || class.style & GLOBAL != 0;
        let free = ours && window.printing == 0 && dc != 0;
        free.then(|| {
            window.printing = dc;
            class.proc
        })
    });
    if let Some(proc) = proc {
        proc(handle as nt::Word, WM_PAINT, 0, 0);
        if let Some(window) = state().windows.get_mut(&handle) {
            window.printing = 0;
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn BeginPaint(handle: u64, paint: *mut Paint) -> u64 {
    if let Some((dc, area)) = printing(handle) {
        gdi::SaveDC(dc);
        paint.write(Paint { dc: dc as nt::Word, area, ..Paint::default() });
        return dc;
    }
    input::pause_caret(handle, true);
    paint_frame(handle);
    let (update, erase) = match state().windows.get_mut(&handle) {
        Some(window) => (core::mem::take(&mut window.update), core::mem::take(&mut window.erase)),
        None => return fail(ERROR_INVALID_WINDOW) as u64,
    };
    let dc = open(handle, Some(update), false);
    let erased = erase && send(handle, WM_ERASEBKGND, dc, 0) != 0;
    paint.write(Paint { dc: dc as nt::Word, erase: (erase && !erased).into(), area: update, ..Paint::default() });
    dc
}
#[bridge::export]
pub unsafe extern "system" fn EndPaint(handle: u64, paint: *const Paint) -> i32 {
    if printing(handle).is_some_and(|(dc, _)| dc == client::sign((*paint).dc)) {
        return gdi::RestoreDC(client::sign((*paint).dc), -1);
    }
    close(client::sign((*paint).dc));
    input::pause_caret(handle, false);
    1
}

#[bridge::export]
pub unsafe extern "system" fn InvalidateRect(handle: u64, rect: *const Rect, erase: i32) -> i32 {
    let mut state = state();
    if handle == 0 {
        let roots: Vec<u64> = state.windows.iter().filter(|(_, window)| !window.is_child()).map(|(&root, _)| root).collect();
        roots.into_iter().for_each(|root| state.invalidate_tree(root));
        return 1;
    }
    let Some(size) = state.windows.get(&handle).map(Window::size) else { return fail(ERROR_INVALID_WINDOW) };
    let rect = if rect.is_null() { size } else { rect.read() };
    state.invalidate(handle, &rect, erase != 0);
    1
}
/// Bereiche merken wir uns nur als Rechteck darum, das zeichnet höchstens zu viel.
#[bridge::export]
pub unsafe extern "system" fn InvalidateRgn(handle: u64, _region: u64, erase: i32) -> i32 {
    InvalidateRect(handle, core::ptr::null(), erase)
}
#[bridge::export]
pub unsafe extern "system" fn ValidateRect(handle: u64, rect: *const Rect) -> i32 {
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return fail(ERROR_INVALID_WINDOW) };
    // Teile davon lassen sich mit einem Rechteck nicht ausnehmen.
    if rect.is_null() || (*rect).meet(&window.update) == window.update {
        (window.update, window.erase) = (Rect::default(), false);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetUpdateRect(handle: u64, rect: *mut Rect, _erase: i32) -> i32 {
    let update = state().windows.get(&handle).map_or(Rect::default(), |window| window.update);
    if !rect.is_null() {
        rect.write(update);
    }
    (!update.is_empty()).into()
}
/// Lässt den Rahmen zeichnen, wenn er dran ist.
pub unsafe fn paint_frame(handle: u64) -> bool {
    let dirty = state().windows.get_mut(&handle).is_some_and(|window| core::mem::take(&mut window.frame_dirty));
    if dirty {
        send(handle, WM_NCPAINT, 1, 0);
    }
    dirty
}
unsafe fn serve(handle: u64) {
    paint_frame(handle);
    let open = state().windows.get(&handle).is_some_and(|window| !window.update.is_empty());
    if open {
        send(handle, WM_PAINT, 0, 0);
    }
}
#[bridge::export]
pub unsafe extern "system" fn UpdateWindow(handle: u64) -> i32 {
    if !state().windows.contains_key(&handle) {
        return fail(ERROR_INVALID_WINDOW);
    }
    // Höchstens so oft, wie es Fenster gibt: Manche zeichnen nie und bleiben ungültig.
    let count = 2 * state().windows.len();
    for _ in 0..count {
        let next = state().pending(handle, thread());
        match next {
            Some(window) => serve(window),
            None => break,
        }
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn RedrawWindow(handle: u64, rect: *const Rect, _region: u64, flags: u32) -> i32 {
    if flags & 8 != 0 {
        ValidateRect(handle, rect);
    }
    if flags & 1 != 0 {
        InvalidateRect(handle, rect, (flags & 4 != 0).into());
        if flags & 0x80 != 0 {
            state().invalidate_tree(handle);
        }
    }
    if flags & 0x300 != 0 { UpdateWindow(handle) } else { 1 }
}
/// Verschiebt den Inhalt. Neu zeichnen ist einfacher und sieht am Ende gleich aus.
#[bridge::export]
pub unsafe extern "system" fn ScrollWindow(handle: u64, x: i32, y: i32, area: *const Rect, _clip: *const Rect) -> i32 {
    if area.is_null() {
        let mut state = state();
        let children = state.windows.get(&handle).map_or(Vec::new(), |window| window.children.clone());
        for child in children {
            if let Some(child) = state.windows.get_mut(&child).filter(|child| child.style & WS_CHILD != 0) {
                child.frame = child.frame.moved(x, y);
                child.client = child.client.moved(x, y);
            }
        }
        state.invalidate_tree(handle);
        return 1;
    }
    InvalidateRect(handle, area, 1)
}
