// SPDX-License-Identifier: GPL-2.0-or-later
//! Pakete installieren und entfernen. Dabei läuft nie etwas aus dem Paket, es werden nur geprüfte Dateien abgelegt.
//!
//! Jedes Paket hat einen Ordner mit seinem vollen Namen. Daneben liegt eine leere Datei mit demselben Namen und `MARK` dahinter. Erst mit ihr gilt
//! es als installiert: Sie entsteht nach der letzten Datei und verschwindet vor der ersten. Ein eigenes Verzeichnis, das dazu passen müsste, gibt
//! es nicht. Fällt mittendrin der Strom aus, ist das Paket also ganz da oder gar nicht, und `clean` räumt den Rest weg.
use crate::{is_bundle, Architecture, Bundle, CapabilityKind, Dependency, Fault, File, Manifest, Package, Version, MANIFEST};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use ordner::{names, zip::{self, Source}, Path};
use zert::{Certificate, Examined, Roots};

/// Endung der leeren Datei, mit der ein Paket als installiert gilt. In vollen Namen steht nach dem Herausgeber nie ein Punkt.
const MARK: &str = ".fertig";
/// Liegt im Ordner eines Pakets und nennt seine Programme fürs Startmenü, je Zeile Pfad und Titel mit einem Tabulator dazwischen. So muss der
/// Kernel kein Manifest lesen.
const PROGRAMS: &str = "NyuOS.Programme";
/// Folder beside the packages, last in `Path`: one small file for every name by which a program in a package starts in the console. In it stands the
/// path of the program, from the folder with all packages on. `kernel32` and the kernel start that one instead, see `launch` and `packages` there.
/// No full name of a package looks like this, they all have underscores.
pub const ALIASES: &str = "Namen";

/// Der Ordner mit allen Paketen. Pfade gelten ab dort, leer ist er selbst. Fehler sind Nummern von Windows.
pub trait Store {
    type File;
    /// Namen und ob es Ordner sind
    fn list(&mut self, folder: &[u16]) -> Result<Vec<(Path, bool)>, u32>;
    fn read(&mut self, file: &[u16]) -> Result<Vec<u8>, u32>;
    fn make_folder(&mut self, folder: &[u16]) -> Result<(), u32>;
    /// Scheitert, wenn es sie schon gibt.
    fn create(&mut self, file: &[u16]) -> Result<Self::File, u32>;
    fn write(&mut self, file: &mut Self::File, data: &[u8]) -> Result<(), u32>;
    /// Danach übersteht sie einen Stromausfall.
    fn close(&mut self, file: Self::File) -> Result<(), u32>;
    /// Ein Ordner muss schon leer sein.
    fn remove(&mut self, path: &[u16], is_folder: bool) -> Result<(), u32>;
}
/// Was der Rechner kann und wem er vertraut
pub struct System<'a> {
    pub roots: &'a Roots,
    /// Sekunden seit 1970
    pub now: u64,
    pub version: Version,
    pub is_revoked: &'a mut dyn FnMut(&Examined) -> bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    Package(Fault),
    /// Das Zertifikat wurde zurückgezogen.
    Revoked,
    /// Für einen anderen Prozessor
    Architecture,
    /// Für ein anderes oder neueres Windows
    Target,
    /// Gehört nur als Teil zu einem anderen Paket
    Part,
    /// Verlangt etwas, das NyuOS nicht einzeln freigeben kann
    Capability(String),
    /// Genau diese Fassung ist schon da.
    Present,
    /// Eine neuere ist schon da.
    Newer(Version),
    /// Dieses Paket fehlt noch.
    Needs(String),
    /// Zum Entfernen: Dieses Paket braucht es noch.
    NeededBy(String),
    /// Zum Entfernen: Es ist nicht da.
    Absent,
    /// Seit dem Ansehen liegt dort ein anderes Paket.
    Swapped,
    /// Fehlernummer des Datenträgers
    Disk(u32),
}
impl From<Fault> for Refusal {
    fn from(fault: Fault) -> Self {
        Refusal::Package(fault)
    }
}
impl From<u32> for Refusal {
    fn from(number: u32) -> Self {
        Refusal::Disk(number)
    }
}

