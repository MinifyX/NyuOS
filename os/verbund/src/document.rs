// SPDX-License-Identifier: GPL-2.0-or-later
//! Offene Ordner und Ströme einer Verbunddatei. Wer mit einer Transaktion öffnet, arbeitet auf einer eigenen Kopie, und „Fertig“ gibt sie
//! an den Ordner darüber weiter. Ganz oben ist das die Datei.
use crate::{disk::{Disk, Size, Source}, tree::{Folder, Item, Name, Stream, DEEPEST}, Fault, Result};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};

/// Nummer von etwas Offenem. Keine kommt zweimal vor.
pub type Handle = u32;
pub const ROOT: Handle = 0;
/// Ab so vielen neuen Bytes wandern Ströme schon vor dem „Fertig“ in die Datei, in Sektoren, die der gültige Stand nicht braucht.
const MOST_HELD: usize = 32 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Folder,
    Stream,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Access {
    pub read: bool,
    pub write: bool,
}
/// Wie die ganze Datei geöffnet wird
#[derive(Clone, Copy)]
pub struct Setup {
    pub access: Access,
    pub transacted: bool,
    /// Uhrzeit als FILETIME
    pub now: fn() -> u64,
}
/// Was über einen Eintrag zu sagen ist
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct State {
    pub kind: Kind,
    pub size: u64,
    pub class: [u8; 16],
    pub bits: u32,
    pub created: u64,
    pub changed: u64,
}

struct Open {
    parent: Handle,
    name: Name,
    kind: Kind,
    access: Access,
    transacted: bool,
    /// Die eigene Kopie, bei allem mit einer Transaktion und ganz oben
    own: Option<Arc<Folder>>,
    /// Beim Schließen oder „Fertig“ bekommt der Ordner dann eine neue Zeit.
    changed: bool,
}
type Opens = BTreeMap<Handle, Open>;

pub struct Document {
    /// Woraus gelesen wird
    disk: Disk,
    /// Wohin geschrieben wird, wenn auch andere schreiben dürfen. `disk` ist dann eine Kopie von vorher.
    shared: Option<Arc<dyn Source>>,
    saved: Arc<Folder>,
    /// Steht `saved` schon in der Datei?
    written: bool,
    opens: Opens,
    last: Handle,
    now: fn() -> u64,
    held: usize,
    /// Stehen schon Ströme in der Datei, die noch niemand mit „Fertig“ bestätigt hat?
    early: bool,
}
/// Der nächste Ordner darüber mit einer eigenen Kopie, und der Weg von dort
fn way(opens: &Opens, handle: Handle) -> Result<(Handle, Vec<Name>)> {
    let (mut at, mut names) = (handle, Vec::new());
    loop {
        let open = opens.get(&at).ok_or(Fault::GONE)?;
        if open.own.is_some() {
            names.reverse();
            return Ok((at, names));
        }
        names.push(open.name.clone());
        at = open.parent;
    }
}
fn folder_mut(opens: &mut Opens, handle: Handle) -> Result<&mut Folder> {
    let (from, names) = way(opens, handle)?;
    let mut folder = Arc::make_mut(opens.get_mut(&from).and_then(|open| open.own.as_mut()).ok_or(Fault::GONE)?);
    for name in &names {
        let Some(Item::Folder(inner)) = folder.all.get_mut(name) else { return Err(Fault::GONE) };
        folder = Arc::make_mut(inner);
    }
    Ok(folder)
}
fn stream_mut(opens: &mut Opens, handle: Handle) -> Result<&mut Stream> {
    let open = opens.get(&handle).ok_or(Fault::GONE)?;
    let (parent, name) = (open.parent, open.name.clone());
    match folder_mut(opens, parent)?.all.get_mut(&name) {
        Some(Item::Stream(stream)) => Ok(Arc::make_mut(stream)),
        _ => Err(Fault::GONE),
    }
}

