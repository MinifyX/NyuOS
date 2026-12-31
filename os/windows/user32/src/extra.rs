// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleineres rund um Fenster: angehängte Werte, mehrere Fenster auf einmal
//! verschieben, gemerkte Lage und Warten auf Objekte und Nachrichten zugleich
use crate::{class::Name, message::*, window::*, *};

// ---- Angehängte Werte ----

fn set_property(handle: u64, name: Name, value: u64) -> i32 {
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return fail(ERROR_INVALID_WINDOW) };
    match window.properties.iter_mut().find(|entry| entry.0 == name) {
        Some(entry) => entry.1 = value,
        None => window.properties.push((name, value)),
    }
    1
}
fn property(handle: u64, name: &Name, remove: bool) -> u64 {
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return fail(ERROR_INVALID_WINDOW) as u64 };
    let Some(at) = window.properties.iter().position(|entry| entry.0 == *name) else { return 0 };
    if remove { window.properties.swap_remove(at).1 } else { window.properties[at].1 }
}
#[bridge::export]
pub unsafe extern "system" fn SetPropW(window: u64, name: *const u16, value: u64) -> i32 {
    set_property(window, Name::wide(name), value)
}
#[bridge::export]
pub unsafe extern "system" fn SetPropA(window: u64, name: *const u8, value: u64) -> i32 {
    set_property(window, Name::ansi(name), value)
}
#[bridge::export]
pub unsafe extern "system" fn GetPropW(window: u64, name: *const u16) -> u64 {
    property(window, &Name::wide(name), false)
}
#[bridge::export]
pub unsafe extern "system" fn GetPropA(window: u64, name: *const u8) -> u64 {
    property(window, &Name::ansi(name), false)
}
#[bridge::export]
pub unsafe extern "system" fn RemovePropW(window: u64, name: *const u16) -> u64 {
    property(window, &Name::wide(name), true)
}
#[bridge::export]
pub unsafe extern "system" fn RemovePropA(window: u64, name: *const u8) -> u64 {
    property(window, &Name::ansi(name), true)
}

// ---- Mehrere auf einmal ----

/// Wir verschieben gleich. Auf dem Bildschirm erscheint ohnehin erst das fertige Bild.
#[bridge::export]
pub extern "system" fn BeginDeferWindowPos(_count: i32) -> u64 {
    1
}
#[bridge::export]
pub unsafe extern "system" fn DeferWindowPos(list: u64, window: u64, after: u64, x: i32, y: i32, width: i32, height: i32,
    flags: u32) -> u64 {
    if SetWindowPos(window, after, x, y, width, height, flags) != 0 { list } else { 0 }
}
#[bridge::export]
pub extern "system" fn EndDeferWindowPos(list: u64) -> i32 {
    (list != 0).into()
}