/// Gehören beide zusammen, sodass die neuere die ältere ablöst? Von einer Laufzeit braucht es für jeden Prozessor eine, von einer App nur eine.
fn is_same_line(one: &Manifest, other: &Manifest) -> bool {
    let (a, b) = (&one.identity, &other.identity);
    a.family().eq_ignore_ascii_case(&b.family()) && a.resource.eq_ignore_ascii_case(&b.resource)
        && (a.architecture == b.architecture || !one.is_framework && !other.is_framework)
}
fn is_met_by(need: &Dependency, architecture: Architecture, other: &Manifest) -> bool {
    let own = &other.identity;
    other.is_framework && own.name.eq_ignore_ascii_case(&need.name) && own.publisher == need.publisher && own.version >= need.least
        && (own.architecture == architecture || own.architecture == Architecture::Neutral || architecture == Architecture::Neutral)
}
fn marked(full: &str) -> Path {
    names::units(&format!("{full}{MARK}"))
}
/// Namen aller Pakete mit Marke und alles andere, das hier liegt
fn look<S: Store>(store: &mut S) -> Result<(Vec<String>, Vec<(Path, bool)>), u32> {
    let all = store.list(&[])?;
    let is_there = |name: &[u16], folder: bool| all.iter().any(|one| one.1 == folder && names::same(&one.0, name));
    let (mut done, mut rest) = (Vec::new(), Vec::new());
    for (name, is_folder) in &all {
        let text = names::text(name);
        let is_whole = if *is_folder { is_there(&marked(&text), false) } else { text.strip_suffix(MARK).is_some_and(|full| is_there(&names::units(full), true)) };
        match (is_folder, is_whole) {
            (true, true) => done.push(text),
            (false, true) => {}
            (true, false) if names::same(name, &names::units(ALIASES)) => {}
            _ => rest.push((name.clone(), *is_folder)),
        }
    }
    Ok((done, rest))
}
/// Alle mit Marke, auch eine ältere Fassung, die nach einem Abbruch noch da ist
fn whole<S: Store>(store: &mut S) -> Result<Vec<Manifest>, u32> {
    let mut all = Vec::new();
    for full in look(store)?.0 {
        let bytes = store.read(&names::join(&names::units(&full), &names::units(MANIFEST)))?;
        // Hierher schreibt nur das System. Passt etwas nicht, ist die Platte beschädigt, und dann gilt nur dieses Paket nicht.
        all.extend(Manifest::read(&bytes).filter(|manifest| manifest.identity.full().eq_ignore_ascii_case(&full)));
    }
    Ok(all)
}
fn is_replaced(one: &Manifest, all: &[Manifest]) -> bool {
    all.iter().any(|other| is_same_line(one, other) && other.identity.version > one.identity.version)
}
/// Alle installierten Pakete
pub fn installed<S: Store>(store: &mut S) -> Result<Vec<Manifest>, u32> {
    let all = whole(store)?;
    let keep: Vec<bool> = all.iter().map(|one| !is_replaced(one, &all)).collect();
    Ok(all.into_iter().zip(keep).filter(|one| one.1).map(|one| one.0).collect())
}