impl Document {
    fn start(disk: Disk, tree: Arc<Folder>, setup: Setup, written: bool) -> Document {
        let root = Open { parent: ROOT, name: Name::found(&[]), kind: Kind::Folder, access: setup.access, transacted: setup.transacted, own: Some(tree.clone()), changed: false };
        Document { disk, shared: None, saved: tree, written, opens: BTreeMap::from([(ROOT, root)]), last: ROOT, now: setup.now, held: 0, early: false }
    }
    /// Eine neue. Geschrieben wird erst mit `commit`, bis dahin bleibt, was vorher in der Datei stand.
    pub fn create(source: Arc<dyn Source>, size: Size, setup: Setup) -> Document {
        let now = (setup.now)();
        Document::start(Disk::new(source, size), Arc::new(Folder { created: now, changed: now, ..Default::default() }), setup, false)
    }
    pub fn open(source: Arc<dyn Source>, setup: Setup) -> Result<Document> {
        let (disk, tree) = Disk::open(source)?;
        Ok(Document::start(disk, tree, setup, true))
    }
    /// Auch andere dürfen gleichzeitig in `target` schreiben. Gelesen wird aus der Kopie, mit der dieses Dokument geöffnet ist.
    pub fn share(&mut self, target: Arc<dyn Source>) {
        self.shared = Some(target);
    }
    pub fn size(&self) -> Size {
        self.disk.size()
    }

    fn folder(&self, handle: Handle) -> Result<&Folder> {
        let (from, names) = way(&self.opens, handle)?;
        let mut folder = self.opens.get(&from).and_then(|open| open.own.as_deref()).ok_or(Fault::GONE)?;
        for name in &names {
            let Some(Item::Folder(inner)) = folder.all.get(name) else { return Err(Fault::GONE) };
            folder = inner;
        }
        Ok(folder)
    }
    fn stream(&self, handle: Handle) -> Result<&Stream> {
        let open = self.opens.get(&handle).ok_or(Fault::GONE)?;
        match self.folder(open.parent)?.all.get(&open.name) {
            Some(Item::Stream(stream)) => Ok(stream),
            _ => Err(Fault::GONE),
        }
    }
    pub fn is_there(&self, handle: Handle) -> bool {
        self.opens.contains_key(&handle)
    }
    fn may_write(&self, handle: Handle) -> Result<()> {
        // In einer Transaktion darf jeder alles ändern, nur „Fertig“ geht ohne das Recht dazu nicht.
        let open = self.opens.get(&handle).ok_or(Fault::GONE)?;
        if open.access.write || open.transacted { Ok(()) } else { Err(Fault::DENIED) }
    }
    /// Ist dieser Eintrag gerade offen?
    pub fn is_open(&self, folder: Handle, name: &Name) -> bool {
        self.opens.range(1..).any(|(_, open)| open.parent == folder && open.name == *name)
    }
    /// Liegt `inner` irgendwo in `outer`, oder ist es dasselbe?
    pub fn is_inside(&self, inner: Handle, outer: Handle) -> bool {
        let mut at = inner;
        while at != outer && at != ROOT {
            let Some(open) = self.opens.get(&at) else { return false };
            at = open.parent;
        }
        at == outer
    }
    fn depth(&self, handle: Handle) -> usize {
        let (mut at, mut depth) = (handle, 0);
        while let Some(open) = self.opens.get(&at).filter(|_| at != ROOT) {
            (at, depth) = (open.parent, depth + 1);
        }
        depth
    }
    fn touch(&mut self, handle: Handle) -> Result<&mut Folder> {
        self.opens.get_mut(&handle).ok_or(Fault::GONE)?.changed = true;
        folder_mut(&mut self.opens, handle)
    }
    fn stamp(&mut self, handle: Handle) -> Result<()> {
        if self.opens.get_mut(&handle).is_some_and(|open| core::mem::take(&mut open.changed)) {
            let now = (self.now)();
            folder_mut(&mut self.opens, handle)?.changed = now;
        }
        Ok(())
    }

