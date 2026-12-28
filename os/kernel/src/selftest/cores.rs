// SPDX-License-Identifier: GPL-2.0-or-later
//! Alle CPU-Kerne arbeiten gleichzeitig an denselben Dingen.
use super::*;
use crate::{interrupts::{core_count, this_core}, memory::stacks::Stack};
use alloc::vec;

fn here() -> usize {
    let flags: u64;
    unsafe { asm!("pushfq", "pop {}", "cli", out(reg) flags) };
    let core = this_core();
    if flags & 0x200 != 0 {
        unsafe { asm!("sti") };
    }
    core
}
fn everywhere(count: usize, work: impl Fn(usize) + Send + Sync + 'static) {
    let work = Arc::new(work);
    let handles: Vec<_> = (0..count).map(|i| {
        let work = work.clone();
        spawn("Kern", NORMAL, move || work(i)).unwrap()
    }).collect();
    handles.into_iter().for_each(|handle| handle.join());
}

pub fn run() {
    let count = core_count();
    assert!(count > 1, "Nur ein Kern");
    together(count);
    clocks(count);
    locks(count);
    signals();
    fair(count);
    important(count);
    // Beendete Threads räumt womöglich gerade noch ein anderer Kern weg, auch die der Tests davor.
    let before = settled();
    memory(count);
    let after = settled();
    assert!(before.abs_diff(after) <= 64, "Speicher ging verloren: {before} zu {after}");
    println!("Test Kerne: OK");
}

/// So viele Threads wie Kerne laufen wirklich gleichzeitig: Jeder wartet, ohne abzugeben, auf alle anderen.
fn together(count: usize) {
    for _ in 0..20 {
        let there = Arc::new(AtomicU64::new(0));
        everywhere(count, move |_| {
            let end = soon(5000);
            there.fetch_add(1, Relaxed);
            while there.load(Relaxed) < count as u64 {
                assert!(time::now() < end, "Kerne arbeiten nicht gleichzeitig");
                core::hint::spin_loop();
            }
        });
    }
}

/// Die Zeit läuft nie rückwärts, auch nicht von einem Kern zum nächsten.
fn clocks(count: usize) {
    let latest = Arc::new(AtomicU64::new(0));
    let back = Arc::new(AtomicU64::new(0));
    let worst = back.clone();
    everywhere(count, move |_| for _ in 0..20_000 {
        let seen = latest.load(core::sync::atomic::Ordering::SeqCst);
        let now = time::now();
        worst.fetch_max(seen.saturating_sub(now), Relaxed);
        latest.fetch_max(now, core::sync::atomic::Ordering::SeqCst);
    });
    assert!(back.load(Relaxed) < 2000, "Uhren der Kerne gehen verschieden: {} ns", back.load(Relaxed));
}

fn locks(count: usize) {
    static SPIN: SpinLock<u64> = SpinLock::new(0);
    let shared = Arc::new(Mutex::new((0u64, 0u64)));
    let result = shared.clone();
    everywhere(2 * count, move |_| for i in 0..3000 {
        *SPIN.lock() += 1;
        let mut both = shared.lock();
        both.0 += 1;
        if i % 500 == 0 {
            sleep_until(time::now() + MILLISECOND / 4);
        }
        both.1 += 1;
        assert!(both.0 == both.1, "Zwei in derselben Sperre");
    });
    let expected = 6000 * count as u64;
    assert!(*SPIN.lock() == expected && result.lock().0 == expected, "Sperre hält nicht dicht");
}

/// Wecken über Kerne hinweg: Kein Signal geht verloren, auch wenn die Frist im selben Augenblick abläuft.
fn signals() {
    let pairs: Vec<_> = (0..4).map(|pair| {
        let (ping, pong) = (Arc::new(Event::new(false)), Arc::new(Event::new(false)));
        let (theirs, ours) = (ping.clone(), pong.clone());
        let partner = spawn("Partner", NORMAL, move || for _ in 0..2000 {
            assert!(theirs.wait(soon(10_000)), "Signal ging verloren");
            ours.signal();
        }).unwrap();
        spawn("Partner", NORMAL, move || {
            for i in 0..2000 {
                if i % 100 == pair {
                    sleep_until(time::now() + MILLISECOND / 10);
                }
                ping.signal();
                assert!(pong.wait(soon(10_000)), "Signal ging verloren");
            }
            partner.join();
        }).unwrap()
    }).collect();
    pairs.into_iter().for_each(|pair| pair.join());

    let count = Arc::new(AtomicU64::new(0));
    let places = Arc::new(Event::semaphore(0, 100_000));
    let (seen, inside) = (count.clone(), places.clone());
    let waiting = spawn("Zähler", NORMAL, move || everywhere(6, move |_| {
        while inside.wait(time::now() + 300 * MILLISECOND) {
            seen.fetch_add(1, Relaxed);
        }
    })).unwrap();
    everywhere(3, move |_| for _ in 0..1000 {
        places.release(1);
    });
    waiting.join();
    assert!(count.load(Relaxed) == 3000, "Semaphore zählt falsch: {}", count.load(Relaxed));
}

