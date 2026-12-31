// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::{format, fs, path::Path, println, string::String, time::{Duration, Instant}, vec};

/// Eine kleine Datei aus diesen Stücken, mit richtigem Verzeichnis
fn file(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut places = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        places.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(*part);
        out.extend(b"\nendobj\n");
    }
    let start = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", parts.len() + 1).bytes());
    places.iter().for_each(|at| out.extend(format!("{at:010} 00000 n \n").bytes()));
    out.extend(format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF", parts.len() + 1).bytes());
    out
}
/// Eine Seite mit 100 mal 100 Punkten
fn page(code: &str, resources: &str) -> Vec<u8> {
    let page = format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 100 100]/Contents 4 0 R/Resources<<{resources}>>>>");
    let code = format!("<</Length {}>>stream\n{code}\nendstream", code.len());
    file(&[b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R]/Count 1>>", page.as_bytes(), code.as_bytes()])
}
fn draw(data: &[u8]) -> Drawn {
    Paper::open(data).unwrap().draw(0, 100, 100, &mut || true).unwrap()
}
fn at(page: &Drawn, x: i32, y: i32) -> u32 {
    page.pixels[(y * page.width + x) as usize]
}

#[test]
fn shapes_and_colors() {
    let page = draw(&page("1 0 0 rg 10 10 30 30 re f q 0 0 1 RG 4 w 60 60 m 90 60 l S Q 0 g 60 10 30 30 re 70 20 10 10 re f* 0 1 0 rg 10 60 m 40 60 l 40 90 l h W n 0 50 100 50 re f", ""));
    // Unten in der Datei ist unten im Bild.
    assert_eq!([at(&page, 20, 80), at(&page, 5, 80), at(&page, 75, 39), at(&page, 75, 45)], [0xff0000, 0xffffff, 0x0000ff, 0xffffff]);
    assert_eq!([at(&page, 62, 75), at(&page, 75, 75)], [0, 0xffffff]);
    assert_eq!([at(&page, 38, 30), at(&page, 12, 15)], [0x00ff00, 0xffffff]);
}
#[test]
fn broken_table_and_turned_page() {
    let mut data = page("1 0 0 rg 0 0 50 50 re f", "");
    let before = draw(&data);
    // Verschoben: Nichts steht mehr, wo das Verzeichnis es nennt.
    data.splice(9..9, *b"% ganz viel davor\n");
    assert_eq!(draw(&data).pixels, before.pixels);
    // Und ganz ohne Ende
    let end = data.windows(4).position(|part| part == b"xref").unwrap();
    assert_eq!(draw(&data[..end]).pixels, before.pixels);
    let text = String::from_utf8(data).unwrap().replace("/MediaBox[0 0 100 100]", "/MediaBox[0 0 100 100]/Rotate 90");
    let page = draw(text.as_bytes());
    assert_eq!([at(&page, 20, 20), at(&page, 20, 80)], [0xff0000, 0xffffff]);
}
#[test]
fn text_stands_where_it_should() {
    let page = draw(&page("BT /F 40 Tf 10 30 Td (HI) Tj ET", "/Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>"));
    let dark = |left: i32, right: i32, top: i32, bottom: i32| (top..bottom).any(|y| (left..right).any(|x| at(&page, x, y) & 255 < 100));
    assert!(dark(10, 40, 42, 69) && dark(40, 52, 42, 69));
    assert!(!dark(0, 100, 0, 38) && !dark(0, 100, 72, 100) && !dark(0, 9, 0, 100) && !dark(56, 100, 0, 100));
}
#[test]
fn see_through_and_shading() {
    let page = draw(&page("/A gs 0 g 0 0 50 100 re f /B gs /S sh", "/ExtGState<</A<</ca 0.5>>/B<</ca 1>>>>/Shading<</S<</ShadingType 2/ColorSpace/DeviceRGB/Coords[50 0 100 0]/Function<</FunctionType 2/Domain[0 1]/C0[1 0 0]/C1[0 0 1]/N 1>>>>>>"));
    let grey = at(&page, 20, 50) & 255;
    assert!((126..=129).contains(&grey), "{grey}");
    assert!(at(&page, 52, 50) >> 16 > 230 && at(&page, 97, 50) & 255 > 230 && (110..145).contains(&(at(&page, 75, 50) >> 16)));
}
#[test]
fn locked_and_foreign() {
    assert_eq!(Paper::open(b"Hallo").err(), Some(Fault::Broken));
    assert_eq!(Paper::open(b"%PDF-1.4 nichts").err(), Some(Fault::Broken));
    let locked = String::from_utf8(page("", "")).unwrap().replace("/Root 1 0 R", "/Root 1 0 R/Encrypt<</Filter/Standard/V 1/R 2/P 0/O<00>/U<00>>>");
    assert_eq!(Paper::open(locked.as_bytes()).err(), Some(Fault::Locked));
}
/// Kaputte Dateien dürfen alles, nur nicht abstürzen oder hängen.
#[test]
fn noise() {
    let mut seeds = vec![page("q 1 0 0 rg 10 10 30 30 re f Q BT /F 20 Tf 10 30 Td [(Hallo)-20(du)] TJ ET BI /W 4/H 4/BPC 8/CS/G ID 0123456789abcdef EI 3 w [4 2] 0 d 0 0 m 1 2 3 4 5 6 c S /S sh",
        "/Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>/Shading<</S<</ShadingType 3/ColorSpace/DeviceCMYK/Coords[50 0 3 60 5 10]/Function<</FunctionType 2/Domain[0 1]/C0[1 0 0 0]/C1[0 0 1 0]/N 2>>>>>>")];
    if let Ok(more) = std::env::var("PDF_DATEIEN") {
        seeds.extend(fs::read_dir(more).unwrap().filter_map(|one| fs::read(one.unwrap().path()).ok()).filter(|data| is_pdf(data) && data.len() < 200_000));
    }
    let mut random = 0x2545_f491_4f6c_dd1du64;
    let mut next = |most: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % most as u64) as usize
    };
    let end = Instant::now() + Duration::from_secs(if seeds.len() > 1 { 60 } else { 4 });
    while Instant::now() < end {
        let mut data = seeds[next(seeds.len())].clone();
        for _ in 0..1 + next(12) {
            let at = next(data.len());
            match next(4) {
                0 => data[at] = next(256) as u8,
                1 => data[at] = b"0123456789/<>[]() "[next(18)],
                2 => {
                    let count = next(20).min(data.len() - at);
                    data.drain(at..at + count);
                }
                _ => {
                    let from = next(data.len());
                    let part = data[from..(from + next(40)).min(data.len())].to_vec();
                    data.splice(at..at, part);
                }
            }
        }
        if let Ok(paper) = Paper::open(&data) {
            let start = Instant::now();
            for i in 0..paper.count().min(2) {
                paper.draw(i, 60, 80, &mut || start.elapsed() < Duration::from_millis(500));
            }
            if start.elapsed() > Duration::from_secs(5) {
                fs::write(std::env::temp_dir().join("langsam.pdf"), &data).unwrap();
                panic!("zu langsam: {:?}", start.elapsed());
            }
        }
    }
}
/// `PDF_DATEIEN` und `PDF_BILDER`: zeichnet jede Datei aus dem einen Ordner in den anderen.
#[test]
fn pictures() {
    let (Ok(from), Ok(to)) = (std::env::var("PDF_DATEIEN"), std::env::var("PDF_BILDER")) else { return };
    let mut all: Vec<_> = fs::read_dir(from).unwrap().map(|one| one.unwrap().path()).collect();
    all.sort();
    for path in all {
        let data = fs::read(&path).unwrap();
        if !is_pdf(&data) {
            continue;
        }
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let paper = match Paper::open(&data) {
            Ok(paper) => paper,
            Err(fault) => {
                println!("{name}: {fault:?}");
                continue;
            }
        };
        for i in 0..paper.count().min(3) {
            let (wide, high) = paper.size(i);
            let start = Instant::now();
            let page = paper.draw(i, 800, (800.0 * high / wide) as i32, &mut || start.elapsed() < Duration::from_secs(20)).unwrap();
            println!("{name} {}/{}: {:?}{}", i + 1, paper.count(), start.elapsed(), if page.cut { " abgebrochen" } else { "" });
            let mut out = format!("P6 {} {} 255\n", page.width, page.height).into_bytes();
            out.extend(page.pixels.iter().flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]));
            fs::write(Path::new(&to).join(format!("{name}-{}.ppm", i + 1)), out).unwrap();
        }
    }
}