    /// Welche Art hat ein Eintrag?
    pub fn kind(&self, folder: Handle, name: &Name) -> Result<Option<Kind>> {
        Ok(self.folder(folder)?.all.get(name).and_then(|item| match item {
            Item::Folder(_) => Some(Kind::Folder),
            Item::Stream(_) => Some(Kind::Stream),
            Item::Unknown => None,
        }))
    }
    fn enter(&mut self, folder: Handle, name: Name, kind: Kind, access: Access, transacted: bool) -> Result<Handle> {
        let own = match self.folder(folder)?.all.get(&name) {
            Some(Item::Folder(inner)) if transacted => Some(inner.clone()),
            _ => None,
        };
        self.last = self.last.checked_add(1).ok_or(Fault::NO_MEMORY)?;
        self.opens.insert(self.last, Open { parent: folder, name, kind, access, transacted, own, changed: false });
        Ok(self.last)
    }
    pub fn open_child(&mut self, folder: Handle, name: &Name, kind: Kind, access: Access, transacted: bool) -> Result<Handle> {
        if self.is_open(folder, name) {
            return Err(Fault::DENIED);
        }
        match self.folder(folder)?.all.get(name) {
            Some(Item::Stream(_)) if kind == Kind::Stream => {}
            Some(Item::Folder(_)) if kind == Kind::Folder => {}
            _ => return Err(Fault::MISSING),
        }
        self.enter(folder, name.clone(), kind, access, transacted)
    }
    /// Einen Ordner nur zum Lesen, auch wenn er schon offen ist. Zu sehen ist, was der Ordner darüber von ihm weiß.
    pub fn look(&mut self, folder: Handle, name: &Name) -> Result<Handle> {
        match self.kind(folder, name)? {
            Some(Kind::Folder) => self.enter(folder, name.clone(), Kind::Folder, Access { read: true, write: false }, false),
            _ => Err(Fault::MISSING),
        }
    }
    /// Was schon so heißt, verschwindet dabei. Ob das sein darf, entscheidet der Aufrufer.
    pub fn create_child(&mut self, folder: Handle, name: Name, kind: Kind, access: Access, transacted: bool) -> Result<Handle> {
        self.may_write(folder)?;
        if self.depth(folder) + 2 >= DEEPEST {
            return Err(Fault::FULL);
        }
        if self.kind(folder, &name)?.is_some() {
            self.destroy(folder, &name)?;
        }
        let now = (self.now)();
        let new = match kind {
            Kind::Folder => Item::Folder(Arc::new(Folder { created: now, changed: now, ..Default::default() })),
            Kind::Stream => Item::Stream(Default::default()),
        };
        self.touch(folder)?.all.insert(name.clone(), new);
        self.enter(folder, name, kind, access, transacted)
    }
    /// Schließt etwas samt allem, was darin offen ist.
    pub fn close(&mut self, handle: Handle) {
        self.close_inside(handle);
        if self.opens.get(&handle).is_some_and(|open| open.own.is_none()) {
            let _ = self.stamp(handle);
        }
        self.opens.remove(&handle);
    }
    fn close_inside(&mut self, handle: Handle) {
        let inside: Vec<Handle> = self.opens.range(1..).filter(|(_, open)| open.parent == handle).map(|(&inner, _)| inner).collect();
        inside.into_iter().for_each(|inner| self.close(inner));
    }
    pub fn destroy(&mut self, folder: Handle, name: &Name) -> Result<()> {
        self.may_write(folder)?;
        if self.kind(folder, name)?.is_none() {
            return Err(Fault::MISSING);
        }
        let open: Vec<Handle> = self.opens.range(1..).filter(|(_, open)| open.parent == folder && open.name == *name).map(|(&handle, _)| handle).collect();
        open.into_iter().for_each(|handle| self.close(handle));
        self.touch(folder)?.all.remove(name);
        Ok(())
    }
    pub fn rename(&mut self, folder: Handle, old: &Name, new: Name) -> Result<()> {
        self.may_write(folder)?;
        if self.kind(folder, &new)?.is_some() {
            return Err(Fault::DENIED);
        }
        if self.kind(folder, old)?.is_none() {
            return Err(Fault::MISSING);
        }
        if self.is_open(folder, old) {
            return Err(Fault::DENIED);
        }
        let inside = self.touch(folder)?;
        if let Some(item) = inside.all.remove(old) {
            inside.all.insert(new, item);
        }
        Ok(())
    }

