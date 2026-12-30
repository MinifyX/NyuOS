// SPDX-License-Identifier: GPL-2.0-or-later
//! Was installiert ist, und Aufträge zum Installieren. Die führt nie das Programm selbst aus, sondern `msiexec`: Nur der fragt nach Rechten.
use crate::{both, files, host, machine::{self, Machine}, put};
use alloc::{format, string::String, vec::Vec};
use client::{letters::Letters, Mutex};
use msikern::{code, install::{order::{Level, Order, What}, products::{is_guid, read_key_path, state, unpacked, Product, Whose}, world::{Key, World}}};

/// So viele Zeichen hat eine Kennung mit Null.
const CODE_ROOM: u32 = 39;

struct Settings {
    level: u32,
    log: Option<(String, bool)>,
    handlers: [u64; 2],
}
static SETTINGS: Mutex<Settings> = Mutex::new(Settings { level: 3, log: None, handlers: [0; 2] });

fn world() -> Machine {
    Machine::new(Level::Silent, false)
}
/// Eine gültige Kennung, sonst nichts
unsafe fn guid(letters: Letters, text: *const u8) -> Option<String> {
    letters.read(text, None).filter(|text| is_guid(text))
}
unsafe fn give(letters: Letters, text: &str, buffer: *mut u8, room: u32) -> u32 {
    if buffer.is_null() { code::INVALID_PARAMETER } else { put(letters, text, buffer, &mut { room }) }
}

