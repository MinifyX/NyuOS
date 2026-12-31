// SPDX-License-Identifier: GPL-2.0-or-later
//! Speicherverwaltung für Programme (`HeapAlloc`, `malloc`).
//!
//! Kleine Blöcke kommen aus Listen gleich großer Stücke, große direkt vom Kernel. Vor
//! jedem Block steht ein Kopf, an dem doppeltes oder falsches Freigeben auffällt.
use crate::{strings::RtlSetLastWin32Error, sync::{Lock, LockGuard}, *};
use core::{alloc::{GlobalAlloc, Layout}, ptr::null_mut, sync::atomic::{AtomicU32, AtomicU8, Ordering::Relaxed}};
use nt::*;

const CLASSES: usize = 64 + 40;
const LARGEST: usize = 256 * 1024;
/// So groß darf ein Block in einem Heap mit fester Größe höchstens sein, wie unter Windows.
const LARGEST_FIXED: usize = 0x1_fe00 * size_of::<Word>();
/// So viel braucht ein Heap mit fester Größe für sich selbst.
const FIXED_OVERHEAD: usize = 0x700;
const CHUNK: u64 = 1 << 20;
const STEP: u64 = 64 * 1024;
const LARGE: u32 = u32::MAX;
const USED: u32 = 0x7573_6564;
const FREED: u32 = 0x6672_6565;

const NO_SERIALIZE: u32 = 1;
const EXECUTABLE: u32 = 0x4_0000;
const GENERATE_EXCEPTIONS: u32 = 4;
const ZERO_MEMORY: u32 = 8;
const IN_PLACE_ONLY: u32 = 0x10;

const INVALID_PARAMETER: u32 = 87;
const NOT_ENOUGH_MEMORY: u32 = 8;
const NO_ACCESS: u32 = 998;

#[repr(C, align(16))]
struct Header {
    /// Vom Programm gewünschte Größe
    size: usize,
    class: u32,
    state: u32,
}
const HEADER: usize = size_of::<Header>();

/// Steht am Anfang jedes Bereichs, der direkt vom Kernel kommt, im ersten eines Heaps erst hinter dem Heap selbst.
#[repr(C, align(16))]
struct Area {
    next: *mut Area,
    previous: *mut Area,
    /// Vergeben, belegt und reserviert bis. Alles 0, wenn nur ein einziger großer Block darin liegt
    top: Word,
    committed: Word,
    end: Word,
}
impl Area {
    /// Bereiche beginnen immer an einer Grenze von 64 KiB.
    fn base(area: *const Area) -> u64 {
        area as u64 & !(STEP - 1)
    }
    fn first(area: *mut Area) -> *mut Header {
        area.wrapping_add(1).cast()
    }
}

#[repr(C)]
pub struct Heap {
    magic: u64,
    lock: Lock,
    /// Diesem Thread gehört der ganze Heap gerade (`HeapLock`), und so oft hat er ihn verlangt.
    owner: AtomicU32,
    /// Hält, wer den Heap mit `RtlLockHeap` für sich hat. `lock` gehört dagegen immer nur für einen Augenblick jemandem.
    gate: Lock,
    depth: u32,
    flags: u32,
    /// 0 = wächst nach Bedarf
    limit: usize,
    /// Was `HeapSetInformation` verlangt hat, siehe `FRONT_END`
    front_end: u32,
    free: [*mut Header; CLASSES],
    /// Hier kommen neue Blöcke her.
    current: *mut Area,
    areas: *mut Area,
    last: *mut Area,
    next: *mut Heap,
}
const MAGIC: u64 = 0x6e79_7568_6561_7030;

pub static mut MAIN: Heap = Heap::new(0, 0);

/// Größe der Stücke einer Klasse: bis 1 KiB in Schritten von 16, danach vier je
/// Verdopplung.
const fn class_size(class: usize) -> usize {
    if class < 64 {
        return (class + 1) * 16;
    }
    let (doubling, part) = ((class - 64) / 4, (class - 64) % 4);
    (1024 << doubling) / 4 * (part + 5)
}
fn class_of(size: usize) -> usize {
    if size <= 1024 {
        return size.div_ceil(16).max(1) - 1;
    }
    let doubling = (size - 1).ilog2() as usize - 10;
    64 + doubling * 4 + (size - 1) / (256 << doubling) - 4
}

