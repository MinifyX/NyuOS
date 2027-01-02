// SPDX-License-Identifier: GPL-2.0-or-later
//! What browsers ask before they want to be pinned to the taskbar. Nothing here asks the user anything.
use super::*;

const MANAGER: Guid = guid(0x8749_0a19, 0x1ad9, 0x49f4, [0xb2, 0xe8, 0x86, 0x73, 0x8d, 0xc5, 0xac, 0x40]);
const MANAGER_2: Guid = guid(0x79f0_a06e, 0x7b02, 0x4911, [0x91, 0x8c, 0xde, 0xe0, 0xbb, 0xd2, 0x0b, 0xa4]);
const MANAGERS: Guid = guid(0xdb32_ab74, 0xde52, 0x4fe6, [0xb7, 0xb6, 0x95, 0xff, 0x9f, 0x83, 0x95, 0xdf]);
const FOR_DESKTOP: Guid = guid(0xcdfe_fd63, 0xe879, 0x4134, [0xb9, 0xa7, 0x82, 0x83, 0xf0, 0x5f, 0x94, 0x80]);
const PACKAGES: Guid = guid(0x4e53_4bdf, 0x2960, 0x4878, [0x97, 0xa4, 0x96, 0x24, 0xde, 0xb7, 0x2f, 0x2d]);
const FEATURES: Guid = guid(0x8be6_12d4, 0x302b, 0x5fbf, [0xa6, 0x32, 0x1a, 0x99, 0xe4, 0x3e, 0x89, 0x25]);
const PATHS: Guid = guid(0x01b2_9def, 0xe062, 0x48a1, [0x8b, 0x0c, 0xf2, 0xc7, 0xa9, 0xca, 0x56, 0xc0]);
/// `IAsyncOperation<bool>`
const QUESTION: Guid = guid(0xcdb5_efb3, 0x5788, 0x509d, [0x9b, 0xe1, 0x71, 0xcc, 0xb8, 0xa3, 0x36, 0x2a]);
/// FOLDERID_RoamingAppData, FOLDERID_Profile and FOLDERID_Downloads, and which methods they belong to
const FOLDERS: [(usize, Guid); 3] = [
    (20, guid(0x3eb6_85db, 0x65f9, 0x4cf6, [0xa0, 0x3a, 0xe3, 0xef, 0x65, 0x72, 0x9f, 0x3d])),
    (18, guid(0x5e6c_858f, 0x0e22, 0x4760, [0x9a, 0xfe, 0xea, 0x33, 0x17, 0xb6, 0x71, 0x73])),
    (10, guid(0x374d_e290, 0x123f, 0x4565, [0x91, 0x64, 0x39, 0xc4, 0x92, 0x5e, 0x46, 0x7b])),
];
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetKnownFolderPath(kind: *const u8, flags: u32, token: u64, path: *mut *mut u16) -> u32;
    fn SHGetKnownFolderItem(folder: *const Guid, flags: u32, token: u64, kind: *const Guid, object: *mut u64) -> u32;
}
/// FOLDERID_AppsFolder, IShellItem, BHID_EnumItems, IEnumShellItems, IShellItem2
const APPS: [Guid; 5] = [
    guid(0x1e87_508d, 0x89c2, 0x42f0, [0x8a, 0x7e, 0x64, 0x5a, 0x0f, 0x50, 0xca, 0x58]),
    guid(0x4382_6d1e, 0xe718, 0x42ee, [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe]),
    guid(0x94f6_0519, 0x2850, 0x4924, [0xaa, 0x5a, 0xd1, 0x5e, 0x84, 0x86, 0x80, 0x39]),
    guid(0x7062_9033, 0xe363, 0x4a28, [0xa5, 0x67, 0x0d, 0xb7, 0x80, 0x06, 0xe6, 0xd7]),
    guid(0x7e9f_b0d3, 0x919f, 0x4307, [0xab, 0x2e, 0x9b, 0x18, 0x60, 0x31, 0x0c, 0x93]),
];
/// PROPERTYKEY
#[repr(C)]
struct Key(Guid, u32);
/// PKEY_AppUserModel_ID, PKEY_ItemNameDisplay and one that nobody knows
const KEYS: [Key; 3] = [
    Key(guid(0x9f4c_2855, 0x9f79, 0x4b39, [0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3]), 5),
    Key(guid(0xb725_f130, 0x47ef, 0x101a, [0xa5, 0xf1, 0x02, 0x60, 0x8c, 0x9e, 0xeb, 0xac]), 10),
    Key(guid(0x1234_5678, 0x1234, 0x1234, [1, 2, 3, 4, 5, 6, 7, 8]), 77),
];
unsafe fn has_text(path: *mut u16) -> bool {
    let some = !path.is_null() && *path != 0;
    CoTaskMemFree(path.cast());
    some
}
/// The folder with all programs. Firefox waits for its own shortcut in there. Which ones there are is nobody's business.
unsafe fn apps() {
    let (mut folder, mut list, mut path) = (7, 7, null_mut());
    say!("folder: {:x}", SHGetKnownFolderItem(&APPS[0], 0, 0, &APPS[1], &mut folder));
    say!("  path: {:x}", call!(folder, 5; (u32, *mut *mut u16); 0x8005_8000, &mut path));
    say!("  {}", has_text(path));
    say!("  inside: {:x}", call!(folder, 3; (u64, *const Guid, *const Guid, *mut u64); 0, &APPS[2], &APPS[3], &mut list));
    let (mut count, mut named, mut shown) = (0, 0, 0);
    loop {
        let (mut item, mut got) = (7, 7u32);
        let status = call!(list, 3; (u32, *mut u64, *mut u32); 1, &mut item, &mut got);
        if status != 0 {
            say!("  end: {status:x}");
            say!("  {got} {item}");
            break;
        }
        let (status, better) = query(item, &APPS[4]);
        let [mut name, mut title, mut nothing] = [null_mut(); 3];
        let answers = [call!(better, 17; (*const Key, *mut *mut u16); &KEYS[0], &mut name), call!(better, 17; (*const Key, *mut *mut u16); &KEYS[1], &mut title)];
        if count == 0 {
            say!("  first: {status:x} {answers:x?}, unknown {:x}", call!(better, 17; (*const Key, *mut *mut u16); &KEYS[2], &mut nothing));
            say!("  {}", has_text(nothing));
        }
        named += i32::from(has_text(name));
        shown += i32::from(has_text(title));
        count += 1;
        release(better);
        release(item);
    }
    say!("  some: {}, all with a name: {} {}", count > 0, named == count, shown == count);
    say!("  skip past the end: {:x}", call!(list, 4; (u32); 1));
    release(list);
    release(folder);
}

