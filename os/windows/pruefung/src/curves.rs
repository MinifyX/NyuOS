// SPDX-License-Identifier: GPL-2.0-or-later
//! Kurven und Pfade der gdi32. Läuft genauso auf echtem Windows, `curves.txt` stammt von dort.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn CreateBitmap(width: i32, height: i32, planes: u32, depth: u32, bits: *const u32) -> u64;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn CreatePen(style: i32, width: i32, color: u32) -> u64;
    fn ExtCreatePen(style: u32, width: u32, brush: *const LogBrush, count: u32, lengths: *const u32) -> u64;
    fn MoveToEx(dc: u64, x: i32, y: i32, old: *mut [i32; 2]) -> i32;
    fn GetCurrentPositionEx(dc: u64, point: *mut [i32; 2]) -> i32;
    fn LineTo(dc: u64, x: i32, y: i32) -> i32;
    fn BeginPath(dc: u64) -> i32;
    fn EndPath(dc: u64) -> i32;
    fn AbortPath(dc: u64) -> i32;
    fn CloseFigure(dc: u64) -> i32;
    fn FlattenPath(dc: u64) -> i32;
    fn WidenPath(dc: u64) -> i32;
    fn StrokePath(dc: u64) -> i32;
    fn FillPath(dc: u64) -> i32;
    fn StrokeAndFillPath(dc: u64) -> i32;
    fn PathToRegion(dc: u64) -> u64;
    fn SelectClipPath(dc: u64, mode: i32) -> i32;
    fn GetPath(dc: u64, points: *mut [i32; 2], kinds: *mut u8, size: i32) -> i32;
    fn Arc(dc: u64, a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32) -> i32;
    fn ArcTo(dc: u64, a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32) -> i32;
    fn Chord(dc: u64, a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32) -> i32;
    fn Pie(dc: u64, a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32) -> i32;
    fn AngleArc(dc: u64, x: i32, y: i32, radius: u32, start: f32, sweep: f32) -> i32;
    fn PolyBezier(dc: u64, points: *const [i32; 2], count: u32) -> i32;
    fn PolyBezierTo(dc: u64, points: *const [i32; 2], count: u32) -> i32;
    fn PolylineTo(dc: u64, points: *const [i32; 2], count: u32) -> i32;
    fn Polyline(dc: u64, points: *const [i32; 2], count: i32) -> i32;
    fn Polygon(dc: u64, points: *const [i32; 2], count: i32) -> i32;
    fn PolyPolyline(dc: u64, points: *const [i32; 2], counts: *const u32, count: u32) -> i32;
    fn PolyPolygon(dc: u64, points: *const [i32; 2], counts: *const i32, count: i32) -> i32;
    fn PolyDraw(dc: u64, points: *const [i32; 2], kinds: *const u8, count: i32) -> i32;
    fn Rectangle(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn RoundRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> i32;
    fn Ellipse(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn SetArcDirection(dc: u64, direction: i32) -> i32;
    fn GetArcDirection(dc: u64) -> i32;
    fn SetPolyFillMode(dc: u64, mode: i32) -> i32;
    fn GetPolyFillMode(dc: u64) -> i32;
    fn SetMiterLimit(dc: u64, limit: f32, old: *mut f32) -> i32;
    fn GetMiterLimit(dc: u64, limit: *mut f32) -> i32;
    fn GetRegionData(region: u64, size: u32, data: *mut u8) -> u32;
    fn GetPixel(dc: u64, x: i32, y: i32) -> u32;
    fn PatBlt(dc: u64, x: i32, y: i32, width: i32, height: i32, code: u32) -> i32;
    fn GetStockObject(index: i32) -> u64;
    fn SaveDC(dc: u64) -> i32;
    fn RestoreDC(dc: u64, level: i32) -> i32;
    fn SelectClipRgn(dc: u64, region: u64) -> i32;
    fn CreatePolygonRgn(points: *const [i32; 2], count: i32, mode: i32) -> u64;
    fn SetBkMode(dc: u64, mode: i32) -> i32;
    fn SetBkColor(dc: u64, color: u32) -> u32;
    fn SetMapMode(dc: u64, mode: i32) -> i32;
    fn SetViewportExtEx(dc: u64, x: i32, y: i32, old: *mut [i32; 2]) -> i32;
    fn SetGraphicsMode(dc: u64, mode: i32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[repr(C)]
struct LogBrush {
    style: u32,
    color: u32,
    hatch: nt::Word,
}

/// Punkte des Pfads, je mit m, l oder c davor, dahinter z am Ende einer geschlossenen Figur
unsafe fn path(dc: u64) -> String {
    let count = GetPath(dc, null_mut(), null_mut(), 0);
    if count < 0 {
        return format!("kein Pfad, Fehler {}", GetLastError());
    }
    let (mut points, mut kinds) = (vec![[0; 2]; count as usize + 1], vec![0u8; count as usize + 1]);
    GetPath(dc, points.as_mut_ptr(), kinds.as_mut_ptr(), count);
    let one = |(point, kind): (&[i32; 2], &u8)| format!("{}{},{}{}", match kind & 6 { 6 => "m", 2 => "l", 4 => "c", _ => "?" },
        point[0], point[1], if kind & 1 != 0 { "z" } else { "" });
    points.iter().zip(&kinds).take(count as usize).map(one).collect::<Vec<_>>().join(" ")
}
unsafe fn recorded(dc: u64, name: &str, work: impl FnOnce() -> i32) -> String {
    MoveToEx(dc, 5, 7, null_mut());
    BeginPath(dc);
    let done = work();
    EndPath(dc);
    let mut at = [0; 2];
    GetCurrentPositionEx(dc, &mut at);
    let text = format!("{name}: {done}, dann {at:?}: {}\n", path(dc));
    AbortPath(dc);
    text
}

/// Rechtecke eines Bereichs, danach ist er weg.
unsafe fn region(region: u64) -> String {
    let size = GetRegionData(region, 0, null_mut()) as usize;
    let mut data = vec![0i32; size / 4 + 1];
    GetRegionData(region, size as u32, data.as_mut_ptr().cast());
    DeleteObject(region);
    data.get(8..size / 4).unwrap_or(&[]).chunks(4).map(|r| format!("{},{},{},{}", r[0], r[1], r[2], r[3])).collect::<Vec<_>>().join(" ")
}
/// Eine Zeile des Bilds: Hintergrund, Stift, Lückenfarbe
unsafe fn row(dc: u64, y: i32) -> String {
    (0..110).map(|x| match GetPixel(dc, x, y) { 0xff_ffff => '.', 0 => '#', _ => 'o' }).collect()
}
/// Umriss aller Punkte des Pfads. Wie fein Rundungen zerlegt werden, ist nicht festgelegt.
unsafe fn extent(dc: u64) -> String {
    let count = GetPath(dc, null_mut(), null_mut(), 0).max(0) as usize;
    let (mut points, mut kinds) = (vec![[0; 2]; count + 1], vec![0u8; count + 1]);
    GetPath(dc, points.as_mut_ptr(), kinds.as_mut_ptr(), count as i32);
    let points = &points[..count];
    let span = |i: usize| (points.iter().map(|p| p[i]).min(), points.iter().map(|p| p[i]).max());
    let figures = kinds[..count].iter().filter(|&&kind| kind == 6).count();
    format!("{figures} Figuren, {:?} {:?}, gerade {}", span(0), span(1), kinds[..count].iter().all(|kind| kind & 4 == 0 || *kind == 6))
}
/// Mit 32 Bit merkt sich Windows hier nur manchmal einen Fehler.
unsafe fn error() -> u32 {
    if cfg!(target_pointer_width = "64") { GetLastError() } else { 87 }
}
type Named<'a> = (&'a str, &'a dyn Fn() -> i32);

pub unsafe fn run() -> String {
    let mut out = String::new();
    let dc = CreateCompatibleDC(0);
    let bitmap = CreateBitmap(200, 200, 1, 32, null());
    let old = SelectObject(dc, bitmap);
    let boxes = [[10, 20, 110, 80], [0, 0, 1000, 1000], [110, 80, 10, 20], [3, 3, 5, 9], [0, 0, 7, 7], [5, 5, 5, 20]];
    let ends = [[100, 50, 60, 0], [60, 0, 100, 50], [0, 0, 0, 0], [500, 40, 500, 40], [10, 50, 200, 51], [60, 50, 60, 50], [1000, 500, 500, 0], [500, 0, 0, 500], [1000, 500, 1000, 501], [700, 900, 30, 20]];
    for (direction, mode, mirrored) in [(1, 1, false), (2, 1, false), (1, 2, false), (2, 2, false), (1, 1, true), (1, 2, true)] {
        SetGraphicsMode(dc, mode);
        SetMapMode(dc, if mirrored { 8 } else { 1 });
        if mirrored {
            SetViewportExtEx(dc, 2, -3, null_mut());
        }
        out += &format!("Richtung {} {}, Modus {mode}, gespiegelt {mirrored}\n", SetArcDirection(dc, direction), GetArcDirection(dc));
        for [a, b, c, d] in boxes {
            if mode == 1 && !mirrored {
                for [e, f, g, h] in ends {
                    out += &recorded(dc, &format!("Bogen {a},{b},{c},{d} von {e},{f} bis {g},{h}"), || Arc(dc, a, b, c, d, e, f, g, h));
                }
            }
            out += &recorded(dc, "Bogen bis", || ArcTo(dc, a, b, c, d, 100, 50, 60, 0));
            out += &recorded(dc, "Abschnitt", || Chord(dc, a, b, c, d, 100, 50, 60, 0));
            out += &recorded(dc, "Stück", || Pie(dc, a, b, c, d, 100, 50, 60, 0));
            out += &recorded(dc, "Ellipse", || Ellipse(dc, a, b, c, d));
            out += &recorded(dc, "Rechteck", || Rectangle(dc, a, b, c, d));
            out += &recorded(dc, "rund", || RoundRect(dc, a, b, c, d, 30, 20));
            out += &recorded(dc, "rund, zu groß", || RoundRect(dc, a, b, c, d, 3000, -20));
            out += &recorded(dc, "rund, 0", || RoundRect(dc, a, b, c, d, 0, 20));
        }
        for (radius, start, sweep) in [(100, 0.0, 90.0), (100, 45.0, 135.0), (100, 30.0, -200.0), (0, 0.0, 10.0), (1000, 0.0, 0.0), (1000, 0.0, -100.0)] {
            out += &recorded(dc, &format!("Winkel {radius} {start} {sweep}"), || AngleArc(dc, 300, 300, radius, start, sweep));
        }
    }
    SetGraphicsMode(dc, 1);
    SetMapMode(dc, 1);
    SetArcDirection(dc, 1);
    SetLastError(77);
    out += &format!("Richtung 3: {} {} Fehler {}\n", SetArcDirection(dc, 3), GetArcDirection(dc), error());

    // Mehrere Linien und Kurven
    let p = [[10, 10], [20, 5], [30, 40], [50, 50], [60, 10], [70, 70], [90, 15]];
    for count in 0..=7 {
        SetLastError(77);
        out += &recorded(dc, &format!("PolyBezier {count}"), || PolyBezier(dc, p.as_ptr(), count));
        out += &recorded(dc, &format!("PolyBezierTo {count}"), || PolyBezierTo(dc, p.as_ptr(), count));
        out += &recorded(dc, &format!("PolylineTo {count}"), || PolylineTo(dc, p.as_ptr(), count));
        out += &recorded(dc, &format!("Polyline {count}"), || Polyline(dc, p.as_ptr(), count as i32));
        out += &recorded(dc, &format!("Polygon {count}"), || Polygon(dc, p.as_ptr(), count as i32));
        out += &format!("Fehler {}\n", error());
    }
    for counts in [&[2, 3][..], &[2, 1], &[1, 2], &[0, 2], &[3, 0], &[], &[7], &[2, 2, 3]] {
        SetLastError(77);
        out += &recorded(dc, &format!("PolyPolyline {counts:?}"), || PolyPolyline(dc, p.as_ptr(), counts.as_ptr().cast(), counts.len() as u32));
        out += &format!("Fehler {}\n", error());
        SetLastError(77);
        out += &recorded(dc, &format!("PolyPolygon {counts:?}"), || PolyPolygon(dc, p.as_ptr(), counts.as_ptr(), counts.len() as i32));
        out += &format!("Fehler {}\n", error());
    }
    for kinds in [&[6, 2, 2][..], &[2, 3, 2], &[6, 6, 2], &[4, 4, 4], &[4, 4, 5, 2], &[2, 4, 4], &[2, 4, 4, 2], &[6, 4, 4, 4, 4, 4, 5], &[6, 2, 7], &[2, 0], &[2, 8, 2], &[6], &[], &[5, 4, 4], &[2, 2, 3, 3], &[6, 2, 3, 6, 2]] {
        SetLastError(77);
        out += &recorded(dc, &format!("PolyDraw {kinds:?}"), || PolyDraw(dc, p.as_ptr(), kinds.as_ptr(), kinds.len() as i32));
        out += &format!("Fehler {}\n", error());
    }
    // Nach einer geschlossenen Figur geht es an ihrem Anfang weiter, auch wenn ein falscher Aufruf dazwischenkommt.
    out += &recorded(dc, "PolyDraw und weiter", || {
        PolyDraw(dc, p.as_ptr(), [2, 3].as_ptr(), 2);
        LineTo(dc, 61, 62);
        PolyDraw(dc, p.as_ptr(), [6, 2, 3].as_ptr(), 3);
        PolyDraw(dc, p[3..].as_ptr(), [2, 4, 4, 2].as_ptr(), 4);
        PolyDraw(dc, p.as_ptr(), [2, 3].as_ptr(), 2);
        MoveToEx(dc, 33, 34, null_mut());
        LineTo(dc, 63, 64);
        PolyDraw(dc, p.as_ptr(), [2, 3].as_ptr(), 2);
        LineTo(dc, 71, 72)
    });

    // Was in einen Pfad kommt und wann er zu etwas taugt
    let draw = |x: i32| {
        MoveToEx(dc, x, 5, null_mut());
        LineTo(dc, x + 10, 5);
        LineTo(dc, x + 10, 20);
    };
    let small = |x: i32| { Rectangle(dc, x, 0, x + 5, 5); };
    let figures: [(&str, &dyn Fn()); 9] = [
        ("nur versetzt", &|| { MoveToEx(dc, 1, 2, null_mut()); MoveToEx(dc, 3, 4, null_mut()); }),
        ("versetzt am Ende", &|| { draw(0); MoveToEx(dc, 3, 4, null_mut()); }),
        ("zweimal versetzt", &|| { draw(0); draw(50); }),
        ("geschlossen", &|| { draw(0); CloseFigure(dc); LineTo(dc, 7, 8); }),
        ("doppelt geschlossen", &|| { draw(0); CloseFigure(dc); CloseFigure(dc); }),
        ("leer geschlossen", &|| { CloseFigure(dc); }),
        ("Rechteck, dann Linie", &|| { draw(0); small(30); LineTo(dc, 7, 8); }),
        ("Bogen hinter Linie", &|| { draw(0); ArcTo(dc, 0, 0, 50, 50, 50, 25, 25, 0); LineTo(dc, 7, 8); }),
        ("Punkt und Fläche", &|| { PatBlt(dc, 0, 0, 5, 5, 0x42); }),
    ];
    for (name, work) in figures {
        out += &recorded(dc, name, || { work(); 1 });
    }
    let all: [Named; 11] = [("EndPath", &|| EndPath(dc)), ("CloseFigure", &|| CloseFigure(dc)), ("FlattenPath", &|| FlattenPath(dc)),
        ("WidenPath", &|| WidenPath(dc)), ("StrokePath", &|| StrokePath(dc)), ("FillPath", &|| FillPath(dc)),
        ("StrokeAndFillPath", &|| StrokeAndFillPath(dc)), ("PathToRegion", &|| (PathToRegion(dc) != 0).into()),
        ("SelectClipPath", &|| SelectClipPath(dc, 5)), ("SelectClipPath 9", &|| SelectClipPath(dc, 9)), ("AbortPath", &|| AbortPath(dc))];
    let thick = CreatePen(0, 6, 0);
    for (pen, state) in [(7, 0), (7, 1), (7, 2), (7, 3), (0, 3)] {
        SelectObject(dc, if pen == 0 { thick } else { GetStockObject(pen) });
        for (name, work) in all {
            AbortPath(dc);
            if state > 0 {
                BeginPath(dc);
                if state != 2 {
                    draw(0);
                }
                if state > 1 {
                    EndPath(dc);
                }
            }
            SetLastError(77);
            let done = work();
            let error = GetLastError();
            SetLastError(78);
            let left = GetPath(dc, null_mut(), null_mut(), 0);
            out += &format!("Stift {pen}, {} {name}: {done} Fehler {error}, danach {} Fehler {}\n", ["ohne Pfad", "offen", "leer", "fertig"][state],
                if left > 0 { 1 } else { left }, GetLastError());
            SelectClipPath(dc, 5);
            AbortPath(dc);
            SelectObject(dc, old);
            SelectObject(dc, bitmap);
        }
    }
    AbortPath(dc);
    SetLastError(77);
    out += &format!("falsches Handle {} {} {} {}\n", BeginPath(0x1234), GetPath(0x1234, null_mut(), null_mut(), 0), StrokePath(0x1234), GetLastError());
    BeginPath(dc);
    draw(0);
    SaveDC(dc);
    draw(50);
    EndPath(dc);
    out += &format!("vor Zurücksetzen {}\n", path(dc));
    RestoreDC(dc, -1);
    SetLastError(77);
    out += &format!("nach Zurücksetzen {}", path(dc));
    LineTo(dc, 1, 2);
    EndPath(dc);
    out += &format!(", {}\n", path(dc));
    let (mut points, mut kinds) = ([[7; 2]; 4], [7u8; 4]);
    SetLastError(77);
    out += &format!("zu klein {} {points:?} {kinds:?} Fehler {}\n", GetPath(dc, points.as_mut_ptr(), kinds.as_mut_ptr(), 2), GetLastError());
    BeginPath(dc);
    out += &format!("neu begonnen {}\n", path(dc));
    AbortPath(dc);

    // Bereiche, Füllregel, breite Stifte
    let star = [[50, 0], [80, 50], [0, 20], [100, 20], [20, 50]];
    out += &format!("Vorgabe {}\n", GetPolyFillMode(dc));
    for mode in [2, 1, 3, 0] {
        SetLastError(77);
        out += &format!("Füllen {mode}: {} {}, Fehler {}\n", SetPolyFillMode(dc, mode), GetPolyFillMode(dc), GetLastError());
        out += &format!("Stern {}\n", region(CreatePolygonRgn(star.as_ptr(), 5, mode)));
        BeginPath(dc);
        Polygon(dc, star.as_ptr(), 5);
        EndPath(dc);
        out += &format!("aus Pfad {}\n", region(PathToRegion(dc)));
    }
    SetPolyFillMode(dc, 1);
    let mut limit = 0.0;
    GetMiterLimit(dc, &mut limit);
    out += &format!("Spitzen {limit}");
    for new in [0.5, 1.0, 5.0, 10.0] {
        SetLastError(77);
        out += &format!(", {new}: {} vorher {limit} Fehler {}", SetMiterLimit(dc, new, &mut limit), GetLastError());
    }
    out += "\n";
    let brush = LogBrush { style: 0, color: 0, hatch: 0 };
    for style in [0x1_0000u32, 0x1_1200, 0x1_2200, 0x1_2100, 0x1_0100] {
        for limit in [10.0, 2.0] {
            SetMiterLimit(dc, limit, null_mut());
            let pen = ExtCreatePen(style, 10, &brush, 0, null());
            SelectObject(dc, pen);
            for points in [[[10, 10], [50, 10], [50, 40]], [[10, 10], [50, 10], [30, 30]], [[10, 10], [50, 10], [20, 45]], [[20, 20], [60, 20], [100, 20]]] {
                for closed in [false, true] {
                    BeginPath(dc);
                    Polyline(dc, points.as_ptr(), 3);
                    if closed {
                        CloseFigure(dc);
                    }
                    EndPath(dc);
                    let done = WidenPath(dc);
                    out += &format!("breit {style:x} {limit} {points:?} {closed}: {done} {}\n", extent(dc));
                }
            }
            SelectObject(dc, GetStockObject(7));
            DeleteObject(pen);
        }
    }
    AbortPath(dc);
    BeginPath(dc);
    Ellipse(dc, 0, 0, 101, 51);
    EndPath(dc);
    let done = FlattenPath(dc);
    out += &format!("zerlegt {done} {}\n", extent(dc));
    AbortPath(dc);

    // Muster der Stifte
    SelectClipRgn(dc, 0);
    let line = |pen: u64| {
        PatBlt(dc, 0, 0, 200, 200, 0xff_0062);
        SelectObject(dc, pen);
        MoveToEx(dc, 0, 5, null_mut());
        LineTo(dc, 100, 5);
        Polyline(dc, [[0, 15], [40, 15], [100, 15]].as_ptr(), 3);
        let text = format!("{}\n{}\n", row(dc, 5), row(dc, 15));
        SelectObject(dc, GetStockObject(7));
        DeleteObject(pen);
        text
    };
    SetBkColor(dc, 0xff);
    for style in 0..9 {
        for back in [1, 2] {
            SetBkMode(dc, back);
            out += &format!("CreatePen {style}, Hintergrund {back}\n{}", line(CreatePen(style, 1, 0)));
        }
    }
    for (style, width, user) in [(0u32, 1, &[][..]), (1, 1, &[]), (2, 1, &[]), (3, 1, &[]), (4, 1, &[]), (8, 1, &[]), (7, 1, &[1, 2]), (7, 1, &[3, 1, 2]),
        (0x1_0200, 4, &[]), (0x1_0201, 4, &[]), (0x1_0202, 4, &[]), (0x1_0203, 4, &[]), (0x1_0204, 4, &[]), (0x1_0207, 4, &[4, 10]), (0x1_0207, 4, &[4, 10, 6])] {
        let pen = ExtCreatePen(style, width, &brush, user.len() as u32, if user.is_empty() { null() } else { user.as_ptr() });
        out += &format!("ExtCreatePen {style:x} {width} {user:?}\n{}", line(pen));
    }
    DeleteObject(thick);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    out
}
