// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein geöffnetes Paket: Eigenschaften, Ordner, Merkmale und Aktionen. Dieselben Funktionen ruft auch eine eigene Aktion, dann antwortet die
//! Installation in einem anderen Prozess.
use crate::{both, database, files, handles::{add_session, call, with_record}, machine::Machine, put};
use alloc::{rc::Rc, vec::Vec};
use client::letters::Letters;
use msikern::{calls::{Answer, Op}, code, install::{order::Level, products::Product, Session}, Mode, Record};

unsafe fn name(letters: Letters, text: *const u8) -> Option<alloc::string::String> {
    letters.read(text, None)
}
/// Eine Frage mit einem Namen, die eine oder zwei Zahlen liefert
unsafe fn numbers(op: Op, install: u32, given: &[i64], text: &str, targets: &[*mut i32]) -> u32 {
    let answer = call(op, install, given, &[text], None);
    if answer.code == code::SUCCESS {
        for (target, number) in targets.iter().zip(&answer.numbers).filter(|one| !one.0.is_null()) {
            target.write(*number as i32);
        }
    }
    answer.code
}
unsafe fn text(letters: Letters, op: Op, install: u32, asked: *const u8, buffer: *mut u8, size: *mut u32) -> u32 {
    let Some(asked) = name(letters, asked) else { return code::INVALID_PARAMETER };
    let answer = call(op, install, &[], &[&asked], None);
    match answer.code {
        code::SUCCESS => put(letters, answer.texts.first().map_or("", |text| text), buffer, size),
        code => code,
    }
}
unsafe fn property(letters: Letters, install: u32, asked: *const u8, buffer: *mut u8, size: *mut u32) -> u32 {
    text(letters, Op::Property, install, asked, buffer, size)
}
unsafe fn source_path(letters: Letters, install: u32, folder: *const u8, buffer: *mut u8, size: *mut u32) -> u32 {
    text(letters, Op::SourcePath, install, folder, buffer, size)
}
unsafe fn target_path(letters: Letters, install: u32, folder: *const u8, buffer: *mut u8, size: *mut u32) -> u32 {
    text(letters, Op::TargetPath, install, folder, buffer, size)
}
unsafe fn two(letters: Letters, op: Op, install: u32, one: *const u8, other: *const u8) -> u32 {
    let Some(one) = name(letters, one) else { return code::INVALID_PARAMETER };
    call(op, install, &[], &[&one, &name(letters, other).unwrap_or_default()], None).code
}
unsafe fn set_property(letters: Letters, install: u32, name: *const u8, value: *const u8) -> u32 {
    two(letters, Op::SetProperty, install, name, value)
}
unsafe fn set_target_path(letters: Letters, install: u32, folder: *const u8, path: *const u8) -> u32 {
    if path.is_null() { code::INVALID_PARAMETER } else { two(letters, Op::SetTargetPath, install, folder, path) }
}
unsafe fn feature_state(letters: Letters, install: u32, feature: *const u8, installed: *mut i32, action: *mut i32) -> u32 {
    name(letters, feature).map_or(code::UNKNOWN_FEATURE, |feature| numbers(Op::FeatureState, install, &[], &feature, &[installed, action]))
}
unsafe fn component_state(letters: Letters, install: u32, component: *const u8, installed: *mut i32, action: *mut i32) -> u32 {
    name(letters, component).map_or(code::UNKNOWN_COMPONENT, |component| numbers(Op::ComponentState, install, &[], &component, &[installed, action]))
}
unsafe fn set_feature_state(letters: Letters, install: u32, feature: *const u8, state: i32) -> u32 {
    name(letters, feature).map_or(code::UNKNOWN_FEATURE, |feature| numbers(Op::SetFeatureState, install, &[state.into()], &feature, &[]))
}
unsafe fn set_component_state(letters: Letters, install: u32, component: *const u8, state: i32) -> u32 {
    name(letters, component).map_or(code::UNKNOWN_COMPONENT, |component| numbers(Op::SetComponentState, install, &[state.into()], &component, &[]))
}
unsafe fn set_feature_attributes(letters: Letters, install: u32, feature: *const u8, attributes: u32) -> u32 {
    name(letters, feature).map_or(code::UNKNOWN_FEATURE, |feature| numbers(Op::SetFeatureAttributes, install, &[attributes.into()], &feature, &[]))
}
/// In Blöcken zu 512 Bytes
unsafe fn feature_cost(letters: Letters, install: u32, feature: *const u8, tree: i32, state: i32, cost: *mut i32) -> u32 {
    if cost.is_null() {
        return code::INVALID_PARAMETER;
    }
    name(letters, feature).map_or(code::UNKNOWN_FEATURE, |feature| numbers(Op::FeatureCost, install, &[tree.into(), state.into()], &feature, &[cost]))
}
unsafe fn feature_states(letters: Letters, install: u32, feature: *const u8, states: *mut i32) -> u32 {
    name(letters, feature).map_or(code::UNKNOWN_FEATURE, |feature| numbers(Op::FeatureStates, install, &[], &feature, &[states]))
}
unsafe fn do_action(letters: Letters, install: u32, action: *const u8) -> u32 {
    name(letters, action).map_or(code::INVALID_PARAMETER, |action| call(Op::Action, install, &[], &[&action], None).code)
}
unsafe fn sequence(letters: Letters, install: u32, table: *const u8, mode: i32) -> u32 {
    name(letters, table).map_or(code::INVALID_PARAMETER, |table| call(Op::Sequence, install, &[mode.into()], &[&table], None).code)
}
/// 0 nein, 1 ja, 2 keine Bedingung, 3 falsch geschrieben
unsafe fn condition(letters: Letters, install: u32, text: *const u8) -> u32 {
    const WRONG: u32 = 3;
    let answer = call(Op::Condition, install, &[], &[&name(letters, text).unwrap_or_default()], None);
    answer.numbers.first().map_or(WRONG, |&verdict| verdict as u32)
}
unsafe fn feature_info(letters: Letters, product: u32, feature: *const u8, attributes: *mut u32, title: *mut u8, title_size: *mut u32, help: *mut u8, help_size: *mut u32) -> u32 {
    let Some(feature) = name(letters, feature) else { return code::INVALID_PARAMETER };
    let answer = call(Op::FeatureInfo, product, &[], &[&feature], None);
    if answer.code != code::SUCCESS {
        return answer.code;
    }
    if !attributes.is_null() {
        attributes.write(answer.numbers.first().map_or(0, |&bits| bits as u32));
    }
    let mut worst = code::SUCCESS;
    for (text, buffer, size) in [(&answer.texts[0], title, title_size), (&answer.texts[1], help, help_size)] {
        if !size.is_null() {
            worst = worst.max(put(letters, text, buffer, size));
        }
    }
    worst
}
#[bridge::export]
pub extern "system" fn MsiGetActiveDatabase(install: u32) -> u32 {
    call(Op::ActiveDatabase, install, &[], &[], None).handle
}
#[bridge::export]
pub extern "system" fn MsiGetLanguage(install: u32) -> u32 {
    call(Op::Language, install, &[], &[], None).numbers.first().map_or(0, |&language| language as u32 & 0xffff)
}
#[bridge::export]
pub extern "system" fn MsiGetMode(install: u32, mode: i32) -> i32 {
    call(Op::Mode, install, &[mode.into()], &[], None).numbers.first().map_or(0, |&is_set| (is_set != 0).into())
}
#[bridge::export]
pub extern "system" fn MsiSetMode(install: u32, mode: i32, state: i32) -> u32 {
    call(Op::SetMode, install, &[mode.into(), state.into()], &[], None).code
}
#[bridge::export]
pub extern "system" fn MsiSetInstallLevel(install: u32, level: i32) -> u32 {
    call(Op::InstallLevel, install, &[level.into()], &[], None).code
}
#[bridge::export]
pub extern "system" fn MsiVerifyDiskSpace(install: u32) -> u32 {
    call(Op::CheckSpace, install, &[], &[], None).code
}
/// Liefert den Knopf, 0 ohne Anzeige und -1 bei einer falschen Angabe.
#[bridge::export]
pub extern "system" fn MsiProcessMessage(install: u32, kind: u32, record: u32) -> i32 {
    let Some(copy) = with_record(record, |record: &mut Record| record.clone()) else { return -1 };
    let answer: Answer = call(Op::Message, install, &[kind.into()], &[], Some(copy));
    if answer.code == code::SUCCESS { answer.numbers.first().map_or(-1, |&button| button as i32) } else { -1 }
}

