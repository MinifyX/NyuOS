// SPDX-License-Identifier: GPL-2.0-or-later
//! Prüft den 3D-Teil des Treibers: zeichnen, zurückholen und mit derselben Rechnung auf dem Prozessor vergleichen.
use super::{three::*, virgl::*, *};
use crate::{println, scheduler::NORMAL};

/// Mischt zwei Flächen wie `grafik::mix`, der Anteil steht in der Deckkraft der zweiten. `CONST[0].x` kommt zu Blau dazu.
const MIX: &str = "FRAG
DCL IN[0], GENERIC[0], PERSPECTIVE
DCL OUT[0], COLOR
DCL SAMP[0]
DCL SAMP[1]
DCL SVIEW[0], 2D, FLOAT
DCL SVIEW[1], 2D, FLOAT
DCL CONST[0]
DCL TEMP[0..4]
IMM[0] FLT32 { 255.0, 0.5, 0.00392156862745098, 1.0 }
IMM[1] UINT32 { 255, 127, 0, 0 }
IMM[2] INT32 { -1, 0, 0, 0 }
  0: F2I TEMP[0].xy, IN[0].xyyy
  1: MOV TEMP[0].zw, IMM[1].zzzz
  2: TXF TEMP[1], TEMP[0], SAMP[0], 2D
  3: TXF TEMP[2], TEMP[0], SAMP[1], 2D
  4: MAD TEMP[1], TEMP[1], IMM[0].xxxx, IMM[0].yyyy
  5: MAD TEMP[2], TEMP[2], IMM[0].xxxx, IMM[0].yyyy
  6: F2U TEMP[1], TEMP[1]
  7: F2U TEMP[2], TEMP[2]
  8: UMAD TEMP[3], TEMP[2].wwww, IMM[2].xxxx, IMM[1].xxxx
  9: UMAD TEMP[3], TEMP[1], TEMP[3], IMM[1].yyyy
 10: UMAD TEMP[3], TEMP[2], TEMP[2].wwww, TEMP[3]
 11: UDIV TEMP[3], TEMP[3], IMM[1].xxxx
 12: UADD TEMP[3].z, TEMP[3].zzzz, CONST[0].xxxx
 13: U2F TEMP[3], TEMP[3]
 14: MUL TEMP[3], TEMP[3], IMM[0].zzzz
 15: MOV TEMP[3].w, IMM[0].wwww
 16: MOV OUT[0], TEMP[3]
 17: END
";
const WIDE: i32 = 300;
const HIGH: i32 = 200;

fn color(x: i32, y: i32, seed: u32) -> u32 {
    let mixed = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ seed;
    mixed ^ mixed >> 13
}
/// Alles für ein Bild. Nummern der Objekte ab `first`
fn scene(stream: &mut Stream, first: u32, (target, turned): (&Image, bool), from: [&Image; 2], more: u32) {
    stream.flat_state(first);
    let id = first + Stream::STATE;
    stream.surface(id, target.id(), CLEAR);
    from.iter().enumerate().for_each(|(at, image)| stream.view(id + 1 + at as u32, image.id(), CLEAR));
    stream.shader(id + 3, Stage::Vertex, CORNERS);
    stream.shader(id + 4, Stage::Fragment, MIX);
    stream.use_shader(id + 3, Stage::Vertex);
    stream.use_shader(id + 4, Stage::Fragment);
    stream.target(id, WIDE, HIGH, turned);
    stream.read_from(first + 4, &[id + 1, id + 2]);
    stream.constants(Stage::Fragment, &[more, 0, 0, 0]);
}