/// WINDOWPLACEMENT
#[repr(C)]
pub struct Placement {
    size: u32,
    flags: u32,
    show: u32,
    minimized: Point,
    maximized: Point,
    normal: Rect,
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowPlacement(handle: u64, placement: *mut Placement) -> i32 {
    let state = state();
    let Some(window) = state.windows.get(&handle) else { return fail(ERROR_INVALID_WINDOW) };
    let show = if window.has(WS_MINIMIZE) { 2 } else if window.has(WS_MAXIMIZE) { 3 } else { 1 };
    let nowhere = Point { x: -1, y: -1 };
    placement.write(Placement { size: 44, flags: 0, show, minimized: nowhere, maximized: nowhere, normal: window.normal });
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetWindowPlacement(handle: u64, placement: *const Placement) -> i32 {
    let (r, show) = ((*placement).normal, (*placement).show);
    let maximized = match state().windows.get(&handle) {
        Some(window) => window.has(WS_MAXIMIZE),
        None => return fail(ERROR_INVALID_WINDOW),
    };
    if !maximized {
        SetWindowPos(handle, 0, r.left, r.top, r.width(), r.height(), 0x14);
    }
    ShowWindow(handle, show as i32);
    1
}

// ---- Warten ----

/// Wartet auf Objekte oder darauf, dass eine Nachricht der gewünschten Art da ist. Dann kommt die Anzahl der Objekte.
///
/// Windows meldet eine Nachricht, die das Programm schon angesehen und liegen gelassen hat, nur mit MWMO_INPUTAVAILABLE noch einmal. Bei uns
/// kommt sie immer.
#[bridge::export]
pub unsafe extern "system" fn MsgWaitForMultipleObjectsEx(count: u32, handles: *const nt::Word, milliseconds: u32, wake: u32,
    flags: u32) -> u32 {
    const ALL: u32 = 1;
    const ALERTABLE: u32 = 2;
    const AVAILABLE: u32 = 4;
    if count >= 64 {
        return fail(ERROR_INVALID_PARAMETER) as u32 | u32::MAX;
    }
    if flags & ALL != 0 && count > 0 {
        fail(50); // Alle Objekte und dazu eine Nachricht, das braucht kaum jemand.
        return u32::MAX;
    }
    let mut own = [0; 64];
    (0..count as usize).for_each(|i| own[i] = client::sign(handles.add(i).read()));
    // Was andere für diesen Thread hinterlegt haben, meldet ein eigenes Ereignis dahinter.
    let mut all = count;
    if flags & ALERTABLE != 0 {
        if NyuRunAlerts() != 0 {
            return WAIT_IO_COMPLETION;
        }
        let event = NyuAlertEvent();
        if event != 0 {
            own[count as usize] = event;
            all += 1;
        }
    }
    let handles = own.as_ptr();
    // Wer gewartet hat, bekommt sein Objekt. Ab 0x80: ein Mutex, dessen Besitzer beendet ist
    let met = |status: Status| match status.0 {
        at if all > count && at == count => {
            NyuRunAlerts();
            Some(WAIT_IO_COMPLETION)
        }
        at if at < count || (0x80..0x80 + count).contains(&at) => Some(at),
        _ => None,
    };
    let end = if milliseconds == u32::MAX { u64::MAX } else { now() + u64::from(milliseconds) };
    // Mit MWMO_INPUTAVAILABLE gehen Nachrichten vor. Ohne könnte es eine sein, die schon liegen blieb, und dann käme nie ein Objekt dran.
    if flags & AVAILABLE != 0 && message::waiting().0 & wake != 0 {
        return count;
    }
    if all > 0 {
        // Was schon bereit ist, geht vor.
        let status = NtWaitForMultipleObjects(all, handles, 1, 0, &0);
        if let Some(answer) = met(status) {
            return answer;
        } else if status != Status::TIMEOUT {
            done(status);
            return u32::MAX;
        }
    }
    loop {
        let (kinds, timer) = message::waiting();
        if kinds & wake != 0 {
            return count;
        }
        let deadline = end.min(timer);
        let left = -(deadline.saturating_sub(now()).min(1 << 40) as i64 * 10_000);
        let timeout = if deadline == u64::MAX { core::ptr::null() } else { &raw const left };
        let status = NtWaitForMultipleObjects(all, handles, nt::window::WAIT_ANY_OR_MESSAGE, 0, timeout);
        match (met(status), status) {
            (Some(answer), _) => return answer,
            (_, Status::TIMEOUT) if now() >= end => return 258,
            (_, Status::TIMEOUT) => {}
            (_, Status(at)) if at == all => {}
            _ => {
                done(status);
                return u32::MAX;
            }
        }
    }
}
const WAIT_IO_COMPLETION: u32 = 0xc0;
#[bridge::export]
pub unsafe extern "system" fn MsgWaitForMultipleObjects(count: u32, handles: *const nt::Word, all: i32, milliseconds: u32,
    wake: u32) -> u32 {
    if all != 0 && count > 1 {
        fail(50); // Alle Objekte und dazu eine Nachricht, das braucht kaum jemand.
        return u32::MAX;
    }
    MsgWaitForMultipleObjectsEx(count, handles, milliseconds, wake, 0)
}
/// Was wartet? Oben steht, was da ist, unten, was seit dem letzten Mal dazukam. Bei uns steht unten dasselbe.
#[bridge::export]
pub unsafe extern "system" fn GetQueueStatus(flags: u32) -> u32 {
    if flags & !0x1cff != 0 {
        return fail(1004) as u32; // ERROR_INVALID_FLAGS
    }
    let kinds = message::waiting().0 & flags;
    kinds | kinds << 16
}
#[bridge::export]
pub unsafe extern "system" fn GetInputState() -> i32 {
    next(&Filter { window: 0, from: WM_KEYDOWN, to: WM_MOUSEWHEEL }, false).is_ok().into()
}

/// Sucht erst unter den eigenen Fenstern, dann unter denen, die dasselbe Programm in anderen Prozessen offen hat.
/// Andere Programme sieht man bei uns nicht.
fn find(parent: u64, after: u64, class: Option<Name>, title: Option<Vec<u16>>) -> u64 {
    let outside = message::outside(after);
    let hidden = parent == window::MESSAGE_ONLY;
    let inside = parent != 0 && !hidden;
    if outside.is_none() || inside {
        let own = find_own(parent, after, &class, &title);
        if own != 0 || inside {
            return own;
        }
    }
    let number = class.map(|class| state().class_number(&class));
    if number == Some(0) || hidden && number.is_none() {
        return 0;
    }
    // Die nur für Nachrichten haben gerade Nummern, siehe `NyuFindWindow`.
    let number = number.map(|number| if hidden { number & !1 } else { number });
    let title = title.as_ref().map(|title| nt::Text::new(title));
    let title = title.as_ref().map_or(core::ptr::null(), |title| &raw const *title);
    let mut id = outside.unwrap_or(0);
    loop {
        if unsafe { NyuFindWindow(&mut id, number.unwrap_or(0), title, id, 0) } != Status::SUCCESS || id == 0 {
            return 0;
        }
        let handle = u64::from(id) << 4;
        if !state().windows.contains_key(&handle) {
            return handle;
        }
    }
}
fn find_own(parent: u64, after: u64, class: &Option<Name>, title: &Option<Vec<u16>>) -> u64 {
    let state = state();
    let desk = |thread: u32| state.threads.get(&thread).map_or(0, |queue| queue.desk);
    let own = desk(thread());
    let all: Vec<u64> = match parent {
        0 | window::MESSAGE_ONLY => state.windows.iter()
            // Eines nur für Nachrichten zählt wie ein Kindfenster, hat aber niemanden über sich.
            .filter(|(_, window)| (if parent == 0 { !window.is_child() } else { window.is_child() && window.parent == 0 }) && desk(window.thread) == own).map(|(&handle, _)| handle).collect(),
        _ => state.windows.get(&parent).map(|window| window.children.clone()).unwrap_or_default(),
    };
    let start = all.iter().position(|&other| other == after).map_or(0, |at| at + 1);
    let class = class.as_ref().map(|class| state.class(class).map(|class| class.atom));
    let fits = |handle: &u64| state.windows.get(handle).is_some_and(|window| {
        class.is_none_or(|class| class == Some(window.class.atom)) && title.as_ref().is_none_or(|title| *title == window.text)
    });
    all[start..].iter().copied().find(fits).unwrap_or(0)
}
#[bridge::export]
pub unsafe extern "system" fn FindWindowExW(parent: u64, after: u64, class: *const u16, title: *const u16) -> u64 {
    find(parent, after, (!class.is_null()).then(|| Name::wide(class)), (!title.is_null()).then(|| slice(title).to_vec()))
}
#[bridge::export]
pub unsafe extern "system" fn FindWindowExA(parent: u64, after: u64, class: *const u8, title: *const u8) -> u64 {
    find(parent, after, (!class.is_null()).then(|| Name::ansi(class)), (!title.is_null()).then(|| wide(title)))
}
#[bridge::export]
pub unsafe extern "system" fn FindWindowW(class: *const u16, title: *const u16) -> u64 {
    FindWindowExW(0, 0, class, title)
}
#[bridge::export]
pub unsafe extern "system" fn FindWindowA(class: *const u8, title: *const u8) -> u64 {
    FindWindowExA(0, 0, class, title)
}
/// Macht in der Leiste auf das Fenster aufmerksam. `invert` = 0 hört wieder auf. Zurück kommt, ob es aktiv war.
#[bridge::export]
pub unsafe extern "system" fn FlashWindow(window: u64, invert: i32) -> i32 {
    flash(window, invert != 0)
}
#[repr(C)]
pub struct Flash {
    size: u32,
    window: nt::Word,
    flags: u32,
    count: u32,
    time: u32,
}
/// Wie oft und wie schnell es blinken soll, ist egal: Bei uns hüpft das Symbol einmal und bleibt dann markiert, bis das Fenster nach vorn kommt.
#[bridge::export]
pub unsafe extern "system" fn FlashWindowEx(info: *const Flash) -> i32 {
    const KNOWN: u32 = 0xf; // Titelleiste, Taskleiste, ohne Ende, bis es vorn ist
    let info = info.read();
    if info.size as usize != size_of::<Flash>() || info.flags & !KNOWN != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    flash(client::sign(info.window), info.flags & 3 != 0)
}
unsafe fn flash(handle: u64, on: bool) -> i32 {
    let Some(id) = state().windows.get(&handle).map(|window| window.kernel) else { return fail(ERROR_INVALID_PARAMETER) };
    let active = window::GetForegroundWindow() == handle;
    if id != 0 {
        NtUserSetWindowPos(id, &[0; 4], if on { nt::window::SET_ALERT } else { nt::window::SET_QUIET });
    }
    active.into()
}
// ---- Zugeschnittene Fenster ----

/// Der Bereich gehört danach dem Fenster. Bei einem äußeren Fenster scheint durch, was nicht dazugehört, und Klicks gehen dort hindurch.
/// Mit unserer Titelleiste geht das nicht, die zeichnet der Kernel.
#[bridge::export]
pub unsafe extern "system" fn SetWindowRgn(handle: u64, region: u64, redraw: i32) -> i32 {
    let mut shape = None;
    if region != 0 {
        let mut data = alloc::vec![0u64; gdi::GetRegionData(region, 0, core::ptr::null_mut()).div_ceil(8) as usize];
        if gdi::GetRegionData(region, 8 * data.len() as u32, data.as_mut_ptr().cast()) == 0 {
            return 0;
        }
        let count = data[1] as u32 as usize;
        shape = Some(core::slice::from_raw_parts(data.as_ptr().add(4).cast::<Rect>(), count).to_vec());
    }
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return fail(ERROR_INVALID_WINDOW) };
    if !window.is_child() {
        let keyed = window.layer.is_some_and(|layer| layer.2 & 1 != 0);
        if shape.is_some() && (window.has(WS_CAPTION) || window.picture.is_some() || keyed) {
            return fail(station::ERROR_NOT_SUPPORTED);
        }
        let (before, old) = (window.depth(), core::mem::replace(&mut window.shape, shape));
        if window.depth() != before && !keyed && window.picture.is_none() {
            let alpha = window.layer.filter(|layer| layer.2 & 2 != 0).map_or(255, |layer| layer.1);
            if done(NyuSetWindowOpacity(window.kernel, alpha.into(), window.depth())) == 0 {
                window.shape = old;
                return fail(station::ERROR_NOT_SUPPORTED);
            }
        }
        window.dirty = Rect::new(0, 0, i32::MAX, i32::MAX);
        drop(state);
        if region != 0 {
            gdi::DeleteObject(region);
        }
        return 1;
    }
    window.shape = shape;
    let (parent, frame) = (window.parent, window.frame);
    if redraw != 0 {
        state.invalidate(parent, &frame, true);
        state.invalidate_tree(handle);
    }
    drop(state);
    if region != 0 {
        gdi::DeleteObject(region);
    }
    1
}
/// 0 heißt, das Fenster ist nicht zugeschnitten.
#[bridge::export]
pub unsafe extern "system" fn GetWindowRgn(handle: u64, region: u64) -> i32 {
    let shape = state().windows.get(&handle).and_then(|window| window.shape.clone());
    let Some(shape) = shape else { return 0 };
    let mut data: Vec<u32> = alloc::vec![32, 1, shape.len() as u32, 16 * shape.len() as u32, 0, 0, 0, 0];
    data.extend(shape.iter().flat_map(|r| [r.left, r.top, r.right, r.bottom]).map(|value| value as u32));
    let copy = gdi::ExtCreateRegion(core::ptr::null(), 4 * data.len() as u32, data.as_ptr().cast());
    let kind = gdi::CombineRgn(region, copy, 0, 5);
    gdi::DeleteObject(copy);
    kind
}

/// Das kleinste Rechteck darum
#[bridge::export]
pub unsafe extern "system" fn GetWindowRgnBox(handle: u64, area: *mut Rect) -> i32 {
    let shape = state().windows.get(&handle).and_then(|window| window.shape.clone());
    let Some(shape) = shape.filter(|_| !area.is_null()) else { return 0 };
    let Some(whole) = shape.iter().copied().reduce(|a, b| Rect { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }) else {
        return 1; // NULLREGION
    };
    area.write(whole);
    if shape.len() == 1 { 2 } else { 3 }
}

/// Mehrere Threads teilen sich bei uns nie Fokus und Tastenzustand.
#[bridge::export]
pub extern "system" fn AttachThreadInput(_from: u32, _to: u32, _attach: i32) -> i32 {
    fail(station::ERROR_NOT_SUPPORTED)
}
/// Ob ein anderes Programm schon auf Eingaben wartet, erfährt bei uns niemand. Wie bei Windows ohne Fenster: WAIT_FAILED
#[bridge::export]
pub extern "system" fn WaitForInputIdle(_process: u64, _time: u32) -> u32 {
    fail(station::ERROR_NOT_SUPPORTED);
    u32::MAX
}
