// SPDX-License-Identifier: GPL-2.0-or-later
//! What programs ask before they want to be pinned to the taskbar: `TaskbarManager` itself, `LimitedAccessFeatures`, which has to allow it
//! first, `Package`, because a program without one answers differently there, and `UserDataPaths`, where Firefox gets the folder with the pinned shortcuts from.
//!
//! Only the kernel knows what is pinned, and only the user changes it. What it says is passed on as it is, see `desktop/pins.rs` there.
use crate::{later, object::{inspectable, keep, Class, Face, Head, SOURCE_TABLE, WEAK_SOURCE}, runtime::{build, text, Header}, *};
use alloc::{boxed::Box, vec::Vec};
use client::ntdll::NyuTray;
use com::{refuse, Table, NOT_IMPLEMENTED, NULL_POINTER, OK};
use core::{ptr::{null, null_mut}};
use nt::{notify::{TRAY_PIN, TRAY_PINNED}, Status, Word};

const MANAGER: Guid = guid(0x8749_0a19, 0x1ad9, 0x49f4, [0xb2, 0xe8, 0x86, 0x73, 0x8d, 0xc5, 0xac, 0x40]);
const MANAGER_2: Guid = guid(0x79f0_a06e, 0x7b02, 0x4911, [0x91, 0x8c, 0xde, 0xe0, 0xbb, 0xd2, 0x0b, 0xa4]);
const MANAGERS: Guid = guid(0xdb32_ab74, 0xde52, 0x4fe6, [0xb7, 0xb6, 0x95, 0xff, 0x9f, 0x83, 0x95, 0xdf]);
/// Has no methods. It says that programs without a package may ask as well.
const FOR_DESKTOP: Guid = guid(0xcdfe_fd63, 0xe879, 0x4134, [0xb9, 0xa7, 0x82, 0x83, 0xf0, 0x5f, 0x94, 0x80]);
const PACKAGES: Guid = guid(0x4e53_4bdf, 0x2960, 0x4878, [0x97, 0xa4, 0x96, 0x24, 0xde, 0xb7, 0x2f, 0x2d]);
const FEATURES: Guid = guid(0x8be6_12d4, 0x302b, 0x5fbf, [0xa6, 0x32, 0x1a, 0x99, 0xe4, 0x3e, 0x89, 0x25]);
const FEATURE: Guid = guid(0xd451_56a6, 0x1e24, 0x5ddd, [0xab, 0xb4, 0x61, 0x88, 0xab, 0xa4, 0xd5, 0xbf]);
const PATHS: Guid = guid(0xf9c5_3912, 0xabc4, 0x46ff, [0x8a, 0x2b, 0xdc, 0x9d, 0x7f, 0xa6, 0xe5, 0x2f]);
const ALL_PATHS: Guid = guid(0x01b2_9def, 0xe062, 0x48a1, [0x8b, 0x0c, 0xf2, 0xc7, 0xa9, 0xca, 0x56, 0xc0]);

const fn table<const N: usize>(table: &'static Table<N>) -> *const () {
    (&raw const *table).cast()
}
fn code(status: Status) -> u32 {
    0x1000_0000 | status.0 // HRESULT_FROM_NT
}
/// `[pinned, allowed]`
fn look_up(action: u32) -> Result<[bool; 2], u32> {
    let mut place = [0i32; 4];
    let status = unsafe { NyuTray(action, 0, 0, 0, 0, null(), null(), place.as_mut_ptr()) };
    if status == Status::SUCCESS { Ok([place[0] != 0, place[1] != 0]) } else { Err(code(status)) }
}

static MANAGERS_TABLE: Table<7> = inspectable!(get_manager);
static DESKTOP_TABLE: Table<6> = inspectable!();
static MANAGERS_CLASS: Class = Class { name: "", kinds: &[(MANAGERS, 0), (FOR_DESKTOP, 1)], modern: true, free: keep };
static MANAGERS_ONE: Head = Head::new(&MANAGERS_CLASS, [table(&MANAGERS_TABLE), table(&DESKTOP_TABLE)]);
pub fn managers() -> u64 {
    MANAGERS_ONE.lend()
}
// `refuse` names the count of values with the object, with 32 bits the method takes them away.
static MANAGER_TABLE: Table<12> = inspectable!(supported, allowed, is_pinned, refuse::<3>, pin, refuse::<3>);
static TILES_TABLE: Table<9> = inspectable!(refuse::<3>, refuse::<3>, refuse::<3>);
static MANAGER_CLASS: Class = Class { name: "Windows.UI.Shell.TaskbarManager", kinds: &[(MANAGER, 0), (MANAGER_2, 1), (WEAK_SOURCE, 2)], modern: true, free: keep };
static MANAGER_ONE: Head = Head::new(&MANAGER_CLASS, [table(&MANAGER_TABLE), table(&TILES_TABLE), table(&SOURCE_TABLE)]);
/// There is only one for everyone.
unsafe extern "system" fn get_manager(_this: *const Face, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(MANAGER_ONE.lend() as Word);
    OK
}
unsafe extern "system" fn supported(_this: *const Face, result: *mut u8) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(1);
    OK
}
unsafe extern "system" fn allowed(_this: *const Face, result: *mut u8) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    match look_up(TRAY_PINNED) {
        Ok([_, allowed]) => result.write(allowed.into()),
        Err(error) => return error,
    }
    OK
}
unsafe extern "system" fn is_pinned(_this: *const Face, result: *mut Word) -> u32 {
    later::ask(|| look_up(TRAY_PINNED).map(|found| found[0]), result)
}
/// The answer can take a while, the user gives it.
unsafe extern "system" fn pin(_this: *const Face, result: *mut Word) -> u32 {
    later::ask(|| look_up(TRAY_PIN).map(|found| found[0]), result)
}