pub fn run() {
    let gpu = active().expect("Karte fehlt");
    if !gpu.is_3d() {
        // Ohne 3D lehnt der Treiber es ab, ohne die Karte zu fragen.
        assert!(gpu.context("Test").err() == Some(Status::NOT_SUPPORTED) && gpu.skills().is_empty());
        println!("Test 3D: diese Karte kann keins");
        return;
    }
    let skills = gpu.skills();
    let limits = gpu.limits(&skills).expect("Beschreibung für virgl fehlt");
    println!("Karte: {skills:?} {limits:?}");
    assert!(limits.language >= 130 && limits.reads && limits.paints);
    // Unsinn in der Liste der Fähigkeiten führt zu nichts.
    for size in [0, 8, u32::MAX] {
        assert!(gpu.limits(&[Skill { kind: Skill::VIRGL_2, version: 1, size }]).is_none());
    }
    let all = Rect::new(0, 0, WIDE, HIGH);
    let pages = frames::free_pages();
    let context = gpu.context("Test").unwrap();
    let sheet = |seed: u32| {
        let mut image = gpu.sheet(&context, WIDE, HIGH, false).unwrap();
        image.fill(&all, |y, first, row| row.iter_mut().zip(first..).for_each(|(pixel, x)| *pixel = color(x, y, seed)));
        gpu.upload(&context, &image, &all).unwrap();
        image
    };
    let (under, over) = (sheet(1), sheet(2));
    // Erst in ein Bild, wie es auch am Bildschirm hängt, dann in eine eigene Fläche
    let shown = gpu.prepare(WIDE, HIGH).unwrap();
    gpu.join(&context, &shown).unwrap();
    let draw = |mut target: Image, turned: bool, first: u32| {
        // Erst alles, dann nur ein Teil mit anderem Blau
        let part = Rect::new(10, 20, 33, 150);
        let mut stream = Stream::default();
        scene(&mut stream, first, (&target, turned), [&under, &over], 0);
        stream.scissor(&all);
        stream.draw();
        stream.constants(Stage::Fragment, &[1, 0, 0, 0]);
        stream.scissor(&part);
        stream.draw();
        let fence = gpu.submit(&context, &stream).unwrap();
        gpu.wait_for(fence).unwrap();
        assert!(gpu.has_passed(fence));
        target.fill(&all, |_, _, row| row.fill(0x123456));
        gpu.fetch(&context, &target, &all).unwrap();
        let mut wrong = 0;
        for y in 0..HIGH {
            for (x, &found) in (0..).zip(target.line(y)) {
                let over = color(x, y, 2);
                let mixed = grafik::mix(color(x, y, 1) & 0xff_ffff, over & 0xff_ffff, over >> 24);
                // Über 255 geht es nicht hinaus.
                let wanted = if part.contains(x, y) && mixed & 255 != 255 { mixed + 1 } else { mixed };
                if found & 0xff_ffff != wanted {
                    if wrong < 5 {
                        println!("{x}, {y}: {found:08x} statt {wanted:06x}");
                    }
                    wrong += 1;
                }
            }
        }
        assert!(wrong == 0, "{wrong} Punkte falsch, gedreht: {turned}");
        target
    };
    let shown = draw(shown, true, 1);
    let target = draw(gpu.sheet(&context, WIDE, HIGH, true).unwrap(), false, 100);
    // Auch der Prozessor malt in beide, und zwar nur ein Stück. Der Rest bleibt, wie ihn die Karte gezeichnet hat.
    let load = |mut target: Image| {
        let part = Rect::new(40, 4, 130, 24);
        gpu.fetch(&context, &target, &all).unwrap();
        let before: Vec<u32> = (0..HIGH).flat_map(|y| target.line(y).to_vec()).collect();
        target.fill(&part, |y, first, row| row.iter_mut().zip(first..).for_each(|(pixel, x)| *pixel = color(x, y, 7)));
        gpu.upload(&context, &target, &part).unwrap();
        target.fill(&all, |_, _, row| row.fill(0x123456));
        gpu.fetch(&context, &target, &all).unwrap();
        for y in 0..HIGH {
            for (x, &found) in (0..).zip(target.line(y)) {
                let wanted = if part.contains(x, y) { color(x, y, 7) } else { before[(y * WIDE + x) as usize] };
                assert!((found ^ wanted) & 0xff_ffff == 0, "Hochgeladen {x}, {y}: {found:08x} statt {wanted:08x}");
            }
        }
        target
    };
    let (shown, target) = (load(shown), load(target));
    // Viele Bilder hintereinander: Sind alle Plätze belegt, sagt er es, und jeder Zaun fällt irgendwann.
    let (mut fences, mut full) = (Vec::new(), 0);
    let mut again = Stream::default();
    again.draw();
    while fences.len() < 40 {
        match gpu.submit(&context, &again) {
            Ok(fence) => fences.push(fence),
            Err(status) => {
                assert!(status == Status::DEVICE_BUSY);
                full += 1;
                gpu.wait_for(fences[fences.len() - STREAMS]).unwrap();
            }
        }
    }
    fences.iter().for_each(|&fence| gpu.wait_for(fence).unwrap());
    println!("Volle Schlange: {full} mal");
    // Zu wenig, zu viel und Flächen, die es nicht gibt
    let mut long = Stream::default();
    (0..MOST_WORDS / 100 + 1).for_each(|_| long.constants(Stage::Fragment, &[0; 100]));
    for stream in [&Stream::default(), &long] {
        assert!(gpu.submit(&context, stream) == Err(Status::INVALID_PARAMETER));
    }
    for (width, height) in [(0, 5), (5, -1), (MOST_SIDE as i32 + 1, 5)] {
        assert!(gpu.sheet(&context, width, height, false).err() == Some(Status::INVALID_PARAMETER));
    }
    // Befehle, die keine sind, verderben nur ihren Kontext. Der Zaun fällt trotzdem, und im nächsten geht alles.
    let bad = gpu.context("Kaputt").unwrap();
    let mut nonsense = Stream::default();
    nonsense.surface(1, 0x7fff_0000, CLEAR);
    nonsense.target(1, WIDE, HIGH, false);
    nonsense.draw();
    gpu.wait_for(gpu.submit(&bad, &nonsense).unwrap()).unwrap();
    gpu.end(bad);
    gpu.wait_for(gpu.submit(&context, &again).unwrap()).unwrap();
    gpu.fetch(&context, &target, &all).unwrap();
    assert!(target.line(0)[0] & 0xff_ffff == grafik::mix(color(0, 0, 1) & 0xff_ffff, color(0, 0, 2) & 0xff_ffff, color(0, 0, 2) >> 24), "Der andere Kontext hat gestört");
    // Zwei zugleich, damit sich Anfragen und Zeichenbefehle mischen
    let threads = [0; 2].map(|_| crate::scheduler::spawn("Karte", NORMAL, || {
        for _ in 0..20 {
            assert!(active().unwrap().preferred().is_some());
        }
    }).unwrap());
    for _ in 0..20 {
        let fence = gpu.submit(&context, &again).unwrap();
        gpu.wait_for(fence).unwrap();
    }
    threads.into_iter().for_each(|thread| thread.join());
    [under, over, shown, target].into_iter().for_each(|image| gpu.discard(image));
    gpu.end(context);
    let now = frames::free_pages();
    assert!(now + 64 > pages, "{pages} auf {now} Seiten");
    // Auch das Bild am Bildschirm muss die Karte angenommen haben.
    let limit = time::now() + 2 * SECOND;
    while gpu.shown(0).is_none() && time::now() < limit {
        scheduler::sleep_until(time::now() + MILLISECOND);
    }
    assert!(gpu.shown(0).is_some() && gpu.preferred().is_some());
    assert!(REFUSED.load(Ordering::Relaxed) == 0, "Die Karte hat etwas abgelehnt");
    println!("Test 3D: OK");
}
