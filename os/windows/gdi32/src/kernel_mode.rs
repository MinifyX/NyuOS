// SPDX-License-Identifier: GPL-2.0-or-later
//! The `D3DKMT…` functions: how Direct3D talks to the graphics kernel of Windows. NyuOS has none, so there is no adapter to open and
//! nothing to share with other processes, and everybody hears exactly that. Status codes were measured on a real Windows with handles
//! that do not exist. Only drawing with GDI into memory of Direct3D needs no adapter, and that works.
use crate::{bitmap::{Bitmap, Info}, dib::{Dib, Format, RGB555, RGB888}, *};
use client::Mutex;
use nt::{Status, Word};

const NOT_SUPPORTED: Status = Status(0xc000_00bb);

/// No handle can be right, for nobody ever got one.
macro_rules! no_such {
    ($($name:ident)*) => { $(
        #[bridge::export]
        pub extern "system" fn $name(_about: *const u8) -> Status {
            Status::INVALID_PARAMETER
        }
    )* };
}
no_such! {
    D3DKMTOpenAdapterFromLuid D3DKMTCloseAdapter D3DKMTCreateDevice D3DKMTDestroyDevice D3DKMTEscape D3DKMTDestroyAllocation D3DKMTOpenResource2
    D3DKMTQueryResourceInfo D3DKMTQueryResourceInfoFromNtHandle D3DKMTOpenKeyedMutex D3DKMTDestroyKeyedMutex D3DKMTOpenSynchronizationObject
    D3DKMTDestroySynchronizationObject
}
macro_rules! not_shared {
    ($($name:ident = $status:expr;)*) => { $(
        #[bridge::export]
        pub extern "system" fn $name(about: *const u8) -> Status {
            if about.is_null() { Status::INVALID_PARAMETER } else { $status }
        }
    )* };
}
not_shared! {
    D3DKMTOpenResourceFromNtHandle = Status::INVALID_HANDLE;
    D3DKMTOpenSyncObjectFromNtHandle = Status::INVALID_HANDLE;
    // Windows creates one without an adapter.
    D3DKMTCreateKeyedMutex2 = NOT_SUPPORTED;
}
#[bridge::export]
pub extern "system" fn D3DKMTShareObjects(_count: u32, _objects: *const u32, _attributes: *const u8, _access: u32, _handle: *mut Word) -> Status {
    Status::INVALID_PARAMETER
}

/// D3DKMT_CREATEDCFROMMEMORY
#[repr(C)]
pub struct Lent {
    memory: *mut u8,
    format: u32,
    width: u32,
    height: u32,
    pitch: u32,
    device: Word,
    colors: *const [u8; 4],
    dc: Word,
    bitmap: Word,
}
/// What belongs together, both handles have to fit when it goes.
static PAIRS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());

/// A DC that draws straight into memory of the caller
#[bridge::export]
pub unsafe extern "system" fn D3DKMTCreateDCFromMemory(about: *mut Lent) -> Status {
    if about.is_null() {
        return Status::INVALID_PARAMETER;
    }
    let about = &mut *about;
    let format = match about.format {
        20 => Format::Triple,
        21 | 22 => Format::Masks(32, RGB888),
        23 => Format::Masks(16, [0xf800, 0x7e0, 0x1f]),
        24 | 25 => Format::Masks(16, RGB555),
        41 if about.colors.is_null() => Format::Table(8, dib::table(8)),
        41 => Format::Table(8, (0..256).map(|at| about.colors.add(at).read_unaligned()).map(|[r, g, b, _]| u32::from_be_bytes([0, r, g, b])).collect()),
        _ => return Status::INVALID_PARAMETER,
    };
    // As wide as a line has room for, and every line begins at a multiple of four bytes.
    let room = about.pitch / (format.depth() / 8);
    let (Ok(width), Ok(height), Ok(whole)) = (i32::try_from(about.width.min(room)), i32::try_from(about.height), i32::try_from(room)) else { return Status::INVALID_PARAMETER };
    let size = u64::from(about.pitch) * u64::from(about.height);
    if about.memory.is_null() || about.memory as usize % 4 != 0 || width == 0 || height == 0 || size > 1 << 30 || gdi().dc(about.device.into()).is_none() {
        return Status::INVALID_PARAMETER;
    }
    let used = if about.format == 41 { 256 } else { 0 };
    let header = Info { size: 40, width, height, planes: 1, depth: format.depth() as u16, compression: if format.depth() == 16 { 3 } else { 0 }, image_size: 0, resolution: [0; 2], used, important: used };
    let Some(bitmap) = Bitmap::lent(Dib::lent(format, header, about.memory, whole), whole) else { return Status::NO_MEMORY };
    let dc = dc::CreateCompatibleDC(about.device.into());
    let bitmap = gdi().add(Object::Bitmap(bitmap));
    if dc == 0 || bitmap == 0 || dc::SelectObject(dc, bitmap) == 0 {
        dc::DeleteDC(dc);
        object::DeleteObject(bitmap);
        return Status::NO_MEMORY;
    }
    PAIRS.lock().push((dc, bitmap));
    (about.dc, about.bitmap) = (dc as Word, bitmap as Word);
    Status::SUCCESS
}
/// The memory stays, it belongs to the caller.
#[bridge::export]
pub unsafe extern "system" fn D3DKMTDestroyDCFromMemory(about: *const [Word; 2]) -> Status {
    if about.is_null() {
        return Status::INVALID_PARAMETER;
    }
    let pair = (*about).map(u64::from);
    let mut pairs = PAIRS.lock();
    let Some(at) = pairs.iter().position(|&(dc, bitmap)| [dc, bitmap] == pair) else { return Status::INVALID_PARAMETER };
    pairs.swap_remove(at);
    drop(pairs);
    dc::DeleteDC(pair[0]);
    object::DeleteObject(pair[1]);
    Status::SUCCESS
}