/// Öffnet ein Paket, ohne etwas zu installieren. Aktionen kann der Aufrufer danach selbst ausführen, mit seinen eigenen Rechten.
unsafe fn open_package(letters: Letters, path: *const u8, target: *mut u32) -> u32 {
    open_package_ex(letters, path, 0, target)
}
unsafe fn open_package_ex(letters: Letters, path: *const u8, _options: u32, target: *mut u32) -> u32 {
    let Some(path) = name(letters, path).filter(|_| !target.is_null()) else { return code::INVALID_PARAMETER };
    target.write(0);
    // `#` und eine Zahl ist eine Datenbank, die schon offen ist.
    if let Some(number) = path.strip_prefix('#') {
        let Some(database) = number.parse().ok().and_then(crate::handles::database) else { return code::INVALID_HANDLE };
        let (sheet, name) = (alloc::sync::Arc::new(msikern::base::Sheet::default()), database.borrow().name.clone());
        if database.borrow_mut().save_as(sheet.clone(), verbund::Size::Large).is_err() {
            return code::INSTALL_PACKAGE_INVALID;
        }
        return match msikern::Database::open(sheet, &name, Mode::Read) {
            Ok(copy) => opened(copy, &name, target),
            Err(_) => code::INSTALL_PACKAGE_INVALID,
        };
    }
    let path = files::full(&path);
    if files::File::open(&path, files::READ, files::OPEN).is_err() {
        return code::INSTALL_PACKAGE_OPEN_FAILED;
    }
    match database::open(&path, Mode::Read) {
        Ok(database) => opened(database, &path, target),
        Err(_) => code::INSTALL_PACKAGE_INVALID,
    }
}
unsafe fn opened(database: msikern::Database, path: &str, target: *mut u32) -> u32 {
    finish(Session::new(Rc::new(Machine::new(Level::Silent, false)), database, path, path, &Vec::new()), target)
}
unsafe fn finish(session: Result<Session, msikern::install::Stop>, target: *mut u32) -> u32 {
    match session {
        Ok(session) => {
            target.write(add_session(session));
            code::SUCCESS
        }
        Err(stop) => stop.code(),
    }
}
unsafe fn open_product(letters: Letters, product: *const u8, target: *mut u32) -> u32 {
    let Some(product) = name(letters, product).filter(|_| !target.is_null()) else { return code::INVALID_PARAMETER };
    target.write(0);
    let world = Rc::new(Machine::new(Level::Silent, false));
    match Product::find(&*world, &product) {
        Some(product) => finish(Session::installed(world, &product, &[]), target),
        None => code::UNKNOWN_PRODUCT,
    }
}
both! {
    MsiGetPropertyA MsiGetPropertyW property => (install: [u32], name: [*const u8], buffer: [*mut u8], size: [*mut u32]);
    MsiGetProductPropertyA MsiGetProductPropertyW property => (product: [u32], name: [*const u8], buffer: [*mut u8], size: [*mut u32]);
    MsiSetPropertyA MsiSetPropertyW set_property => (install: [u32], name: [*const u8], value: [*const u8]);
    MsiGetSourcePathA MsiGetSourcePathW source_path => (install: [u32], folder: [*const u8], buffer: [*mut u8], size: [*mut u32]);
    MsiGetTargetPathA MsiGetTargetPathW target_path => (install: [u32], folder: [*const u8], buffer: [*mut u8], size: [*mut u32]);
    MsiSetTargetPathA MsiSetTargetPathW set_target_path => (install: [u32], folder: [*const u8], path: [*const u8]);
    MsiGetFeatureStateA MsiGetFeatureStateW feature_state => (install: [u32], feature: [*const u8], installed: [*mut i32], action: [*mut i32]);
    MsiSetFeatureStateA MsiSetFeatureStateW set_feature_state => (install: [u32], feature: [*const u8], state: [i32]);
    MsiSetFeatureAttributesA MsiSetFeatureAttributesW set_feature_attributes => (install: [u32], feature: [*const u8], attributes: [u32]);
    MsiGetComponentStateA MsiGetComponentStateW component_state => (install: [u32], component: [*const u8], installed: [*mut i32], action: [*mut i32]);
    MsiSetComponentStateA MsiSetComponentStateW set_component_state => (install: [u32], component: [*const u8], state: [i32]);
    MsiGetFeatureCostA MsiGetFeatureCostW feature_cost => (install: [u32], feature: [*const u8], tree: [i32], state: [i32], cost: [*mut i32]);
    MsiGetFeatureValidStatesA MsiGetFeatureValidStatesW feature_states => (install: [u32], feature: [*const u8], states: [*mut i32]);
    MsiGetFeatureInfoA MsiGetFeatureInfoW feature_info => (product: [u32], feature: [*const u8], attributes: [*mut u32], title: [*mut u8], title_size: [*mut u32], help: [*mut u8], help_size: [*mut u32]);
    MsiEvaluateConditionA MsiEvaluateConditionW condition => (install: [u32], text: [*const u8]);
    MsiDoActionA MsiDoActionW do_action => (install: [u32], action: [*const u8]);
    MsiSequenceA MsiSequenceW sequence => (install: [u32], table: [*const u8], mode: [i32]);
    MsiOpenPackageA MsiOpenPackageW open_package => (path: [*const u8], target: [*mut u32]);
    MsiOpenPackageExA MsiOpenPackageExW open_package_ex => (path: [*const u8], options: [u32], target: [*mut u32]);
    MsiOpenProductA MsiOpenProductW open_product => (product: [*const u8], target: [*mut u32]);
}