fn allocate_pages(base: u64, size: u64, kind: u32, protection: u32) -> Option<u64> {
    let (mut base, mut size) = (base, size);
    let status = unsafe {
        NtAllocateVirtualMemory(CURRENT_PROCESS, &mut base, 0, &mut size, kind, protection)
    };
    if status != Status::SUCCESS {
        crate::error::remember(status);
        return None;
    }
    Some(base)
}
/// Programme, die selbst Code erzeugen, legen ihn oft in einen Heap mit dem Merkmal HEAP_CREATE_ENABLE_EXECUTE.
const fn protection(flags: u32) -> u32 {
    if flags & EXECUTABLE != 0 { PAGE_EXECUTE_READWRITE } else { PAGE_READWRITE }
}
unsafe fn free_pages(mut base: u64) {
    NtFreeVirtualMemory(CURRENT_PROCESS, &mut base, &mut 0, MEM_RELEASE);
}

/// Die anderen Threads gibt es nicht mehr. Was sie gesperrt hatten, ist damit frei.
pub unsafe fn forget_owners() {
    HEAPS.0.store(0, Relaxed);
    let mut at = &raw mut MAIN;
    while !at.is_null() {
        ((*at).lock, (*at).gate) = (Lock::new(), Lock::new());
        (*at).owner = AtomicU32::new(0);
        (*at).depth = 0;
        at = (*at).next;
    }
}
/// Alle Heaps hinter dem ersten, neue vorn
static HEAPS: Lock = Lock::new();

impl Heap {
    const fn new(flags: u32, limit: usize) -> Self {
        Heap { magic: MAGIC, lock: Lock::new(), owner: AtomicU32::new(0), gate: Lock::new(), depth: 0, flags, limit, front_end: 0, free: [null_mut(); CLASSES],
            current: null_mut(), areas: null_mut(), last: null_mut(), next: null_mut() }
    }
    const fn protection(&self) -> u32 {
        protection(self.flags)
    }
    /// Hat ein anderer Thread den Heap für sich, wartet dieser hier, außer mit `NO_SERIALIZE`.
    unsafe fn enter<'a>(&self, flags: u32) -> LockGuard<'a> {
        let (lock, gate) = (&raw const self.lock, &raw const self.gate);
        loop {
            let guard = (*lock).lock();
            let owner = self.owner.load(Relaxed);
            if owner == 0 || (flags | self.flags) & NO_SERIALIZE != 0 || owner == base::thread_block(TEB_THREAD_ID) as u32 {
                return guard;
            }
            drop(guard);
            drop((*gate).lock());
        }
    }

    /// Hängt einen Bereich an. `end` 0 = nur ein großer Block
    unsafe fn link(&mut self, area: *mut Area, committed: u64, end: u64) {
        let top = if end == 0 { 0 } else { Area::first(area) as Word };
        area.write(Area { next: null_mut(), previous: self.last, top, committed: committed as Word, end: end as Word });
        if self.last.is_null() { self.areas = area } else { (*self.last).next = area }
        self.last = area;
    }

    unsafe fn carve(&mut self, size: u64) -> Option<*mut Header> {
        if self.current.is_null() || u64::from((*self.current).top) + size > u64::from((*self.current).end) {
            if self.limit != 0 {
                return None;
            }
            let area = allocate_pages(0, CHUNK, MEM_RESERVE, self.protection())?;
            if allocate_pages(area, STEP, MEM_COMMIT, self.protection()).is_none() {
                free_pages(area);
                return None;
            }
            self.link(area as *mut Area, area + STEP, area + CHUNK);
            self.current = area as *mut Area;
        }
        let area = &mut *self.current;
        let (block, committed) = (u64::from(area.top), u64::from(area.committed));
        let end = block + size;
        if end > committed {
            let more = (end - committed).next_multiple_of(STEP).min(u64::from(area.end) - committed);
            allocate_pages(committed, more, MEM_COMMIT, self.protection())?;
            area.committed += more as Word;
        }
        area.top = end as Word;
        Some(block as *mut Header)
    }

