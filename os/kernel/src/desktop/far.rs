// SPDX-License-Identifier: GPL-2.0-or-later
//! Chinesische, koreanische und bunte Zeichen für alles, was der Schreibtisch selbst zeichnet. Gelesen werden sie in einem eigenen Thread,
//! denn wer zeichnet, darf nicht auf die Platte warten. Bis dahin bleibt die Stelle leer, das dauert nur einen Augenblick.
use super::*;
use crate::fat;
use alloc::collections::BTreeSet;
use grafik::far::{self, Far, Known, Library, Supply, FILES};

static KNOWN: Mutex<Known> = Mutex::new(Known::new());
static WANTED: Mutex<BTreeSet<char>> = Mutex::new(BTreeSet::new());
static WAITS: Event = Event::new(false);

pub fn start() {
    static SUPPLY: Supply = get;
    if scheduler::spawn("Schriftzeichen", scheduler::NORMAL, run).is_some() {
        far::supply(&SUPPLY);
    }
}
fn get(c: char) -> Far {
    if let Some(known) = KNOWN.lock().get(c) {
        return known;
    }
    WANTED.lock().insert(c);
    WAITS.signal();
    Far::Later
}
fn run() {
    let mut library = Library::new();
    loop {
        WAITS.wait(scheduler::FOREVER);
        loop {
            let wanted = core::mem::take(&mut *WANTED.lock());
            if wanted.is_empty() {
                break;
            }
            for c in wanted {
                let found = library.load(c, &mut read);
                KNOWN.lock().put(c, found);
            }
            far::arrived();
            with(|desktop| {
                core::iter::once(&mut desktop.console).chain(&mut desktop.consoles).flat_map(|console| &mut console.terminals).for_each(|terminal| terminal.redraw());
                let all = desktop.bounds;
                desktop.damage(all);
            });
        }
    }
}
fn read(number: usize, start: u64, length: usize) -> Option<Vec<u8>> {
    let path: Vec<u16> = alloc::format!(r"C:\Windows\Fonts\{}", FILES[number]).encode_utf16().collect();
    let file = fat::open(&path).ok()?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length).ok()?;
    file.read(start, length as u64, |part| {
        bytes.extend_from_slice(part);
        Ok(())
    }).ok()?;
    (bytes.len() == length).then_some(bytes)
}

/// Erst leer, dann das richtige Zeichen, in der Konsole und überall sonst
#[cfg(feature = "selftest")]
pub fn test() {
    // Ohne die Schriften auf der Platte gibt es nichts zu laden.
    if FILES.iter().any(|name| fat::open(&alloc::format!(r"C:\Windows\Fonts\{name}").encode_utf16().collect::<Vec<_>>()).is_err()) {
        return;
    }
    const TEXT: [char; 4] = ['龜', '뷁', '🦖', '𠮷'];
    let start = time::now();
    for c in TEXT {
        while matches!(get(c), Far::Later) {
            assert!(time::now() < start + 20 * SECOND, "{c} kommt nicht");
            scheduler::sleep_until(time::now() + SECOND / 100);
        }
    }
    let kinds = TEXT.map(|c| match get(c) { Far::Outline(_) => 'U', Far::Image(_) => 'B', _ => '-' });
    assert!(kinds == ['U', 'U', 'B', 'U'], "{kinds:?}");
    let mut cache = TextCache::new();
    assert!(cache.glyph(&grafik::NORMAL, 20, false, '🦖').image.is_some() && !cache.glyph(&grafik::CONSOLE, 20, false, '뷁').mask.cover.is_empty());
    crate::println!("Schriftzeichen in {} ms", (time::now() - start) * 1000 / SECOND);
}