/// Mehr rechnende Threads als Kerne: Alle kommen etwa gleich viel dran und nutzen jeden Kern.
fn fair(count: usize) {
    let threads = 2 * count + 1;
    let work: Arc<Vec<AtomicU64>> = Arc::new((0..threads).map(|_| AtomicU64::new(0)).collect());
    let cores = Arc::new(AtomicU64::new(0));
    let (mine, used) = (work.clone(), cores.clone());
    let end = soon(1000);
    everywhere(threads, move |i| {
        let mut last = time::now();
        while last < end {
            let now = time::now();
            // Große Lücken: Da war ein anderer dran.
            mine[i].fetch_add((now - last).min(MILLISECOND / 10), Relaxed);
            last = now;
            used.fetch_or(1 << here(), Relaxed);
        }
    });
    assert!(cores.load(Relaxed).count_ones() as usize == count, "Kerne bleiben ungenutzt: {:b}", cores.load(Relaxed));
    let work: Vec<u64> = work.iter().map(|one| one.load(Relaxed) / 1000).collect();
    let (least, most) = (work.iter().min().unwrap(), work.iter().max().unwrap());
    assert!(least * 3 > *most, "CPU ungerecht verteilt: {work:?}");
}

/// Solange unwichtige Threads laufen, wartet nie ein wichtigerer: Er verdrängt sie auf irgendeinem Kern.
fn important(count: usize) {
    let end = soon(400);
    let busy: Vec<_> = (0..count).map(|_| spawn("Arbeit", NORMAL, move || busy_until(end)).unwrap()).collect();
    let late = Arc::new(AtomicU64::new(0));
    let worst = late.clone();
    spawn("Audio", REALTIME, move || for _ in 0..20 {
        let deadline = soon(5);
        sleep_until(deadline);
        worst.fetch_add(time::now() - deadline, Relaxed);
    }).unwrap().join();
    assert!(time::now() < end, "Echtzeit wurde von normaler Arbeit aufgehalten");
    println!("Echtzeit mit {count} Kernen: im Mittel {} us zu spät", late.load(Relaxed) / 20_000);
    busy.into_iter().for_each(|one| one.join());
}

/// Ein Stück Speicher erscheint auf einem Kern, wird auf allen benutzt und verschwindet wieder. Merkt sich ein Kern die alte
/// Stelle, schreibt er in Speicher, der längst jemand anderem gehört, und das fällt den Prüfern auf.
fn memory(count: usize) {
    let end = soon(3000);
    everywhere(2 * count, move |i| {
        let mut random = Random(0x9e37_79b9_7f4a_7c15 ^ (i as u64 + 1));
        while time::now() < end {
            match i % 4 {
                0 => {
                    // Der Stapel jedes Threads wird auf dem einen Kern angelegt, auf dem anderen benutzt und abgeräumt.
                    let handles: Vec<_> = (0..8).map(|n| spawn("Kurz", NORMAL, move || {
                        let block = black_box([n as u64; 600]);
                        sleep_until(time::now() + MILLISECOND / 10 * n as u64);
                        assert!(black_box(block).iter().all(|&word| word == n as u64), "Stapel überschrieben");
                    }).unwrap()).collect();
                    handles.into_iter().for_each(|handle| handle.join());
                }
                1 => {
                    let stack = Stack::new(false).unwrap();
                    let place = stack.top() - 8 * PAGE;
                    let value = random.0;
                    unsafe { (place as *mut [u64; 512]).write([value; 512]) };
                    let ok = Arc::new(AtomicU64::new(0));
                    let handles: Vec<_> = (0..3).map(|_| {
                        let ok = ok.clone();
                        spawn("Leser", NORMAL, move || {
                            let words = unsafe { &*(place as *const [u64; 512]) };
                            ok.fetch_add(words.iter().all(|&word| word == value).into(), Relaxed);
                        }).unwrap()
                    }).collect();
                    handles.into_iter().for_each(|handle| handle.join());
                    assert!(ok.load(Relaxed) == 3, "Ein Kern sieht alten Speicher");
                    random.below(10);
                }
                _ => {
                    let mut pages = Vec::with_capacity(16);
                    for _ in 0..16 {
                        let Some(page) = frames::allocate(0) else { break };
                        let words = unsafe { &mut *(pointer(page) as *mut [u64; 512]) };
                        assert!(words.iter().all(|&word| word == 0), "Speicher war nicht geleert");
                        words.fill(page);
                        pages.push(page);
                    }
                    let list = vec![random.0; 1 + random.below(3000)];
                    if random.below(4) == 0 {
                        sleep_until(time::now() + MILLISECOND / 5);
                    }
                    assert!(list.iter().all(|&word| word == list[0]), "Heap überschrieben");
                    for page in pages {
                        let words = unsafe { &*(pointer(page) as *const [u64; 512]) };
                        assert!(words.iter().all(|&word| word == page), "Fremder Zugriff auf Speicher");
                        unsafe { frames::free(page, 0) };
                    }
                }
            }
        }
    });
}