static PACKAGES_TABLE: Table<7> = inspectable!(own_package);
static PACKAGES_CLASS: Class = Class { name: "", kinds: &[(PACKAGES, 0)], modern: true, free: keep };
static PACKAGES_ONE: Head = Head::new(&PACKAGES_CLASS, [table(&PACKAGES_TABLE)]);
pub fn packages() -> u64 {
    PACKAGES_ONE.lend()
}
/// `Package.Current`: Programs do not know about a package here, `GetCurrentPackageFullName` says the same.
unsafe extern "system" fn own_package(_this: *const Face, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    0x8007_3d54 // APPMODEL_ERROR_NO_PACKAGE
}
static FEATURES_TABLE: Table<7> = inspectable!(unlock);
static FEATURES_CLASS: Class = Class { name: "", kinds: &[(FEATURES, 0)], modern: true, free: keep };
static FEATURES_ONE: Head = Head::new(&FEATURES_CLASS, [table(&FEATURES_TABLE)]);
pub fn features() -> u64 {
    FEATURES_ONE.lend()
}
static FEATURE_TABLE: Table<9> = inspectable!(feature_name, feature_state, feature_end);
static FEATURE_CLASS: Class = Class { name: "Windows.ApplicationModel.LimitedAccessFeatureRequestResult", kinds: &[(FEATURE, 0), (WEAK_SOURCE, 1)], modern: true, free: free_feature };
#[repr(C)]
struct Feature {
    head: Head,
    name: Vec<u16>,
}
unsafe fn free_feature(head: *mut Head) {
    drop(Box::from_raw(head.cast::<Feature>()));
}
/// Windows gives this one to everybody, with any token.
fn is_open(name: &[u16]) -> bool {
    name.iter().copied().eq("com.microsoft.windows.taskbar.pin".encode_utf16())
}
unsafe extern "system" fn unlock(_this: *const Face, name: *const Header, _token: *const Header, _reason: *const Header, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let feature = Box::leak(Box::new(Feature { head: Head::new(&FEATURE_CLASS, [table(&FEATURE_TABLE), table(&SOURCE_TABLE)]), name: text(name).to_vec() }));
    result.write(feature.head.face(0) as Word);
    OK
}
unsafe extern "system" fn feature_name(this: *const Face, result: *mut *mut Header) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    build(&[&(*object::owner::<Feature>(this)).name], result)
}
unsafe extern "system" fn feature_state(this: *const Face, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(if is_open(&(*object::owner::<Feature>(this)).name) { 2 } else { 3 }); // AvailableWithoutToken, Unknown
    OK
}
/// `IReference` to a day on which it ends. There is none.
unsafe extern "system" fn feature_end(_this: *const Face, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    OK
}