/// Führt einen Auftrag mit den Einstellungen dieses Programms aus und wartet darauf.
fn carry_out(mut order: Order) -> u32 {
    let settings = SETTINGS.lock();
    const END: u32 = 0x80;
    const ONLY_PROGRESS: u32 = 0x40;
    order.level = match settings.level & 7 {
        2 => Level::Silent,
        4 => Level::Reduced,
        5 => Level::Full,
        _ => Level::Basic,
    };
    order.tells = settings.level & END != 0 || order.level >= Level::Reduced;
    order.asks = order.level > Level::Silent && settings.level & ONLY_PROGRESS == 0;
    order.log = settings.log.clone();
    drop(settings);
    match machine::start(&format!("\"{}\" {}", host::program(false), order.line()), "", false) {
        Ok(process) => machine::wait(process),
        Err(_) => code::INSTALL_SERVICE_FAILURE,
    }
}
unsafe fn install(letters: Letters, path: *const u8, line: *const u8) -> u32 {
    let Some(path) = letters.read(path, None).filter(|path| !path.is_empty()) else { return code::INVALID_PARAMETER };
    let mut order = Order::new(What::Install, &files::full(&path));
    match order.add_properties(&letters.read(line, None).unwrap_or_default()) {
        Ok(()) => carry_out(order),
        Err(code) => code,
    }
}
unsafe fn configure(letters: Letters, product: *const u8, level: i32, state: i32) -> u32 {
    configure_ex(letters, product, level, state, core::ptr::null())
}
unsafe fn configure_ex(letters: Letters, product: *const u8, level: i32, state: i32, line: *const u8) -> u32 {
    const MOST: i32 = 0xffff;
    let Some(product) = guid(letters, product) else { return code::INVALID_PARAMETER };
    if Product::find(&world(), &product).is_none() {
        return code::UNKNOWN_PRODUCT;
    }
    let mut order = Order::new(if state == state::ABSENT { What::Remove } else { What::Install }, &product);
    match (state, level) {
        (state::ABSENT | state::DEFAULT, 0) => {}
        (state::LOCAL | state::SOURCE | state::DEFAULT, 0 | MOST) => order.set("ADDLOCAL", "ALL"),
        (state::LOCAL | state::SOURCE | state::DEFAULT, level) => order.set("INSTALLLEVEL", &format!("{level}")),
        (state::ABSENT, _) => {}
        _ => return code::INVALID_PARAMETER,
    }
    match order.add_properties(&letters.read(line, None).unwrap_or_default()) {
        Ok(()) => carry_out(order),
        Err(code) => code,
    }
}
/// Ein Merkmal eines installierten Produkts
unsafe fn feature_of(letters: Letters, product: *const u8, feature: *const u8) -> Result<(Product, String, i32), u32> {
    let (Some(product), Some(feature)) = (guid(letters, product), letters.read(feature, None).filter(|feature| !feature.is_empty())) else { return Err(code::INVALID_PARAMETER) };
    let world = world();
    let product = Product::find(&world, &product).ok_or(code::UNKNOWN_PRODUCT)?;
    let state = product.feature(&world, &feature).ok_or(code::UNKNOWN_FEATURE)?;
    Ok((product, feature, state))
}
unsafe fn configure_feature(letters: Letters, product: *const u8, feature: *const u8, state: i32) -> u32 {
    let (product, feature, _) = match feature_of(letters, product, feature) {
        Ok(found) => found,
        Err(code) => return code,
    };
    let mut order = Order::new(What::Install, &product.code);
    match state {
        state::ABSENT => order.set("REMOVE", &feature),
        state::LOCAL | state::SOURCE => order.set("ADDLOCAL", &feature),
        state::DEFAULT => order.set("ADDDEFAULT", &feature),
        _ => return code::INVALID_PARAMETER,
    }
    carry_out(order)
}
/// Buchstaben zu den Bits von REINSTALLMODE
fn modes(bits: u32) -> String {
    [(1, 'r'), (2, 'p'), (4, 'o'), (8, 'e'), (16, 'd'), (32, 'c'), (64, 'a'), (128, 'm'), (256, 'u'), (512, 's'), (1024, 'v')].iter().filter(|one| bits & one.0 != 0 && one.1 != 'r').map(|one| one.1).collect()
}
unsafe fn reinstall(letters: Letters, product: *const u8, bits: u32) -> u32 {
    let Some(product) = guid(letters, product) else { return code::INVALID_PARAMETER };
    if Product::find(&world(), &product).is_none() {
        return code::UNKNOWN_PRODUCT;
    }
    carry_out(Order::new(What::Repair(modes(bits)), &product))
}
unsafe fn reinstall_feature(letters: Letters, product: *const u8, feature: *const u8, bits: u32) -> u32 {
    match feature_of(letters, product, feature) {
        Ok((product, feature, _)) => {
            let mut order = Order::new(What::Repair(modes(bits)), &product.code);
            order.set("REINSTALL", &feature);
            carry_out(order)
        }
        Err(code) => code,
    }
}
#[bridge::export]
pub unsafe extern "system" fn MsiSetInternalUI(level: u32, window: *mut u64) -> u32 {
    let mut settings = SETTINGS.lock();
    let old = settings.level;
    if level & 7 != 0 {
        settings.level = if level & 7 == 1 { 3 } else { level };
    }
    if !window.is_null() {
        window.write(0);
    }
    old
}
/// Merkt sich nur, wer zusehen will. Gerufen wird er nicht, denn installiert wird in einem anderen Prozess.
fn handler(at: usize, new: u64) -> u64 {
    core::mem::replace(&mut SETTINGS.lock().handlers[at], new)
}
#[bridge::export]
pub extern "system" fn MsiSetExternalUIA(new: u64, _filter: u32, _context: u64) -> u64 {
    handler(0, new)
}
#[bridge::export]
pub extern "system" fn MsiSetExternalUIW(new: u64, _filter: u32, _context: u64) -> u64 {
    handler(0, new)
}
#[bridge::export]
pub unsafe extern "system" fn MsiSetExternalUIRecord(new: u64, _filter: u32, _context: u64, old: *mut u64) -> u32 {
    let before = handler(1, new);
    if !old.is_null() {
        old.write(before);
    }
    code::SUCCESS
}
unsafe fn enable_log(letters: Letters, modes: u32, path: *const u8, attributes: u32) -> u32 {
    const APPEND: u32 = 1;
    let path = letters.read(path, None).filter(|_| modes != 0);
    SETTINGS.lock().log = path.map(|path| (files::full(&path), attributes & APPEND != 0));
    code::SUCCESS
}