/// What an object calls itself
unsafe fn class(object: u64) -> String {
    let mut name = 0;
    say!("name: {:x}", call!(object, 4; (*mut u64); &mut name));
    take(name)
}
unsafe fn factory(name: &str, kind: &Guid) -> u64 {
    let (class, mut result) = (string(name), 0);
    say!("{name}: {:x}", RoGetActivationFactory(class, kind, &mut result));
    WindowsDeleteString(class);
    result
}
pub unsafe fn run() {
    let managers = factory("Windows.UI.Shell.TaskbarManager", &MANAGERS);
    let (mut manager, mut yes) = (0, 7u8);
    say!("for the desktop: {:x}, get: {:x}", knows(managers, &FOR_DESKTOP), call!(managers, 6; (*mut u64); &mut manager));
    say!("{}", class(manager));
    say!("tiles: {:x}, agile: {:x}", knows(manager, &MANAGER_2), knows(manager, &AGILE));
    say!("itself: {:x}, supported: {:x}", knows(manager, &MANAGER), call!(manager, 6; (*mut u8); &mut yes));
    // Windows says no to programs with 32 bits. Here they can be pinned like all others.
    say!("{}", yes == 1 || cfg!(target_pointer_width = "32"));
    // Whether it may ask depends on who is in front.
    say!("allowed: {:x} {}", call!(manager, 7; (*mut u8); &mut yes), yes < 2);
    let mut question = 0;
    say!("pinned: {:x}", call!(manager, 8; (*mut u64); &mut question));
    say!("{}", class(question));
    let (status, info) = query(question, &ASYNC_INFO);
    let mut state = 0u32;
    for _ in 0..500 {
        call!(info, 7; (*mut u32); &mut state);
        if state != 0 {
            break;
        }
        crate::api::Sleep(10);
    }
    say!("info: {status:x}, itself: {:x}, state {state}, result: {:x}", knows(question, &QUESTION), call!(question, 8; (*mut u8); &mut yes));
    say!("{yes}");
    [info, question, manager, managers].into_iter().for_each(|object| { release(object); });

    let (packages, mut package) = (factory("Windows.ApplicationModel.Package", &PACKAGES), 7);
    say!("own package: {:x}", call!(packages, 6; (*mut u64); &mut package));
    say!("{package}");
    release(packages);
    let features = factory("Windows.ApplicationModel.LimitedAccessFeatures", &FEATURES);
    let (none, token) = (0, string("Unsinn"));
    for name in ["com.microsoft.windows.taskbar.pin", "gibt.es.nicht"] {
        let (feature, mut result, mut text, mut state, mut end) = (string(name), 0, 0, 7u32, 7);
        for token in [none, token] {
            say!("{name}: {:x}", call!(features, 6; (u64, u64, u64, *mut u64); feature, token, none, &mut result));
            let status = call!(result, 6; (*mut u64); &mut text);
            say!("  {} {status:x} {}", class(result), take(text));
            say!("  state {:x}, end {:x}", call!(result, 7; (*mut u32); &mut state), call!(result, 8; (*mut u64); &mut end));
            say!("  {state} {end}");
            release(result);
        }
        WindowsDeleteString(feature);
    }
    WindowsDeleteString(token);
    release(features);

    let all = factory("Windows.Storage.UserDataPaths", &PATHS);
    let mut paths = 0;
    say!("own: {:x}", call!(all, 7; (*mut u64); &mut paths));
    say!("{}", class(paths));
    for (number, folder) in FOLDERS {
        let (mut text, mut path) = (0, null_mut());
        let status = call!(paths, number; (*mut u64); &mut text);
        SHGetKnownFolderPath(folder.0.as_ptr(), 0x4000, 0, &mut path);
        let wanted = String::from_utf16_lossy(core::slice::from_raw_parts(path, (0..).take_while(|&at| *path.add(at) != 0).count()));
        CoTaskMemFree(path.cast());
        say!("{number}: {status:x} {}", take(text) == wanted);
    }
    release(paths);
    release(all);
    apps();
}