/// In the order of the methods
const FOLDERS: [Guid; 19] = [
    guid(0xab5f_b87b, 0x7ce2, 0x4f83, [0x91, 0x5d, 0x55, 0x08, 0x46, 0xc9, 0x53, 0x7b]), // CameraRoll
    guid(0x2b0f_765d, 0xc0e9, 0x4171, [0x90, 0x8e, 0x08, 0xa6, 0x11, 0xb8, 0x4f, 0xf6]), // Cookies
    guid(0xb4bf_cc3a, 0xdb2c, 0x424c, [0xb0, 0x29, 0x7f, 0xe9, 0x9a, 0x87, 0xc6, 0x41]), // Desktop
    guid(0xfdd3_9ad0, 0x238f, 0x46af, [0xad, 0xb4, 0x6c, 0x85, 0x48, 0x03, 0x69, 0xc7]), // Documents
    guid(0x374d_e290, 0x123f, 0x4565, [0x91, 0x64, 0x39, 0xc4, 0x92, 0x5e, 0x46, 0x7b]), // Downloads
    guid(0x1777_f761, 0x68ad, 0x4d8a, [0x87, 0xbd, 0x30, 0xb7, 0x59, 0xfa, 0x33, 0xdd]), // Favorites
    guid(0xd9dc_8a3b, 0xb784, 0x432e, [0xa7, 0x81, 0x5a, 0x11, 0x30, 0xa7, 0x59, 0x63]), // History
    guid(0x3524_81e8, 0x33be, 0x4251, [0xba, 0x85, 0x60, 0x07, 0xca, 0xed, 0xcf, 0x9d]), // InternetCache
    guid(0xf1b3_2785, 0x6fba, 0x4fcf, [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91]), // LocalAppData
    guid(0xa520_a1a4, 0x1780, 0x4ff6, [0xbd, 0x18, 0x16, 0x73, 0x43, 0xc5, 0xaf, 0x16]), // LocalAppDataLow
    guid(0x4bd8_d571, 0x6d19, 0x48d3, [0xbe, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0e, 0x43]), // Music
    guid(0x33e2_8130, 0x4e1e, 0x4676, [0x83, 0x5a, 0x98, 0x39, 0x5c, 0x3b, 0xc3, 0xbb]), // Pictures
    guid(0x5e6c_858f, 0x0e22, 0x4760, [0x9a, 0xfe, 0xea, 0x33, 0x17, 0xb6, 0x71, 0x73]), // Profile
    guid(0xae50_c081, 0xebd2, 0x438a, [0x86, 0x55, 0x8a, 0x09, 0x2e, 0x34, 0x98, 0x7a]), // Recent
    guid(0x3eb6_85db, 0x65f9, 0x4cf6, [0xa0, 0x3a, 0xe3, 0xef, 0x65, 0x72, 0x9f, 0x3d]), // RoamingAppData
    guid(0x3b19_3882, 0xd3ad, 0x4eab, [0x96, 0x5a, 0x69, 0x82, 0x9d, 0x1f, 0xb5, 0x9f]), // SavedPictures
    guid(0xb7be_de81, 0xdf94, 0x4682, [0xa7, 0xd8, 0x57, 0xa5, 0x26, 0x20, 0xb8, 0x6f]), // Screenshots
    guid(0xa632_93e8, 0x664e, 0x48db, [0xa0, 0x79, 0xdf, 0x75, 0x9e, 0x05, 0x09, 0xf7]), // Templates
    guid(0x1898_9b1d, 0x99b5, 0x455b, [0x84, 0x1c, 0xab, 0x7c, 0x74, 0xe4, 0xdd, 0xfc]), // Videos
];
static ALL_PATHS_TABLE: Table<8> = inspectable!(paths_for, own_paths);
static ALL_PATHS_CLASS: Class = Class { name: "", kinds: &[(ALL_PATHS, 0)], modern: true, free: keep };
static ALL_PATHS_ONE: Head = Head::new(&ALL_PATHS_CLASS, [table(&ALL_PATHS_TABLE)]);
pub fn paths() -> u64 {
    ALL_PATHS_ONE.lend()
}
static PATHS_TABLE: Table<25> = inspectable!(folder::<0>, folder::<1>, folder::<2>, folder::<3>, folder::<4>, folder::<5>, folder::<6>, folder::<7>, folder::<8>, folder::<9>, folder::<10>,
    folder::<11>, folder::<12>, folder::<13>, folder::<14>, folder::<15>, folder::<16>, folder::<17>, folder::<18>);
static PATHS_CLASS: Class = Class { name: "Windows.Storage.UserDataPaths", kinds: &[(PATHS, 0), (WEAK_SOURCE, 1)], modern: true, free: keep };
static PATHS_ONE: Head = Head::new(&PATHS_CLASS, [table(&PATHS_TABLE), table(&SOURCE_TABLE)]);
/// There are no objects for other users yet.
unsafe extern "system" fn paths_for(_this: *const Face, _user: Word, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    NOT_IMPLEMENTED
}
unsafe extern "system" fn own_paths(_this: *const Face, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(PATHS_ONE.lend() as Word);
    OK
}
unsafe extern "system" fn folder<const AT: usize>(_this: *const Face, result: *mut *mut Header) -> u32 {
    const DONT_VERIFY: u32 = 0x4000;
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(null_mut());
    // `shell32` needs this library itself, so it cannot be a fixed import.
    let library = LoadLibraryW(classes::zero("shell32.dll").as_ptr());
    let get = GetProcAddress(library, c"SHGetKnownFolderPath".as_ptr().cast());
    if get == 0 {
        return NOT_IMPLEMENTED;
    }
    let mut path: *mut u16 = null_mut();
    let status = bridge::call!(get; unsafe extern "system" fn(*const Guid, u32, u64, *mut *mut u16) -> u32; &FOLDERS[AT], DONT_VERIFY, 0, &mut path);
    if status != OK {
        return status;
    }
    let length = (0..).take_while(|&at| *path.add(at) != 0).count();
    let status = build(&[core::slice::from_raw_parts(path, length)], result);
    CoTaskMemFree(path.cast());
    status
}
