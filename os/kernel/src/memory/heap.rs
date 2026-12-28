// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Speicherstücke für `alloc` (Box, Vec, ...).
//!
//! Bis 1 KiB kommen gleich große Fächer aus einer gemeinsamen Seite, darüber ganze
//! Seitenblöcke bis 2 MiB. Eine Bitkarte am Seitenanfang merkt sich freie Fächer.
//! In freigegebenen Fächern stehen dadurch keine Zeiger, die jemand verfälschen könnte.
use super::{frames, physical, pointer, PAGE};
use crate::sync::SpinLock;
use core::{alloc::{GlobalAlloc, Layout}, mem::size_of, ptr::null_mut};

const SMALLEST: usize = 16;
const LARGEST: usize = 1024;
const CLASSES: usize = (LARGEST / SMALLEST).ilog2() as usize + 1;

#[repr(C)]
struct Slab {
    next: *mut Slab,
    previous: *mut Slab,
    size: u32,
    free: u32,
    /// 1 = Fach frei
    map: [u64; 4],
}

impl Slab {
    fn reserved(size: usize) -> usize {
        size_of::<Slab>().div_ceil(size)
    }
    fn capacity(size: usize) -> usize {
        PAGE as usize / size - Self::reserved(size)
    }
}

/// Pro Größe eine Liste der Seiten, in denen noch etwas frei ist.
struct Heap([*mut Slab; CLASSES]);
unsafe impl Send for Heap {}

pub struct KernelHeap(SpinLock<Heap>);

#[global_allocator]
static HEAP: KernelHeap = KernelHeap(SpinLock::new(Heap([null_mut(); CLASSES])));

fn rounded(layout: Layout) -> Option<usize> {
    layout.size().max(layout.align()).max(SMALLEST).checked_next_power_of_two()
}
fn order(size: usize) -> usize {
    size.div_ceil(PAGE as usize).next_power_of_two().ilog2() as usize
}

unsafe impl GlobalAlloc for KernelHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        match rounded(layout) {
            Some(size) if size <= LARGEST => self.0.lock().take(size),
            Some(size) if order(size) <= frames::MAX_ORDER => {
                frames::allocate(order(size)).map_or(null_mut(), pointer)
            }
            _ => null_mut(),
        }
    }

    unsafe fn dealloc(&self, address: *mut u8, layout: Layout) {
        match rounded(layout) {
            Some(size) if size <= LARGEST => self.0.lock().give_back(address, size),
            Some(size) => frames::free(physical(address), order(size)),
            None => {}
        }
    }
}

impl Heap {
    fn list(&mut self, size: usize) -> &mut *mut Slab {
        &mut self.0[(size / SMALLEST).ilog2() as usize]
    }

    unsafe fn link(&mut self, slab: *mut Slab, size: usize) {
        let list = self.list(size);
        (*slab).next = *list;
        (*slab).previous = null_mut();
        if !(*list).is_null() {
            (**list).previous = slab;
        }
        *list = slab;
    }

    unsafe fn unlink(&mut self, slab: *mut Slab, size: usize) {
        let (next, previous) = ((*slab).next, (*slab).previous);
        if previous.is_null() {
            *self.list(size) = next;
        } else {
            (*previous).next = next;
        }
        if !next.is_null() {
            (*next).previous = previous;
        }
    }

    unsafe fn take(&mut self, size: usize) -> *mut u8 {
        if (*self.list(size)).is_null() {
            let Some(page) = frames::allocate(0) else { return null_mut() };
            let slab: *mut Slab = pointer(page).cast();
            let mut map = [0u64; 4];
            for i in Slab::reserved(size)..PAGE as usize / size {
                map[i / 64] |= 1 << (i % 64);
            }
            let free = Slab::capacity(size) as u32;
            slab.write(Slab {
                next: null_mut(), previous: null_mut(), size: size as u32, free, map,
            });
            self.link(slab, size);
        }
        let slab = *self.list(size);
        let word = (*slab).map.iter().position(|&w| w != 0).expect("Heap ist beschädigt");
        let bit = (*slab).map[word].trailing_zeros() as usize;
        (*slab).map[word] &= !(1 << bit);
        (*slab).free -= 1;
        if (*slab).free == 0 {
            self.unlink(slab, size);
        }
        slab.cast::<u8>().add((word * 64 + bit) * size)
    }

    unsafe fn give_back(&mut self, address: *mut u8, size: usize) {
        let offset = address as usize % PAGE as usize;
        let slab: *mut Slab = address.sub(offset).cast();
        let slot = offset / size;
        assert!(
            (*slab).size as usize == size && offset % size == 0 && slot >= Slab::reserved(size),
            "Heap: ungültige Freigabe"
        );
        assert!((*slab).map[slot / 64] & 1 << (slot % 64) == 0, "Heap: doppelt freigegeben");
        (*slab).map[slot / 64] |= 1 << (slot % 64);
        (*slab).free += 1;
        if (*slab).free == 1 {
            self.link(slab, size);
        }
        // Leere Seite zurückgeben, aber eine pro Größe behalten, sonst wandert sie
        // bei abwechselndem Anfordern und Freigeben ständig hin und her.
        let alone = (*slab).next.is_null() && (*slab).previous.is_null();
        if (*slab).free as usize == Slab::capacity(size) && !alone {
            self.unlink(slab, size);
            frames::free(physical(slab.cast()), 0);
        }
    }
}