    unsafe fn allocate(&mut self, flags: u32, size: usize) -> Option<*mut u8> {
        let _guard = self.enter(flags);
        let is_fixed = self.limit != 0;
        if is_fixed && (size > LARGEST_FIXED || size + FIXED_OVERHEAD > self.limit) {
            return None;
        }
        let (block, class) = if size > LARGEST && !is_fixed {
            let whole = size.checked_add(size_of::<Area>() + HEADER)?;
            let area = allocate_pages(0, whole as u64, MEM_RESERVE | MEM_COMMIT, self.protection())? as *mut Area;
            self.link(area, 0, 0);
            (Area::first(area), LARGE)
        } else {
            let class = class_of(size);
            let first = self.free[class];
            let block = if first.is_null() {
                self.carve((HEADER + class_size(class)) as u64)?
            } else {
                if (*first).state != FREED {
                    damaged("Heap beschädigt");
                }
                self.free[class] = first.add(1).cast::<*mut Header>().read();
                first
            };
            (block, class as u32)
        };
        block.write(Header { size, class, state: USED });
        Some(block.add(1).cast())
    }

    /// Schlägt nur fehl, wenn hier nichts belegt ist.
    unsafe fn release(&mut self, flags: u32, pointer: *mut u8) -> bool {
        let _guard = self.enter(flags);
        let Some(block) = header(pointer) else { return false };
        if (*block).class == LARGE {
            let area = block.cast::<Area>().sub(1);
            let Area { next, previous, .. } = area.read();
            if previous.is_null() { self.areas = next } else { (*previous).next = next }
            if next.is_null() { self.last = previous } else { (*next).previous = previous }
            free_pages(Area::base(area));
            return true;
        }
        let class = (*block).class as usize;
        (*block).state = FREED;
        pointer.cast::<*mut Header>().write(self.free[class]);
        self.free[class] = block;
        true
    }

    unsafe fn resize(&mut self, flags: u32, pointer: *mut u8, size: usize) -> Option<*mut u8> {
        let in_place = flags & IN_PLACE_ONLY != 0;
        let block = header(pointer)?;
        let old = (*block).size;
        let fits = match (*block).class {
            // Schrumpft er stark, lohnt sich ein neuer Platz.
            LARGE => size <= (old + size_of::<Area>() + HEADER).next_multiple_of(4096)
                - size_of::<Area>() - HEADER && (size > old / 2 || in_place),
            class => size <= class_size(class as usize),
        };
        if fits {
            (*block).size = size;
            return Some(pointer);
        }
        if in_place {
            return None;
        }
        let new = self.allocate(flags, size)?;
        core::ptr::copy_nonoverlapping(pointer, new, old.min(size));
        self.release(flags, pointer);
        Some(new)
    }
}

fn damaged(reason: &str) -> ! {
    die(Status::HEAP_CORRUPTION, format_args!("{reason}"))
}
/// Endet das Programm, wenn es etwas Falsches freigibt? 0 = noch nicht nachgesehen
static STRICT: AtomicU8 = AtomicU8::new(0);
/// 32-Bit-Programme für Windows vor Vista bekommen wie dort nur einen Fehler, sofern sie nichts anderes verlangen. Es gibt welche, die sich
/// darauf verlassen, zum Beispiel ein Zusatz im Setup von Firefox. Freigegeben wird dann nichts.
unsafe fn is_strict() -> bool {
    if cfg!(not(target_arch = "x86")) {
        return true;
    }
    if STRICT.load(Relaxed) == 0 {
        let image = base::process_field::<Word>(offset::PEB_IMAGE_BASE).read() as *const u8;
        let head = image.add(image.add(0x3c).cast::<u32>().read() as usize);
        let version = head.add(24 + 48).cast::<u16>().read();
        let _ = STRICT.compare_exchange(0, 1 + u8::from(version >= 6), Relaxed, Relaxed);
    }
    STRICT.load(Relaxed) == 2
}
/// Ab jetzt endet das Programm bei jedem falschen Freigeben. Zurück geht es nicht.
#[bridge::export]
pub unsafe extern "system" fn RtlSetHeapInformation(handle: *mut Heap, class: u32, value: *const u32, length: usize) -> Status {
    match class {
        FRONT_END if value.is_null() || length < 4 => return Status::BUFFER_TOO_SMALL,
        FRONT_END => {
            let heap = heap(handle);
            let _guard = heap.enter(0);
            // Vom Fach für kleine Blöcke führt kein Weg zurück. Bei uns ist es nur eine Zahl, schnell sind kleine Blöcke immer.
            match value.read() {
                _ if heap.flags & NO_SERIALIZE != 0 => return Status::INVALID_PARAMETER,
                2 => heap.front_end = 2,
                new if new != heap.front_end => return Status::UNSUCCESSFUL,
                _ => {}
            }
        }
        END_WHEN_DAMAGED => STRICT.store(2, Relaxed),
        _ => {}
    }
    Status::SUCCESS
}
const FRONT_END: u32 = 0;
const END_WHEN_DAMAGED: u32 = 1;
#[bridge::export]
pub unsafe extern "system" fn RtlQueryHeapInformation(handle: *mut Heap, class: u32, value: *mut u32, length: usize, needed: *mut nt::Word) -> Status {
    if class != FRONT_END {
        return Status::INVALID_INFO_CLASS;
    }
    if handle.is_null() {
        return Status::ACCESS_VIOLATION;
    }
    if !needed.is_null() {
        needed.write(4);
    }
    if length < 4 {
        return Status::BUFFER_TOO_SMALL;
    }
    value.write(heap(handle).front_end);
    Status::SUCCESS
}
unsafe fn header(pointer: *mut u8) -> Option<*mut Header> {
    let block = pointer.cast::<Header>().sub(1);
    let reason = match (*block).state {
        _ if pointer as usize % 16 != 0 => "Freigabe einer ungültigen Adresse",
        USED if (*block).class == LARGE || ((*block).class as usize) < CLASSES => return Some(block),
        FREED => "Speicher doppelt freigegeben",
        _ => "Freigabe einer ungültigen Adresse",
    };
    if is_strict() { damaged(reason) } else { None }
}
unsafe fn heap<'a>(handle: *mut Heap) -> &'a mut Heap {
    if handle.is_null() || (*handle).magic != MAGIC {
        damaged("Ungültiger Heap");
    }
    &mut *handle
}