/// Löscht einen Ordner mit allem darin. Was gerade benutzt wird, bleibt liegen, der Rest geht trotzdem.
fn remove_tree<S: Store>(store: &mut S, top: &[u16]) -> Result<(), u32> {
    let (mut folders, mut at, mut result) = (vec![top.to_vec()], 0, Ok(()));
    while at < folders.len() {
        let folder = folders[at].clone();
        at += 1;
        for (name, is_folder) in store.list(&folder)? {
            let path = names::join(&folder, &name);
            if is_folder {
                folders.push(path);
            } else {
                result = result.and(store.remove(&path, false));
            }
        }
    }
    for folder in folders.iter().rev() {
        result = result.and(store.remove(folder, true));
    }
    result
}
/// Nimmt zuerst die Marke weg. Danach ist es nicht mehr installiert, auch wenn das Löschen dahinter scheitert.
fn take_away<S: Store>(store: &mut S, full: &str) -> Result<(), u32> {
    store.remove(&marked(full), false)?;
    // Bleibt etwas liegen, holt es `clean` beim nächsten Mal.
    let _ = remove_tree(store, &names::units(full));
    Ok(())
}
/// Räumt weg, was nach einem Abbruch oder von einem noch laufenden Programm übrig ist.
pub fn clean<S: Store>(store: &mut S) -> Result<(), u32> {
    let mut result = Ok(());
    for (name, is_folder) in look(store)?.1 {
        result = result.and(if is_folder { remove_tree(store, &name) } else { store.remove(&name, false) });
    }
    let all = whole(store)?;
    for one in all.iter().filter(|one| is_replaced(one, &all)) {
        result = result.and(take_away(store, &one.identity.full()));
    }
    result.and(align(store))
}
/// Which names there should be, each with its program
fn aliases(all: &[Manifest]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for one in all {
        for program in one.applications.iter().filter(|program| program.is_classic && !program.program.is_empty()) {
            let target = format!("{}\\{}", one.identity.full(), names::text(&program.program));
            found.extend(program.aliases.iter().map(|name| (name.clone(), target.clone())));
        }
    }
    found
}
/// Makes the names match the installed packages. Whoever has a name keeps it, also in a newer version: Another package cannot take it away.
fn align<S: Store>(store: &mut S) -> Result<(), u32> {
    let top = names::units(ALIASES);
    let wanted = aliases(&installed(store)?);
    let is_there = store.list(&[])?.iter().any(|one| one.1 && names::same(&one.0, &top));
    let old = if is_there { store.list(&top)? } else { Vec::new() };
    let (mut result, mut kept): (_, Vec<Path>) = (Ok(()), Vec::new());
    for (name, is_folder) in old {
        let path = names::join(&top, &name);
        if is_folder {
            result = result.and(remove_tree(store, &path));
            continue;
        }
        let target = String::from_utf8(store.read(&path)?).unwrap_or_default();
        // After an update the version in the old path is gone, but the family is still the same.
        let new = wanted.iter().find(|one| names::same(&names::units(&one.0), &name) && family_of(&one.1) == family_of(&target)).map(|one| &one.1);
        if new == Some(&target) {
            kept.push(name);
        } else {
            result = result.and(store.remove(&path, false));
            if let Some(new) = new {
                result = result.and(name_program(store, &path, new));
                kept.push(name);
            }
        }
    }
    if !is_there && !wanted.is_empty() {
        store.make_folder(&top)?;
    }
    for (name, target) in &wanted {
        let name = names::units(name);
        if !kept.iter().any(|old| names::same(old, &name)) {
            result = result.and(name_program(store, &names::join(&top, &name), target));
            kept.push(name);
        }
    }
    if is_there && kept.is_empty() {
        result = result.and(store.remove(&top, true));
    }
    result
}
/// Name and maker of the package that a path leads into
fn family_of(target: &str) -> Option<(&str, &str)> {
    let mut parts = target.split_once('\\')?.0.split('_');
    Some((parts.next()?, parts.nth(3)?))
}
/// Cut short by a power failure it leads nowhere. `align` sees that and writes it again.
fn name_program<S: Store>(store: &mut S, path: &[u16], target: &str) -> Result<(), u32> {
    let mut file = store.create(path)?;
    let done = store.write(&mut file, target.as_bytes());
    store.close(file)?;
    done
}