unsafe fn product_state(letters: Letters, product: *const u8) -> u32 {
    let found = match guid(letters, product) {
        None => state::INVALID_ARGUMENT,
        Some(product) => if Product::find(&world(), &product).is_some() { state::DEFAULT } else { state::UNKNOWN },
    };
    found as u32
}
unsafe fn product_info(letters: Letters, product: *const u8, name: *const u8, buffer: *mut u8, size: *mut u32) -> u32 {
    let (Some(product), Some(name)) = (guid(letters, product), letters.read(name, None).filter(|name| !name.is_empty())) else { return code::INVALID_PARAMETER };
    if size.is_null() && !buffer.is_null() {
        return code::INVALID_PARAMETER;
    }
    let world = world();
    let Some(product) = Product::find(&world, &product) else { return code::UNKNOWN_PRODUCT };
    match about(&world, &product, &name) {
        Some(_) if size.is_null() => code::SUCCESS,
        Some(text) => put(letters, &text, buffer, size),
        None => code::UNKNOWN_PROPERTY,
    }
}
fn about(world: &Machine, product: &Product, name: &str) -> Option<String> {
    // Diese gibt es immer, auch leer.
    const KNOWN: [&str; 26] = ["InstalledProductName", "VersionString", "HelpLink", "HelpTelephone", "InstallLocation", "InstallSource", "InstallDate", "Publisher", "LocalPackage", "URLInfoAbout", "URLUpdateInfo", "VersionMinor",
        "VersionMajor", "ProductID", "RegCompany", "RegOwner", "PackageCode", "AssignmentType", "ProductName", "Language", "Transforms", "ProductIcon", "PackageName", "Version", "InstanceType", "AuthorizedLUAApp"];
    if name == "State" {
        return Some("5".into());
    }
    KNOWN.contains(&name).then(|| product.info(world, name).unwrap_or_default())
}
const USER: u32 = 2;
const MACHINE: u32 = 4;
fn context(product: &Product) -> u32 {
    if product.whose == Whose::Everyone { MACHINE } else { USER }
}
unsafe fn product_info_ex(letters: Letters, product: *const u8, _user: *const u8, place: u32, name: *const u8, buffer: *mut u8, size: *mut u32) -> u32 {
    let (Some(code), Some(name)) = (guid(letters, product), letters.read(name, None).filter(|name| !name.is_empty())) else { return code::INVALID_PARAMETER };
    let world = world();
    let Some(product) = Product::all(&world).into_iter().find(|one| one.code.eq_ignore_ascii_case(&code) && context(one) & place != 0) else { return code::UNKNOWN_PRODUCT };
    match about(&world, &product, &name) {
        Some(_) if size.is_null() => if buffer.is_null() { code::SUCCESS } else { code::INVALID_PARAMETER },
        Some(text) => put(letters, &text, buffer, size),
        None => code::UNKNOWN_PROPERTY,
    }
}
unsafe fn enum_products(letters: Letters, index: u32, buffer: *mut u8) -> u32 {
    match Product::all(&world()).get(index as usize) {
        Some(product) => give(letters, &product.code, buffer, CODE_ROOM),
        None => code::NO_MORE_ITEMS,
    }
}
unsafe fn enum_products_ex(letters: Letters, product: *const u8, _user: *const u8, place: u32, index: u32, buffer: *mut u8, found: *mut u32, sid: *mut u8, sid_size: *mut u32) -> u32 {
    let wanted = letters.read(product, None).filter(|code| !code.is_empty());
    if place & 7 == 0 || wanted.as_ref().is_some_and(|code| !is_guid(code)) {
        return code::INVALID_PARAMETER;
    }
    let all: Vec<Product> = Product::all(&world()).into_iter().filter(|one| context(one) & place != 0 && wanted.as_ref().is_none_or(|code| one.code.eq_ignore_ascii_case(code))).collect();
    let Some(one) = all.get(index as usize) else { return if wanted.is_some() && all.is_empty() { code::UNKNOWN_PRODUCT } else { code::NO_MORE_ITEMS } };
    if !found.is_null() {
        found.write(context(one));
    }
    if !buffer.is_null() {
        give(letters, &one.code, buffer, CODE_ROOM);
    }
    let user = if let Whose::User(user) = &one.whose { user } else { "" };
    if sid_size.is_null() { code::SUCCESS } else { put(letters, user, sid, sid_size) }
}
unsafe fn enum_related(letters: Letters, upgrade: *const u8, _reserved: u32, index: u32, buffer: *mut u8) -> u32 {
    let Some(upgrade) = guid(letters, upgrade) else { return code::INVALID_PARAMETER };
    match Product::related(&world(), &upgrade).get(index as usize) {
        Some(product) => give(letters, &product.code, buffer, CODE_ROOM),
        None => code::NO_MORE_ITEMS,
    }
}
unsafe fn enum_features(letters: Letters, product: *const u8, index: u32, buffer: *mut u8, parent: *mut u8) -> u32 {
    let Some(product) = guid(letters, product) else { return code::INVALID_PARAMETER };
    let world = world();
    let Some(product) = Product::find(&world, &product) else { return code::UNKNOWN_PRODUCT };
    let all = world.values(&product.whose.public("Features", &product.packed()));
    let Some((name, value)) = all.get(index as usize) else { return code::NO_MORE_ITEMS };
    if !parent.is_null() {
        give(letters, value.to_text().unwrap_or_default().trim_start_matches('\u{6}'), parent, CODE_ROOM);
    }
    give(letters, name, buffer, CODE_ROOM)
}
/// Alle Schlüssel mit Komponenten, für diesen Benutzer und für alle
fn components(world: &Machine) -> Vec<(String, Key)> {
    let mut all = Vec::new();
    for whose in [Whose::User(world.user()), Whose::Everyone] {
        for name in world.keys(&whose.data("Components", "")).unwrap_or_default() {
            all.extend(unpacked(&name).map(|id| (id, whose.data("Components", &name))));
        }
    }
    all
}
unsafe fn enum_components(letters: Letters, index: u32, buffer: *mut u8) -> u32 {
    match components(&world()).get(index as usize) {
        Some((id, _)) => give(letters, id, buffer, CODE_ROOM),
        None => code::NO_MORE_ITEMS,
    }
}
fn clients(world: &Machine, component: &str) -> Vec<String> {
    components(world).into_iter().filter(|one| one.0.eq_ignore_ascii_case(component)).flat_map(|one| world.values(&one.1)).filter_map(|one| unpacked(&one.0)).collect()
}
unsafe fn enum_clients(letters: Letters, component: *const u8, index: u32, buffer: *mut u8) -> u32 {
    let Some(component) = guid(letters, component) else { return code::INVALID_PARAMETER };
    let all = clients(&world(), &component);
    match all.get(index as usize) {
        Some(product) => give(letters, product, buffer, CODE_ROOM),
        None => if all.is_empty() { code::UNKNOWN_COMPONENT } else { code::NO_MORE_ITEMS },
    }
}
unsafe fn product_code(letters: Letters, component: *const u8, buffer: *mut u8) -> u32 {
    let Some(component) = guid(letters, component) else { return code::INVALID_PARAMETER };
    let world = world();
    // Null steht für „bleibt für immer“ und ist kein Produkt.
    match clients(&world, &component).into_iter().find(|product| Product::find(&world, product).is_some()) {
        Some(product) => give(letters, &product, buffer, CODE_ROOM),
        None => code::UNKNOWN_COMPONENT,
    }
}
unsafe fn feature_state(letters: Letters, product: *const u8, feature: *const u8) -> u32 {
    let found = match feature_of(letters, product, feature) {
        Ok((_, _, state)) => state,
        Err(code::INVALID_PARAMETER) => state::INVALID_ARGUMENT,
        Err(_) => state::UNKNOWN,
    };
    found as u32
}
unsafe fn feature_state_ex(letters: Letters, product: *const u8, _user: *const u8, _place: u32, feature: *const u8, state: *mut i32) -> u32 {
    match feature_of(letters, product, feature) {
        Ok((_, _, found)) => {
            if !state.is_null() {
                state.write(found);
            }
            code::SUCCESS
        }
        Err(code) => code,
    }
}
unsafe fn use_feature_ex(letters: Letters, product: *const u8, feature: *const u8, _mode: u32, _reserved: u32) -> u32 {
    feature_state(letters, product, feature)
}
/// Gezählt wird das nirgends.
unsafe fn feature_usage(letters: Letters, product: *const u8, feature: *const u8, count: *mut u32, date: *mut u16) -> u32 {
    match feature_of(letters, product, feature) {
        Ok(_) => {
            if !count.is_null() {
                count.write(0);
            }
            if !date.is_null() {
                date.write(0);
            }
            code::SUCCESS
        }
        Err(code) => code,
    }
}
/// Zustand einer Komponente und wo sie liegt
fn located(world: &Machine, product: &Product, component: &str) -> (i32, String) {
    let Some(path) = product.component(world, component) else { return (state::UNKNOWN, String::new()) };
    let is_there = match read_key_path(&path) {
        Some((key, name)) => if name.is_empty() { world.keys(&key).is_some() } else { world.value(&key, &name).is_some() },
        None => world.look(path.trim_end_matches('\\')).is_some(),
    };
    (if is_there { state::LOCAL } else { state::ABSENT }, path)
}
unsafe fn state_with(letters: Letters, found: (i32, String), buffer: *mut u8, size: *mut u32) -> u32 {
    const MORE: i32 = -3;
    if !size.is_null() && found.0 == state::LOCAL && put(letters, &found.1, buffer, size) == code::MORE_DATA {
        return MORE as u32;
    }
    found.0 as u32
}
unsafe fn component_path(letters: Letters, product: *const u8, component: *const u8, buffer: *mut u8, size: *mut u32) -> u32 {
    let (Some(product), Some(component)) = (guid(letters, product), guid(letters, component)) else { return state::INVALID_ARGUMENT as u32 };
    let world = world();
    let found = Product::find(&world, &product).map_or((state::UNKNOWN, String::new()), |product| located(&world, &product, &component));
    state_with(letters, found, buffer, size)
}
unsafe fn locate(letters: Letters, component: *const u8, buffer: *mut u8, size: *mut u32) -> u32 {
    let Some(component) = guid(letters, component) else { return state::INVALID_ARGUMENT as u32 };
    let world = world();
    let all: Vec<(i32, String)> = Product::all(&world).iter().map(|product| located(&world, product, &component)).filter(|one| one.0 != state::UNKNOWN).collect();
    let best = all.iter().find(|one| one.0 == state::LOCAL).or(all.first()).cloned();
    state_with(letters, best.unwrap_or((state::UNKNOWN, String::new())), buffer, size)
}
unsafe fn component_state(letters: Letters, product: *const u8, _user: *const u8, _place: u32, component: *const u8, target: *mut i32) -> u32 {
    let (Some(product), Some(component)) = (guid(letters, product), guid(letters, component)) else { return code::INVALID_PARAMETER };
    let world = world();
    let Some(product) = Product::find(&world, &product) else { return code::UNKNOWN_PRODUCT };
    let (found, _) = located(&world, &product, &component);
    if found == state::UNKNOWN {
        return code::UNKNOWN_COMPONENT;
    }
    if !target.is_null() {
        target.write(found);
    }
    code::SUCCESS
}
/// Liefert den Pfad einer Komponente. Fehlt etwas davon, wird es vorher repariert, außer `mode` verbietet das.
unsafe fn provide(letters: Letters, product: *const u8, feature: *const u8, component: *const u8, mode: u32, buffer: *mut u8, size: *mut u32) -> u32 {
    const NO_REPAIR: [u32; 3] = [u32::MAX, u32::MAX - 1, u32::MAX - 2];
    let Some(component) = guid(letters, component) else { return code::INVALID_PARAMETER };
    let (product, feature, state) = match feature_of(letters, product, feature) {
        Ok(found) => found,
        Err(code) => return code,
    };
    let world = world();
    let mut found = located(&world, &product, &component);
    if found.0 != state::LOCAL && !NO_REPAIR.contains(&mode) {
        let mut order = Order::new(What::Repair("omus".into()), &product.code);
        if state == state::LOCAL {
            order.set("REINSTALL", &feature);
        } else {
            order = Order::new(What::Install, &product.code);
            order.set("ADDLOCAL", &feature);
        }
        let code = carry_out(order);
        if code != code::SUCCESS && code != code::SUCCESS_REBOOT_REQUIRED {
            return code;
        }
        found = located(&world, &product, &component);
    }
    match found.0 {
        state::LOCAL if size.is_null() => code::SUCCESS,
        state::LOCAL => put(letters, &found.1, buffer, size),
        state::ABSENT => code::FILE_NOT_FOUND,
        _ => code::UNKNOWN_COMPONENT,
    }
}
/// 1 bekannt, 0 nicht angegeben
unsafe fn user_info(letters: Letters, product: *const u8, user: *mut u8, user_size: *mut u32, company: *mut u8, company_size: *mut u32, serial: *mut u8, serial_size: *mut u32) -> u32 {
    const UNKNOWN: i32 = -1;
    const INVALID: i32 = -2;
    const MORE: i32 = -3;
    let Some(product) = guid(letters, product) else { return INVALID as u32 };
    let world = world();
    let Some(product) = Product::find(&world, &product) else { return UNKNOWN as u32 };
    for (name, buffer, size) in [("RegOwner", user, user_size), ("RegCompany", company, company_size), ("ProductID", serial, serial_size)] {
        let text = product.info(&world, name).unwrap_or_default();
        if !size.is_null() && put(letters, &text, buffer, size) == code::MORE_DATA {
            return MORE as u32;
        }
    }
    product.info(&world, "ProductID").is_some().into()
}
unsafe fn is_elevated(letters: Letters, product: *const u8, target: *mut i32) -> u32 {
    let Some(product) = guid(letters, product).filter(|_| !target.is_null()) else { return code::INVALID_PARAMETER };
    match Product::find(&world(), &product) {
        Some(product) => {
            target.write((product.whose == Whose::Everyone).into());
            code::SUCCESS
        }
        None => code::UNKNOWN_PRODUCT,
    }
}
/// Patches kennt NyuOS nicht, also ist auch nie einer da.
unsafe fn enum_patches(letters: Letters, product: *const u8, _index: u32, _buffer: *mut u8, _transforms: *mut u8, _size: *mut u32) -> u32 {
    match guid(letters, product) {
        None => code::INVALID_PARAMETER,
        Some(product) => if Product::find(&world(), &product).is_some() { code::NO_MORE_ITEMS } else { code::UNKNOWN_PRODUCT },
    }
}
unsafe fn enum_patches_ex(_letters: Letters, _product: *const u8, _user: *const u8, _place: u32, _filter: u32, _index: u32, _patch: *mut u8, _target: *mut u8, _found: *mut u32, _sid: *mut u8, _size: *mut u32) -> u32 {
    code::NO_MORE_ITEMS
}
unsafe fn apply_patch(_letters: Letters, _patch: *const u8, _package: *const u8, _kind: i32, _line: *const u8) -> u32 {
    code::PATCH_PACKAGE_UNSUPPORTED
}
/// Unsere Verknüpfungen zeigen immer auf eine Datei, nie auf ein Merkmal.
unsafe fn shortcut_target(_letters: Letters, _path: *const u8, _product: *mut u8, _feature: *mut u8, _component: *mut u8) -> u32 {
    code::FUNCTION_FAILED
}
both! {
    MsiInstallProductA MsiInstallProductW install => (path: [*const u8], line: [*const u8]);
    MsiConfigureProductA MsiConfigureProductW configure => (product: [*const u8], level: [i32], state: [i32]);
    MsiConfigureProductExA MsiConfigureProductExW configure_ex => (product: [*const u8], level: [i32], state: [i32], line: [*const u8]);
    MsiConfigureFeatureA MsiConfigureFeatureW configure_feature => (product: [*const u8], feature: [*const u8], state: [i32]);
    MsiReinstallProductA MsiReinstallProductW reinstall => (product: [*const u8], modes: [u32]);
    MsiReinstallFeatureA MsiReinstallFeatureW reinstall_feature => (product: [*const u8], feature: [*const u8], modes: [u32]);
    MsiEnableLogA MsiEnableLogW enable_log => (modes: [u32], path: [*const u8], attributes: [u32]);
    MsiQueryProductStateA MsiQueryProductStateW product_state => (product: [*const u8]);
    MsiGetProductInfoA MsiGetProductInfoW product_info => (product: [*const u8], name: [*const u8], buffer: [*mut u8], size: [*mut u32]);
    MsiGetProductInfoExA MsiGetProductInfoExW product_info_ex => (product: [*const u8], user: [*const u8], place: [u32], name: [*const u8], buffer: [*mut u8], size: [*mut u32]);
    MsiEnumProductsA MsiEnumProductsW enum_products => (index: [u32], buffer: [*mut u8]);
    MsiEnumProductsExA MsiEnumProductsExW enum_products_ex => (product: [*const u8], user: [*const u8], place: [u32], index: [u32], buffer: [*mut u8], found: [*mut u32], sid: [*mut u8], sid_size: [*mut u32]);
    MsiEnumRelatedProductsA MsiEnumRelatedProductsW enum_related => (upgrade: [*const u8], reserved: [u32], index: [u32], buffer: [*mut u8]);
    MsiEnumFeaturesA MsiEnumFeaturesW enum_features => (product: [*const u8], index: [u32], buffer: [*mut u8], parent: [*mut u8]);
    MsiEnumComponentsA MsiEnumComponentsW enum_components => (index: [u32], buffer: [*mut u8]);
    MsiEnumClientsA MsiEnumClientsW enum_clients => (component: [*const u8], index: [u32], buffer: [*mut u8]);
    MsiGetProductCodeA MsiGetProductCodeW product_code => (component: [*const u8], buffer: [*mut u8]);
    MsiQueryFeatureStateA MsiQueryFeatureStateW feature_state => (product: [*const u8], feature: [*const u8]);
    MsiQueryFeatureStateExA MsiQueryFeatureStateExW feature_state_ex => (product: [*const u8], user: [*const u8], place: [u32], feature: [*const u8], state: [*mut i32]);
    MsiUseFeatureA MsiUseFeatureW feature_state => (product: [*const u8], feature: [*const u8]);
    MsiUseFeatureExA MsiUseFeatureExW use_feature_ex => (product: [*const u8], feature: [*const u8], mode: [u32], reserved: [u32]);
    MsiGetFeatureUsageA MsiGetFeatureUsageW feature_usage => (product: [*const u8], feature: [*const u8], count: [*mut u32], date: [*mut u16]);
    MsiGetComponentPathA MsiGetComponentPathW component_path => (product: [*const u8], component: [*const u8], buffer: [*mut u8], size: [*mut u32]);
    MsiLocateComponentA MsiLocateComponentW locate => (component: [*const u8], buffer: [*mut u8], size: [*mut u32]);
    MsiQueryComponentStateA MsiQueryComponentStateW component_state => (product: [*const u8], user: [*const u8], place: [u32], component: [*const u8], state: [*mut i32]);
    MsiProvideComponentA MsiProvideComponentW provide => (product: [*const u8], feature: [*const u8], component: [*const u8], mode: [u32], buffer: [*mut u8], size: [*mut u32]);
    MsiGetUserInfoA MsiGetUserInfoW user_info => (product: [*const u8], user: [*mut u8], user_size: [*mut u32], company: [*mut u8], company_size: [*mut u32], serial: [*mut u8], serial_size: [*mut u32]);
    MsiIsProductElevatedA MsiIsProductElevatedW is_elevated => (product: [*const u8], elevated: [*mut i32]);
    MsiEnumPatchesA MsiEnumPatchesW enum_patches => (product: [*const u8], index: [u32], buffer: [*mut u8], transforms: [*mut u8], size: [*mut u32]);
    MsiEnumPatchesExA MsiEnumPatchesExW enum_patches_ex => (product: [*const u8], user: [*const u8], place: [u32], filter: [u32], index: [u32], patch: [*mut u8], target: [*mut u8], found: [*mut u32], sid: [*mut u8], size: [*mut u32]);
    MsiApplyPatchA MsiApplyPatchW apply_patch => (patch: [*const u8], package: [*const u8], kind: [i32], line: [*const u8]);
    MsiGetShortcutTargetA MsiGetShortcutTargetW shortcut_target => (path: [*const u8], product: [*mut u8], feature: [*mut u8], component: [*mut u8]);
}