#[bridge::export]
pub unsafe extern "system" fn RtlAllocateHeap(handle: *mut Heap, flags: u32, size: usize) -> *mut u8 {
    match heap(handle).allocate(flags, size) {
        Some(pointer) => {
            if flags & ZERO_MEMORY != 0 {
                pointer.write_bytes(0, size);
            }
            pointer
        }
        None if (flags | (*handle).flags) & GENERATE_EXCEPTIONS != 0 => {
            unwind::RtlRaiseStatus(Status::NO_MEMORY);
        }
        None => {
            RtlSetLastWin32Error(NOT_ENOUGH_MEMORY);
            null_mut()
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlFreeHeap(handle: *mut Heap, flags: u32, pointer: *mut u8) -> u32 {
    let done = pointer.is_null() || heap(handle).release(flags, pointer);
    if !done {
        RtlSetLastWin32Error(INVALID_PARAMETER);
    }
    done.into()
}
#[bridge::export]
pub unsafe extern "system" fn RtlReAllocateHeap(handle: *mut Heap, flags: u32, pointer: *mut u8,
    size: usize) -> *mut u8 {
    if pointer.is_null() {
        return null_mut();
    }
    let Some(block) = header(pointer) else {
        RtlSetLastWin32Error(NO_ACCESS);
        return null_mut();
    };
    let old = (*block).size;
    match heap(handle).resize(flags, pointer, size) {
        Some(new) => {
            if flags & ZERO_MEMORY != 0 && size > old {
                new.add(old).write_bytes(0, size - old);
            }
            new
        }
        None => {
            RtlSetLastWin32Error(NOT_ENOUGH_MEMORY);
            null_mut()
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlSizeHeap(_handle: *mut Heap, _flags: u32, pointer: *mut u8) -> usize {
    if let Some(block) = header(pointer) {
        return (*block).size;
    }
    RtlSetLastWin32Error(INVALID_PARAMETER);
    usize::MAX
}
/// Der Heap liegt am Anfang seines ersten Bereichs. `limit` 0 = er darf wachsen
#[bridge::export]
pub unsafe extern "system" fn RtlCreateHeap(flags: u32, _base: u64, limit: usize, _commit: usize, _lock: u64, _parameters: u64) -> *mut Heap {
    // Stücke einer Klasse sind bis zu einem Viertel größer als verlangt.
    let whole = if limit == 0 { CHUNK } else { (limit as u64 + limit as u64 / 4).next_multiple_of(STEP) + STEP };
    let protection = protection(flags);
    let Some(place) = allocate_pages(0, whole, MEM_RESERVE, protection) else { return null_mut() };
    if allocate_pages(place, STEP, MEM_COMMIT, protection).is_none() {
        free_pages(place);
        return null_mut();
    }
    let new = place as *mut Heap;
    new.write(Heap::new(flags, limit));
    let area = (place + size_of::<Heap>().next_multiple_of(align_of::<Area>()) as u64) as *mut Area;
    (*new).link(area, place + STEP, place + whole);
    (*new).current = area;
    let _guard = HEAPS.lock();
    (*new).next = (*&raw const MAIN).next;
    (*&raw mut MAIN).next = new;
    new
}
/// Gibt auch alles frei, was noch darin liegt. Liefert 0 bei Erfolg.
#[bridge::export]
pub unsafe extern "system" fn RtlDestroyHeap(handle: *mut Heap) -> *mut Heap {
    if handle == &raw mut MAIN {
        return handle;
    }
    let mut area = heap(handle).areas;
    {
        let _guard = HEAPS.lock();
        let mut before = &raw mut MAIN;
        while !before.is_null() && (*before).next != handle {
            before = (*before).next;
        }
        if before.is_null() {
            return handle;
        }
        (*before).next = (*handle).next;
    }
    while !area.is_null() {
        let next = (*area).next;
        if Area::base(area) != handle as u64 {
            free_pages(Area::base(area));
        }
        area = next;
    }
    free_pages(handle as u64);
    null_mut()
}
/// Anzahl aller Heaps. In die Liste kommen höchstens `room`.
#[bridge::export]
pub unsafe extern "system" fn RtlGetProcessHeaps(room: u32, list: *mut Word) -> u32 {
    let _guard = HEAPS.lock();
    let (mut count, mut at) = (0, &raw mut MAIN);
    while !at.is_null() {
        if count < room {
            list.add(count as usize).write(at as Word);
        }
        count += 1;
        at = (*at).next;
    }
    count
}
/// Hält alle anderen Threads vom Heap fern. Derselbe Thread darf das mehrmals.
#[bridge::export]
pub unsafe extern "system" fn RtlLockHeap(handle: *mut Heap) -> u8 {
    let heap = heap(handle);
    if heap.flags & NO_SERIALIZE != 0 {
        return 1;
    }
    let own = base::thread_block(TEB_THREAD_ID) as u32;
    if heap.owner.load(Relaxed) != own {
        // Der Heap gehört ab jetzt dem Thread, freigegeben wird von Hand.
        core::mem::forget(heap.gate.lock());
        // Mit der inneren Sperre ist auch niemand mehr mitten in einem Aufruf.
        let _guard = heap.lock.lock();
        heap.owner.store(own, Relaxed);
    }
    heap.depth += 1;
    1
}
#[bridge::export]
pub unsafe extern "system" fn RtlUnlockHeap(handle: *mut Heap) -> u8 {
    let heap = heap(handle);
    if heap.flags & NO_SERIALIZE != 0 {
        return 1;
    }
    if heap.owner.load(Relaxed) != base::thread_block(TEB_THREAD_ID) as u32 {
        return 0;
    }
    heap.depth -= 1;
    if heap.depth == 0 {
        heap.owner.store(0, Relaxed);
        drop(LockGuard(&heap.gate));
    }
    1
}

/// Was `RtlWalkHeap` über ein Stück Speicher sagt. `data` 0 = von vorn
#[repr(C)]
pub struct Entry {
    data: Word,
    size: Word,
    overhead: u8,
    region: u8,
    flags: u16,
    /// Bei Bereichen: belegt, nur reserviert
    sizes: [u32; 2],
    /// Bei Bereichen: erster Block, Ende
    ends: [Word; 2],
}
const BUSY: u16 = 1 | 0x10 | 0x4000;
const REGION: u16 = 2;
const UNCOMMITTED: u16 = 0x1000;
impl Heap {
    /// Was hinter `entry` kommt: je Bereich er selbst, seine Blöcke, der noch nie vergebene Rest und was nur reserviert ist
    unsafe fn after(&self, entry: &Entry) -> Option<Entry> {
        let new = |data: Word, size: Word, overhead: usize, region: u8, flags: u16| Entry { data, size, overhead: overhead as u8, region, flags,
            sizes: [0; 2], ends: [0; 2] };
        let (mut area, mut region) = (self.areas, 0u8);
        if entry.data != 0 {
            // Das Ende eines Bereichs kann der Anfang des nächsten sein, darum zählt die Adresse davor.
            let inside = |area: *mut Area| match (*area).end {
                0 => entry.data == Area::first(area).add(1) as Word,
                end => (Area::base(area) as Word..end).contains(&entry.data),
            };
            while !area.is_null() && !inside(area) {
                region = region.saturating_add(u8::from((*area).end != 0));
                area = (*area).next;
            }
            if area.is_null() {
                return None;
            }
            let Area { next, top, committed, end, .. } = area.read();
            if end != 0 && entry.flags & UNCOMMITTED == 0 {
                let block = match entry.data {
                    _ if entry.flags & REGION != 0 => Area::first(area) as Word,
                    data if data >= top => committed,
                    data => {
                        let block = (data as *const Header).sub(1);
                        if !matches!((*block).state, USED | FREED) || (*block).class as usize >= CLASSES {
                            return None;
                        }
                        data + class_size((*block).class as usize) as Word
                    }
                };
                if block < top {
                    let Header { size, class, state } = (block as *const Header).read();
                    let (size, flags) = if state == USED { (size, BUSY) } else { (class_size(class as usize), 0) };
                    return Some(new(block + HEADER as Word, size as Word, HEADER, region, flags));
                }
                if block < committed {
                    return Some(new(top, committed - top, 0, region, 0));
                }
                if committed < end {
                    return Some(new(committed, end - committed, 0, region, UNCOMMITTED));
                }
            }
            region = region.saturating_add(u8::from(end != 0));
            area = next;
        }
        if area.is_null() {
            return None;
        }
        let (base, first) = (Area::base(area) as Word, Area::first(area));
        let Area { committed, end, .. } = area.read();
        if end == 0 {
            /// Große Blöcke nummeriert Windows alle so.
            const LARGE_REGION: u8 = 64;
            return Some(new(first.add(1) as Word, (*first).size as Word, 0, LARGE_REGION, BUSY));
        }
        let head = first as Word - base;
        Some(Entry { sizes: [(committed - base) as u32, (end - committed) as u32], ends: [first as Word, end], ..new(base, head, 0, region, REGION) })
    }
    /// Liegt hier ein vergebener Block? Liest nur, was wirklich zum Heap gehört.
    unsafe fn holds(&self, pointer: u64) -> bool {
        let mut area = self.areas;
        while !area.is_null() {
            let first = Area::first(area) as u64;
            let last = if (*area).end == 0 { first + HEADER as u64 } else { u64::from((*area).top) };
            if (first + HEADER as u64..=last).contains(&pointer) {
                return pointer % 16 == 0 && (*(pointer as *const Header).sub(1)).state == USED;
            }
            area = (*area).next;
        }
        false
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlWalkHeap(handle: *mut Heap, entry: *mut Entry) -> Status {
    let heap = heap(handle);
    let _guard = heap.enter(0);
    match heap.after(&*entry) {
        Some(next) => {
            entry.write(next);
            Status::SUCCESS
        }
        None => Status::NO_MORE_ENTRIES,
    }
}
/// Ohne Zeiger prüft es den ganzen Heap.
#[bridge::export]
pub unsafe extern "system" fn RtlValidateHeap(handle: *mut Heap, _flags: u32, pointer: u64) -> u8 {
    if handle.is_null() || (*handle).magic != MAGIC {
        return 0;
    }
    let heap = &*handle;
    let _guard = heap.enter(0);
    if pointer != 0 {
        return heap.holds(pointer).into();
    }
    let mut area = heap.areas;
    while !area.is_null() {
        let mut block = Area::first(area);
        while (*area).end != 0 && (block as Word) < (*area).top {
            if !matches!((*block).state, USED | FREED) || (*block).class as usize >= CLASSES {
                return 0;
            }
            block = block.byte_add(HEADER + class_size((*block).class as usize));
        }
        area = (*area).next;
    }
    1
}

struct Own;
unsafe impl GlobalAlloc for Own {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        assert!(layout.align() <= 16);
        RtlAllocateHeap(&raw mut MAIN, 0, layout.size())
    }
    unsafe fn dealloc(&self, pointer: *mut u8, _layout: Layout) {
        RtlFreeHeap(&raw mut MAIN, 0, pointer);
    }
}
#[global_allocator]
static OWN: Own = Own;