/// Passt es zu diesem Rechner und zu dem, was schon da ist?
fn check(new: &Manifest, version: Version, others: &[Manifest]) -> Result<(), Refusal> {
    if new.is_resource {
        return Err(Refusal::Part);
    }
    if !matches!(new.identity.architecture, Architecture::X64 | Architecture::X86 | Architecture::Neutral) {
        return Err(Refusal::Architecture);
    }
    let fits = |name: &str| ["Windows.Desktop", "Windows.Universal"].iter().any(|one| one.eq_ignore_ascii_case(name));
    if !new.targets.is_empty() && !new.targets.iter().any(|target| fits(&target.name) && target.least <= version) {
        return Err(Refusal::Target);
    }
    // Mit `runFullTrust` darf es ohnehin alles, was der Benutzer darf.
    if let Some(one) = new.capabilities.iter().find(|one| one.kind == CapabilityKind::Restricted).filter(|_| !new.is_full_trust()) {
        return Err(Refusal::Capability(one.name.clone()));
    }
    if let Some(old) = others.iter().find(|old| is_same_line(old, new)) {
        let (old, new) = (&old.identity, &new.identity);
        if old.version > new.version {
            return Err(Refusal::Newer(old.version));
        }
        // Dieselbe Fassung für einen anderen Prozessor wäre ein Tausch, bei dem niemand weiß, welche gelten soll.
        if old.version == new.version {
            return Err(Refusal::Present);
        }
    }
    match new.dependencies.iter().find(|need| !others.iter().any(|other| is_met_by(need, new.identity.architecture, other))) {
        Some(need) => Err(Refusal::Needs(need.name.clone())),
        None => Ok(()),
    }
}
/// Legt alle Dateien ab. Jedes Stück ist geprüft, bevor es auf die Platte kommt.
fn lay_out<S: Store>(store: &mut S, package: &Package, source: &mut dyn Source, top: &[u16]) -> Result<(), Refusal> {
    store.make_folder(top)?;
    let mut made: Vec<Vec<char>> = Vec::new();
    for file in &package.files {
        for (at, _) in file.name.iter().enumerate().filter(|one| *one.1 == u16::from(b'\\')) {
            let key = names::folded(&file.name[..at]);
            if let Err(place) = made.binary_search(&key) {
                store.make_folder(&names::join(top, &file.name[..at]))?;
                made.insert(place, key);
            }
        }
        let mut target = store.create(&names::join(top, &file.name))?;
        let done = package.unpack(source, file, &mut |part| store.write(&mut target, part).map_err(zip::Fault::Disk));
        // Schließen auch nach einem Fehler, sonst ließe sie sich nicht löschen.
        let closed = store.close(target);
        done?;
        closed?;
    }
    Ok(())
}
/// Öffnet ein Paket oder das passende aus einem Bündel. `work` bekommt es mit seiner Quelle und der Prüfsumme der äußersten Unterschrift.
fn with_package<T>(source: &mut dyn Source, system: System, work: impl FnOnce(&Package, &mut dyn Source, [u8; 32]) -> Result<T, Refusal>) -> Result<T, Refusal> {
    let System { roots, now, is_revoked, .. } = system;
    let mut check = |signer: &Examined| if is_revoked(signer) { Err(Refusal::Revoked) } else { Ok(()) };
    if is_bundle(source)? {
        let bundle = Bundle::open(source, roots, now)?;
        check(&bundle.signer)?;
        let part = bundle.best(true).ok_or(Refusal::Architecture)?;
        let package = bundle.part(source, part, roots, now)?;
        check(&package.signer)?;
        work(&package, &mut bundle.inside(source, part), bundle.seal)
    } else {
        let package = Package::open(source, roots, now)?;
        check(&package.signer)?;
        work(&package, source, package.seal)
    }
}
/// Was auf der Karte steht, bevor jemand zustimmt
pub struct Preview {
    /// Damit installiert `install` danach genau dieses Paket.
    pub seal: [u8; 32],
    pub title: String,
    pub version: Version,
    /// So viel belegt es auf der Platte, in Bytes.
    pub size: u64,
    /// Wer unterschrieben hat, und wer dafür bürgt
    pub company: String,
    pub issuer: String,
    /// Siehe `rights`
    pub rights: String,
    /// Rechte, für die es keinen Buchstaben gibt
    pub others: Vec<String>,
    /// Bilder für die Karte, das beste zuerst. Ob sie sich lesen lassen, weiß man erst danach.
    pub pictures: Vec<Vec<u8>>,
}
/// Sieht ein Paket nur an. Ließe es sich nicht installieren, kommt gleich der Grund.
pub fn look_at<S: Store>(store: &mut S, source: &mut dyn Source, system: System) -> Result<Preview, Refusal> {
    let version = system.version;
    with_package(source, system, |package, source, seal| {
        const MISSING: [u32; 2] = [2, 3];
        // Vor dem ersten Paket gibt es den Ordner noch nicht.
        let others = installed(store).or_else(|code| if MISSING.contains(&code) { Ok(Vec::new()) } else { Err(code) })?;
        let new = &package.manifest;
        check(new, version, &others)?;
        let own = Certificate::read(&package.signer.path[0]).ok();
        let firm = |name: Option<&[u8]>| name.and_then(zert::organization);
        let issuer = firm(own.as_ref().map(|own| own.issuer())).unwrap_or_default();
        let from_store = own.as_ref().is_some_and(|own| own.is_from_store()) && issuer == "Microsoft Corporation";
        let named = Some(&new.company).filter(|name| from_store && !name.is_empty() && !name.starts_with("ms-resource:"));
        // Der Titel darf auch auf einen Text im Paket zeigen, den hier noch niemand liest.
        let title = if new.title.is_empty() || new.title.starts_with("ms-resource:") { &new.identity.name } else { &new.title };
        let (rights, unknown) = rights(new);
        let mut pictures = Vec::new();
        for file in pictures_of(package) {
            let mut bytes = Vec::new();
            package.unpack(source, file, &mut |part| {
                bytes.extend_from_slice(part);
                Ok(())
            })?;
            pictures.push(bytes);
        }
        Ok(Preview { seal, title: title.clone(), version: new.identity.version, size: package.files.iter().map(|file| file.size).sum(),
            company: firm(own.as_ref().map(|own| own.subject())).or_else(|| named.cloned()).unwrap_or_else(|| new.identity.publisher.clone()),
            issuer, rights, others: unknown, pictures })
    })
}
/// Höchstens so viele Bilder kommen in Frage, und so groß darf eins sein.
const MOST_PICTURES: usize = 4;
const LARGEST_PICTURE: u64 = 1 << 20;
/// Zu `Logo.png` gibt es meist nur `Logo.scale-200.png` und Ähnliches. Das größte ist das schärfste.
fn pictures_of(package: &Package) -> Vec<&File> {
    let new = &package.manifest;
    let mut all = Vec::new();
    for wanted in new.applications.iter().take(1).map(|one| &one.picture).chain([&new.logo]) {
        let wanted = names::text(wanted).to_lowercase();
        let Some((stem, ending)) = wanted.rsplit_once('.') else { continue };
        let fits = |file: &&File| {
            let name = names::text(&file.name).to_lowercase();
            let middle = name.strip_prefix(stem).and_then(|rest| rest.strip_suffix(ending)).and_then(|rest| rest.strip_suffix('.'));
            // Bilder für hohen Kontrast haben nur eine Farbe.
            (1..=LARGEST_PICTURE).contains(&file.size) && middle.is_some_and(|middle| middle.is_empty() || middle.starts_with('.') && !middle.contains("contrast"))
        };
        let mut found: Vec<&File> = package.files.iter().filter(fits).collect();
        found.sort_by_key(|file| core::cmp::Reverse(file.size));
        all.extend(found);
    }
    all.truncate(MOST_PICTURES);
    all
}
/// Was es darf, jedes mit einem Buchstaben, das Wichtigste zuerst, und die Namen von allem, was wir nicht kennen:
/// `a` alles, was der Benutzer darf, `t` nur ein Teil für andere, `d` Dateien, `k` Kamera, `m` Mikrofon, `o` Ort, `c` Kontakte, `i` Internet,
/// `n` Geräte im Netzwerk, `g` angeschlossene Geräte
pub fn rights(manifest: &Manifest) -> (String, Vec<String>) {
    if manifest.is_full_trust() {
        return ("a".into(), Vec::new());
    }
    if manifest.applications.is_empty() {
        return ("t".into(), Vec::new());
    }
    let (mut found, mut others) = (String::new(), Vec::new());
    for one in &manifest.capabilities {
        let sign = match &*one.name.to_ascii_lowercase() {
            "documentslibrary" | "pictureslibrary" | "videoslibrary" | "musiclibrary" | "objects3d" | "removablestorage" => 'd',
            "webcam" => 'k',
            "microphone" => 'm',
            "location" => 'o',
            "contacts" | "appointments" | "phonecall" | "useraccountinformation" => 'c',
            "internetclient" | "internetclientserver" => 'i',
            "privatenetworkclientserver" => 'n',
            "bluetooth" | "usb" | "humaninterfacedevice" | "serialcommunication" | "proximity" | "pointofservice" => 'g',
            _ => {
                others.push(one.name.clone());
                continue;
            }
        };
        if !found.contains(sign) {
            found.push(sign);
        }
    }
    ("dkmocing".chars().filter(|sign| found.contains(*sign)).collect(), others)
}
/// Installiert ein Paket oder das passende aus einem Bündel und löst eine ältere Fassung ab. Heraus kommt sein voller Name.
/// `seal`: Es muss noch das sein, das `look_at` gezeigt hat.
pub fn install<S: Store>(store: &mut S, source: &mut dyn Source, seal: Option<[u8; 32]>, system: System) -> Result<String, Refusal> {
    let version = system.version;
    with_package(source, system, |package, source, own| if seal.is_none_or(|seal| seal == own) { put(store, package, source, version) } else { Err(Refusal::Swapped) })
}
fn put<S: Store>(store: &mut S, package: &Package, source: &mut dyn Source, version: Version) -> Result<String, Refusal> {
    let _ = clean(store);
    let others = installed(store)?;
    check(&package.manifest, version, &others)?;
    let full = package.manifest.identity.full();
    let top = names::units(&full);
    let done = lay_out(store, package, source, &top).and_then(|()| {
        let list = programs(&package.manifest);
        if !list.is_empty() {
            let mut file = store.create(&names::join(&top, &names::units(PROGRAMS)))?;
            let done = store.write(&mut file, list.as_bytes());
            store.close(file)?;
            done?;
        }
        let mark = store.create(&marked(&full))?;
        Ok(store.close(mark)?)
    });
    if let Err(fault) = done {
        // Auch die Marke, falls sie schon da ist: Wer einen Fehler hört, soll kein installiertes Paket vorfinden.
        let _ = store.remove(&marked(&full), false);
        let _ = remove_tree(store, &top);
        return Err(fault);
    }
    for old in others.iter().filter(|old| is_same_line(old, &package.manifest)) {
        // Die neue Fassung gilt schon. Klappt es jetzt nicht, holt es `clean` nach.
        let _ = take_away(store, &old.identity.full());
    }
    let _ = align(store);
    Ok(full)
}
/// Was in der Liste `PROGRAMS` steht. Ohne Titel gilt der Name, den das Programm selbst nennt.
fn programs(manifest: &Manifest) -> String {
    let shown = |one: &&crate::Application| one.is_classic && !one.is_hidden && !one.program.is_empty();
    manifest.applications.iter().filter(shown).map(|one| {
        // Der Titel darf auch auf einen Text im Paket zeigen, den hier noch niemand liest.
        let title = if one.title.starts_with("ms-resource:") { "" } else { &*one.title };
        let title: String = title.chars().take(100).map(|c| if c.is_control() { ' ' } else { c }).collect();
        format!("{}\t{}\n", names::text(&one.program), title.trim())
    }).collect()
}
/// Entfernt ein Paket mit diesem vollen Namen.
pub fn remove<S: Store>(store: &mut S, full: &str) -> Result<(), Refusal> {
    let all = installed(store)?;
    let at = all.iter().position(|one| one.identity.full().eq_ignore_ascii_case(full)).ok_or(Refusal::Absent)?;
    let is_enough = |one: &Manifest, without: Option<usize>| one.dependencies.iter().all(|need| {
        all.iter().enumerate().any(|(place, other)| Some(place) != without && is_met_by(need, one.identity.architecture, other))
    });
    if let Some(user) = all.iter().find(|one| is_enough(one, None) && !is_enough(one, Some(at))) {
        return Err(Refusal::NeededBy(user.identity.full()));
    }
    take_away(store, &all[at].identity.full())?;
    let _ = align(store);
    Ok(())
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let text = match self {
            Refusal::Package(fault) => fault.to_string(),
            Refusal::Revoked => "Das Zertifikat des Herausgebers wurde zurückgezogen. Vielleicht wurde es gestohlen.".into(),
            Refusal::Architecture => "Das Paket ist für einen anderen Prozessor gedacht.".into(),
            Refusal::Target => "Das Paket ist für ein anderes oder neueres Windows gedacht.".into(),
            Refusal::Part => "Das ist nur ein Teil eines anderen Pakets.".into(),
            Refusal::Capability(name) => format!("Das Paket verlangt „{name}“. Das kann NyuOS noch nicht einzeln erlauben."),
            Refusal::Present => "Diese Fassung ist schon installiert.".into(),
            Refusal::Newer(version) => format!("Die neuere Fassung {version} ist schon installiert."),
            Refusal::Needs(name) => format!("Zuerst muss „{name}“ installiert sein."),
            Refusal::NeededBy(name) => format!("„{name}“ braucht dieses Paket noch."),
            Refusal::Absent => "Dieses Paket ist nicht installiert.".into(),
            Refusal::Swapped => "Das Paket hat sich geändert, seit du gefragt wurdest. Öffne es noch einmal.".into(),
            Refusal::Disk(112) => "Auf dem Laufwerk ist nicht genug Platz.".into(),
            Refusal::Disk(number) => format!("Das Laufwerk meldet Fehler {number}."),
        };
        f.write_str(&text)
    }
}

#[cfg(test)]
mod tests;