    pub fn state(&self, handle: Handle) -> Result<State> {
        Ok(match self.opens.get(&handle).ok_or(Fault::GONE)?.kind {
            Kind::Folder => about_folder(self.folder(handle)?),
            Kind::Stream => about_stream(self.stream(handle)?),
        })
    }
    pub fn name(&self, handle: Handle) -> Result<Name> {
        Ok(self.opens.get(&handle).ok_or(Fault::GONE)?.name.clone())
    }
    /// Ordner darüber und eigener Name, ganz oben nichts
    pub fn above(&self, handle: Handle) -> Result<Option<(Handle, Name)>> {
        let open = self.opens.get(&handle).ok_or(Fault::GONE)?;
        Ok((handle != ROOT).then(|| (open.parent, open.name.clone())))
    }
    /// Der erste Eintrag hinter `after`
    pub fn next(&self, folder: Handle, after: Option<&Name>) -> Result<Option<(Name, State)>> {
        use core::ops::Bound::{Excluded, Unbounded};
        let next = self.folder(folder)?.all.range((after.map_or(Unbounded, Excluded), Unbounded)).next();
        next.map(|(name, item)| Ok((name.clone(), match item {
            Item::Folder(inner) => about_folder(inner),
            Item::Stream(stream) => about_stream(stream),
            Item::Unknown => return Err(Fault::CORRUPT),
        }))).transpose()
    }
    /// Liest einen Strom, ohne ihn zu öffnen.
    pub fn peek(&self, folder: Handle, name: &Name, at: u64, target: &mut [u8]) -> Result<usize> {
        match self.folder(folder)?.all.get(name) {
            Some(Item::Stream(stream)) => stream.read(&self.disk, at, target),
            _ => Err(Fault::MISSING),
        }
    }
    pub fn read(&self, handle: Handle, at: u64, target: &mut [u8]) -> Result<usize> {
        let stream = self.stream(handle)?;
        if !self.opens.get(&handle).ok_or(Fault::GONE)?.access.read {
            return Err(Fault::DENIED);
        }
        stream.read(&self.disk, at, target)
    }
    pub fn write(&mut self, handle: Handle, at: u64, data: &[u8]) -> Result<()> {
        self.may_write(handle)?;
        self.most(at.checked_add(data.len() as u64).ok_or(Fault::FULL)?)?;
        let stream = stream_mut(&mut self.opens, handle)?;
        stream.write(&self.disk, at, data)?;
        self.held += data.len();
        // Gehört die Datei auch anderen oder steht noch das Alte darin, muss es bis zum Ende im Speicher warten.
        if self.held > MOST_HELD && self.shared.is_none() && self.written {
            self.held = 0;
            if stream.size > MOST_HELD as u64 / 8 {
                self.early = true;
                self.disk.settle(stream, None)?;
            }
        }
        Ok(())
    }
    pub fn resize(&mut self, handle: Handle, size: u64) -> Result<()> {
        self.may_write(handle)?;
        self.most(size)?;
        stream_mut(&mut self.opens, handle)?.resize(&self.disk, size)
    }
    /// Mit kleinen Sektoren endet das Format bei 2 GiB.
    fn most(&self, size: u64) -> Result<()> {
        if self.disk.size() == Size::Small && size > 0x7fff_ffff { Err(Fault::TOO_LARGE) } else { Ok(()) }
    }

    pub fn set_class(&mut self, handle: Handle, class: [u8; 16]) -> Result<()> {
        self.may_write(handle)?;
        self.touch(handle)?.class = class;
        Ok(())
    }
    pub fn set_bits(&mut self, handle: Handle, bits: u32, mask: u32) -> Result<()> {
        self.may_write(handle)?;
        let folder = self.touch(handle)?;
        folder.bits = folder.bits & !mask | bits & mask;
        Ok(())
    }
    /// Angelegt und geändert, für einen Ordner darin oder für sich selbst. Ströme haben keine Zeiten.
    pub fn set_times(&mut self, folder: Handle, name: Option<&Name>, created: Option<u64>, changed: Option<u64>) -> Result<()> {
        self.may_write(folder)?;
        if name.is_some_and(|name| self.is_open(folder, name)) {
            return Err(Fault::DENIED);
        }
        let mut target = folder_mut(&mut self.opens, folder)?;
        if let Some(name) = name {
            target = match target.all.get_mut(name) {
                Some(Item::Folder(inner)) => Arc::make_mut(inner),
                _ => return Err(Fault::MISSING),
            };
        }
        target.created = created.unwrap_or(target.created);
        target.changed = changed.unwrap_or(target.changed);
        Ok(())
    }

    /// Gibt eine Transaktion weiter. Ohne eine ist nur ganz oben etwas zu tun. Mit `only_current` geht es nur, wenn niemand sonst inzwischen
    /// geschrieben hat.
    pub fn commit(&mut self, handle: Handle, only_current: bool) -> Result<()> {
        if !self.opens.get(&handle).ok_or(Fault::GONE)?.access.write {
            return Err(Fault::DENIED);
        }
        self.stamp(handle)?;
        if handle == ROOT {
            return self.save(only_current);
        }
        let open = &self.opens[&handle];
        let (parent, name) = (open.parent, open.name.clone());
        let Some(tree) = open.own.clone() else { return Ok(()) };
        folder_mut(&mut self.opens, parent)?.all.insert(name, Item::Folder(tree));
        Ok(())
    }
    fn save(&mut self, only_current: bool) -> Result<()> {
        let Some(mut tree) = self.opens.get_mut(&ROOT).and_then(|root| root.own.clone()) else { return Err(Fault::GONE) };
        if let Some(shared) = self.shared.clone() {
            shared.lock(true)?;
            let done = self.save_shared(&shared, tree.clone(), only_current);
            let _ = shared.lock(false);
            done?;
        } else {
            if self.written && Arc::ptr_eq(&tree, &self.saved) {
                return Ok(());
            }
            let others: Vec<_> = self.opens.range(1..).filter_map(|(_, open)| open.own.clone()).collect();
            // Sonst kopiert er alles, was er ändert.
            if let Some(root) = self.opens.get_mut(&ROOT) {
                root.own = Some(self.saved.clone());
            }
            let done = self.disk.commit(&mut tree, &others);
            if let Some(root) = self.opens.get_mut(&ROOT) {
                root.own = Some(tree.clone());
            }
            done?;
            (self.held, self.early) = (0, false);
        }
        self.saved = tree;
        self.written = true;
        Ok(())
    }
    /// Schreibt alles neu in die Datei, wie sie jetzt ist. Der letzte gewinnt.
    fn save_shared(&mut self, shared: &Arc<dyn Source>, mut tree: Arc<Folder>, only_current: bool) -> Result<()> {
        let mut target = if shared.size()? == 0 { Disk::new(shared.clone(), self.disk.size()) } else { Disk::open(shared.clone())?.0 };
        if only_current && target.signature != self.disk.signature {
            return Err(Fault::NOT_CURRENT);
        }
        target.settle_all(&mut tree, Some(&self.disk))?;
        target.commit(&mut tree, &[])?;
        self.disk.signature = target.signature;
        Ok(())
    }
    /// Nimmt alles seit dem letzten „Fertig“ zurück. Was darin offen war, ist danach zu.
    pub fn revert(&mut self, handle: Handle) -> Result<()> {
        let open = self.opens.get(&handle).ok_or(Fault::GONE)?;
        if !open.transacted {
            return Ok(());
        }
        let old = if handle == ROOT { self.saved.clone() } else {
            match self.folder(open.parent)?.all.get(&open.name) {
                Some(Item::Folder(old)) => old.clone(),
                _ => return Err(Fault::GONE),
            }
        };
        self.close_inside(handle);
        if let Some(open) = self.opens.get_mut(&handle) {
            open.own = Some(old);
        }
        Ok(())
    }
    /// Der gültige Stand steht danach in einer anderen Datei, und dort geht es weiter.
    pub fn switch(&mut self, to: Arc<dyn Source>) -> Result<()> {
        self.disk.switch(to)?;
        self.shared = None;
        Ok(())
    }
    /// Beim Schließen. Ohne Transaktion wird gespeichert, sonst verfällt, was nicht fertig ist.
    pub fn finish(&mut self) -> Result<()> {
        let root = &self.opens[&ROOT];
        let done = if root.access.write && !root.transacted { self.save(false) } else { Ok(()) };
        if self.early {
            self.disk.trim();
        }
        done
    }
}
fn about_folder(folder: &Folder) -> State {
    State { kind: Kind::Folder, size: 0, class: folder.class, bits: folder.bits, created: folder.created, changed: folder.changed }
}
fn about_stream(stream: &Stream) -> State {
    State { kind: Kind::Stream, size: stream.size, class: [0; 16], bits: 0, created: 0, changed: 0 }
}
