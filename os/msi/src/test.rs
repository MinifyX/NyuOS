// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{base::{self, Memory, BOTH}, exchange, names, summary, transform, condition::{self, Verdict}, format, record::Field, Database, Fault, Mode, Record, View};
use std::{cell::RefCell, sync::Arc};
use verbund::{Size, Source};

#[test]
fn formatting() {
    let record = Record::of(vec![Field::text("eins"), Field::Int(2), Field::Null, Field::text("1"), Field::text("4")]);
    // An echtem Windows gemessen, mit `MsiFormatRecord` ohne Installation
    for (template, wanted) in [("", "1: eins 2: 2 3:  4: 1 5: 4 "), ("[1] and [2]", "eins and 2"), ("[3]", ""), ("[9]", ""), ("[abc]", "[abc]"), ("[\\[]x[\\]]", "[\\[]x[\\]]"), ("{[1]}", "eins"),
        ("{a[3]b}c", "c"), ("{abc}", "{abc}"), ("{a{[1]}b}", "a{einsb}"), ("{a{[3]}b}", "b}"), ("[[4]]", "eins"), ("[[1]]", "[eins]"), ("{[1][3]}", ""), ("{{[1]}}", ""), ("{{a}}", ""), ("[ 1]", "[ 1]"),
        ("[01]", "eins"), ("[-1]", "[-1]"), ("[1", "[1"), ("1]", "1]"), ("{[1]", "{eins"), ("[1]}", "eins}"), ("{}", ""), ("{ }", "{ }"), ("[]", "[]"), ("[1a]", "[1a]"), ("[\\]", "[\\]"),
        ("{[abc][1]}", "{[abc]eins}"), ("{[3]{[1]}}", "}"), ("{x[abc]y[3]}", "{x[abc]y}"), ("{1}", "{1}"), ("{{[3]a}[1]}", "{{a}eins}"), ("[0]", "[0]"), ("[[5]]", "1"), ("{[1]{x}}", "eins{x}")] {
        let mut record = record.clone();
        record.set(0, Field::text(template));
        assert_eq!(format::record(&record, &format::Nothing), wanted, "{template}");
    }
}
struct Known;
impl condition::Values for Known {
    fn property(&self, name: &str) -> String {
        match name { "A" => "1", "B" => "zwei", "V" => "601", "%PATH" => "C:\\Windows;D:\\", "Z" => "0", _ => "" }.into()
    }
    fn state(&self, sign: char, name: &str) -> Option<i32> {
        match (sign, name) { ('$', "K") => Some(3), ('?', "K") => Some(2), ('&', "M") => Some(3), _ => None }
    }
}
/// Nach der öffentlichen Beschreibung der Bedingungen
#[test]
fn conditions() {
    let check = |text: &str| condition::check(text, &Known);
    for text in ["A", "NOT N", "A = 1", "A=\"1\"", "V >= 600 AND NOT Installed", "B = \"zwei\"", "B ~= \"ZWEI\"", "B >< \"we\"", "B << \"zw\"", "B >> \"ei\"", "N = \"\"", "%PATH >< \"Windows\"", "Z", "A OR N AND N",
        "(A OR N) AND A", "$K = 3 AND ?K = 2", "$K>2", "&M=3", "&X <> 3", "3 >< 1", "65536 << 1", "65537 >> 1", "B <> 5", "N IMP N", "A EQV A", "A XOR N", "not N and A", "\"x\"", "NOT (A AND N)", "1"] {
        assert_eq!(check(text), Verdict::True, "{text}");
    }
    for text in ["N", "NOT A", "A = 2", "B = 5", "B < 5", "B = \"ZWEI\"", "A XOR A", "A IMP N", "0", "\"\"", "&X", "$X = 3", "A AND N OR N"] {
        assert_eq!(check(text), Verdict::False, "{text}");
    }
    for text in ["A =", "= A", "(A", "A)", "A B", "\"x", "A AND", "NOT", "AND", "1x", "A == 1", "$", "99999999999"] {
        assert_eq!(check(text), Verdict::Error, "{text}");
    }
    assert_eq!((check(""), check("  ")), (Verdict::None, Verdict::None));
    assert_eq!(check(&"(".repeat(100_000)), Verdict::Error);
}

/// Eine Datei im Speicher
pub struct Disk(RefCell<Vec<u8>>);
impl Disk {
    pub fn new(data: Vec<u8>) -> Arc<Disk> {
        Arc::new(Disk(RefCell::new(data)))
    }
    pub fn data(&self) -> Vec<u8> {
        self.0.borrow().clone()
    }
}
impl Source for Disk {
    fn size(&self) -> verbund::Result<u64> {
        Ok(self.0.borrow().len() as u64)
    }
    fn read(&self, at: u64, target: &mut [u8]) -> verbund::Result<usize> {
        Memory(self.data()).read(at, target)
    }
    fn write(&self, at: u64, new: &[u8]) -> verbund::Result<()> {
        let (mut data, end) = (self.0.borrow_mut(), at as usize + new.len());
        if end > data.len() {
            data.resize(end, 0);
        }
        data[at as usize..end].copy_from_slice(new);
        Ok(())
    }
    fn resize(&self, size: u64) -> verbund::Result<()> {
        self.0.borrow_mut().resize(size as usize, 0);
        Ok(())
    }
    fn flush(&self) -> verbund::Result<()> {
        Ok(())
    }
}
/// Dieselbe Ausgabe wie `windows.py`
fn run(database: &mut Database, line: &str) -> Vec<String> {
    let mut parts = line.split('\t');
    let sql = parts.next().unwrap();
    let asked = Record::of(parts.map(|part| part.parse().map_or_else(|_| Field::text(part), Field::Int)).collect());
    let wrong = |fault: Fault| {
        let parts = if fault.number == 0 { String::new() } else { format!(" {}|{}", fault.number, fault.parts[1..].join("|")) };
        vec![format!("! {}{parts}", fault.code)]
    };
    let mut view = match View::open(database, sql) {
        Ok(view) => view,
        Err(fault) => return wrong(fault),
    };
    if let Err(fault) = view.execute(database, Some(&asked)) {
        return wrong(fault);
    }
    let mut out = Vec::new();
    while let Ok(Some(record)) = view.fetch(database) {
        let cells: Vec<String> = record.fields()[1..].iter().map(|field| if let Field::Data(data) = field { format!("<{} Bytes>", data.len()) } else { field.to_text().unwrap() }).collect();
        out.push(format!("= {}", cells.join("|")));
    }
    out
}
/// Vergleicht mit dem, was Windows auf dieselben Abfragen antwortet.
fn same(database: &mut Database, wanted: &str) {
    let (mut wrong, mut lines) = (Vec::new(), wanted.lines().peekable());
    while let Some(line) = lines.next() {
        let mut answer = Vec::new();
        while let Some(line) = lines.next_if(|line| !line.starts_with("> ")) {
            answer.push(line.to_string());
        }
        let mut own = run(database, &line[2..]);
        // Windows vergibt frei gewordene Nummern neu. Das ändert hier nur die Reihenfolge.
        if line.contains("FROM `_") {
            own.sort();
            answer.sort();
        }
        if own != answer {
            wrong.push(format!("{line}\n  NyuOS:   {own:?}\n  Windows: {answer:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} anders:\n{}", wrong.len(), wrong.join("\n"));
}
#[test]
fn like_windows() {
    let mut database = Database::new("", Mode::Transact);
    for line in ["CREATE TABLE `Component` (`Component` CHAR(72) NOT NULL, `Guid` CHAR(38), `Dir` CHAR(72) NOT NULL, `Attr` SHORT NOT NULL PRIMARY KEY `Component`)",
        "CREATE TABLE `File` (`File` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL, `Size` LONG NOT NULL, `Name` CHAR(255) NOT NULL LOCALIZABLE, `Seq` SHORT PRIMARY KEY `File`)",
        "CREATE TABLE `FC` (`F_` CHAR(38) NOT NULL, `C_` CHAR(72) NOT NULL PRIMARY KEY `F_`, `C_`)"] {
        assert!(run(&mut database, line).is_empty());
    }
    for (at, name) in ["c", "a", "b", "d", "e"].iter().enumerate() {
        let guid = if at % 2 == 0 { format!("G{at}") } else { String::new() };
        assert!(run(&mut database, &format!("INSERT INTO `Component` (`Component`,`Guid`,`Dir`,`Attr`) VALUES (?,?,?,?)\t{name}\t{guid}\tD{}\t{}", at % 3, at as i32 - 1)).is_empty());
    }
    for (at, (name, component)) in [("f3", "a"), ("f1", "b"), ("f2", "a"), ("f4", "zz"), ("f5", "c"), ("f6", "e"), ("a", "b")].iter().enumerate() {
        let number = if at == 3 { String::new() } else { at.to_string() };
        assert!(run(&mut database, &format!("INSERT INTO `File` (`File`,`Component_`,`Size`,`Name`,`Seq`) VALUES (?,?,?,?,?)\t{name}\t{component}\t{}\tn{}\t{number}", 100 - at, at % 3)).is_empty());
    }
    for (feature, component) in [("F", "a"), ("F", "b"), ("G", "a"), ("G", "e"), ("c", "c")] {
        assert!(run(&mut database, &format!("INSERT INTO `FC` (`F_`,`C_`) VALUES (?,?)\t{feature}\t{component}")).is_empty());
    }
    same(&mut database, include_str!("../pruef/abfragen.txt"));
}
#[test]
fn from_windows() {
    let mut database = Database::open(Disk::new(include_bytes!("../pruef/abfragen.msi").to_vec()), "", Mode::Read).unwrap();
    same(&mut database, include_str!("../pruef/gelesen.txt"));
}

/// Schreiben, wieder lesen, und dabei bleibt alles gleich
#[test]
fn there_and_back() {
    let mut database = Database::open(Disk::new(include_bytes!("../pruef/abfragen.msi").to_vec()), "", Mode::Read).unwrap();
    let stream = std::rc::Rc::new((0..70_000u32).map(|at| at as u8).collect::<Vec<u8>>());
    database.set_stream("Binary.groß", Some(stream.clone())).unwrap();
    // Eine Transformation, die im Paket steckt
    let transform = std::rc::Rc::new(include_bytes!("../pruef/neu.mst").to_vec());
    database.insert("_Storages", &[Field::text("Sub1.x"), Field::Data(transform)], false).unwrap();
    assert_eq!(database.open_storage("Sub1.x").unwrap().raw_names().len(), 8);
    let long = "ä€".repeat(50_000);
    assert!(run(&mut database, &format!("INSERT INTO `Lang` (`K`,`V`) VALUES (?,?)\tganz\t{long}")).is_empty());
    assert!(run(&mut database, "INSERT INTO `Lang` (`K`,`V`) VALUES ('nur','jetzt') TEMPORARY").is_empty());
    let disk = Disk::new(Vec::new());
    database.save_as(disk.clone(), Size::Large).unwrap();
    for round in 0..3 {
        let mut again = Database::open(disk.clone(), "", Mode::Transact).unwrap();
        assert_eq!(again.stream("Binary.groß").unwrap(), stream);
        let inside = again.open_storage("Sub1.x").unwrap();
        assert_eq!(summary::Summary::of(&inside).int(14), 200);
        assert_eq!(run(&mut again, "SELECT `V` FROM `Lang` WHERE `K`='ganz'"), [format!("= {long}")]);
        assert!(run(&mut again, "SELECT `V` FROM `Lang` WHERE `K`='nur'").is_empty());
        assert_eq!(run(&mut again, "SELECT `K` FROM `Lang`").len(), 4 + round);
        assert!(run(&mut again, &format!("INSERT INTO `Lang` (`K`,`N`) VALUES ('n{round}',{round})")).is_empty());
        again.commit().unwrap();
    }
    let mut again = Database::open(disk, "", Mode::Read).unwrap();
    for line in ["SELECT * FROM `Component`", "SELECT * FROM `File`", "SELECT `Name` FROM `_Tables`"] {
        assert_eq!(run(&mut again, line), run(&mut database, line));
    }
}
/// Mehr als 65535 Texte: Verweise brauchen drei Bytes.
#[test]
fn wide() {
    let mut database = Database::new("", Mode::Transact);
    assert!(run(&mut database, "CREATE TABLE `T` (`K` CHAR(20) NOT NULL, `V` CHAR(20) PRIMARY KEY `K`)").is_empty());
    for at in 0..40_000 {
        database.insert("T", &[Field::text(&format!("k{at}")), Field::text(&format!("v{at}"))], false).unwrap();
    }
    let disk = Disk::new(Vec::new());
    database.save_as(disk.clone(), Size::Large).unwrap();
    let mut again = Database::open(disk, "", Mode::Read).unwrap();
    assert_eq!(run(&mut again, "SELECT `V` FROM `T` WHERE `K`='k39999'"), ["= v39999"]);
}
/// Zufall mit festem Anfang, damit sich ein Fehler wiederholen lässt
pub struct Random(pub u64);
impl Random {
    pub fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }
}
/// Alles, was ein fremdes Paket mitbringt, einmal angefasst
fn touch(data: Vec<u8>) {
    let Ok(mut database) = Database::open(Disk::new(data), "", Mode::Transact) else { return };
    let names: Vec<String> = database.table_names().map(String::from).collect();
    for name in names {
        run(&mut database, &format!("SELECT * FROM `{name}`"));
        run(&mut database, &format!("DELETE FROM `{name}`"));
        let _ = exchange::export(&mut database, &name);
    }
    for line in ["SELECT * FROM `_Columns`", "SELECT * FROM `_Streams`", "SELECT `File` FROM `File`, `Component` WHERE `Component_` = `Component`"] {
        run(&mut database, line);
    }
    summary::Summary::of(&database);
    let _ = database.commit();
}
#[test]
fn broken_files() {
    let good = include_bytes!("../pruef/abfragen.msi");
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    for round in 0..3000 {
        let mut data = good.to_vec();
        if round % 5 == 0 {
            data.truncate(random.next(data.len()));
        }
        for _ in 0..=random.next(12) {
            let at = random.next(data.len());
            // Im Kopf und in den Tabellen sitzen die wichtigen Zahlen.
            if let Some(byte) = data.get_mut(if random.next(3) == 0 { at % 512 } else { at }) {
                *byte = [0, 0xff, 1, 0x80, random.next(256) as u8][random.next(5)];
            }
        }
        touch(data);
    }
    // Die Datei ist heil, aber was in den Tabellen steht, ist Unsinn.
    for _ in 0..1500 {
        let disk = Disk::new(Vec::new());
        let mut document = verbund::Document::create(disk.clone(), Size::Small, verbund::Setup { access: BOTH, transacted: true, now: || 0 });
        for name in ["_StringPool", "_StringData", "_Tables", "_Columns", "File", "Component"] {
            let mut data: Vec<u8> = Database::open(Disk::new(good.to_vec()), "", Mode::Read).unwrap().raw_table(name);
            for _ in 0..random.next(6) {
                let at = random.next(data.len());
                if let Some(byte) = data.get_mut(at) {
                    *byte = random.next(256) as u8;
                }
            }
            if random.next(9) == 0 {
                data.truncate(random.next(data.len()));
            }
            let stream = document.create_child(verbund::ROOT, names::packed(name, true).unwrap(), verbund::Kind::Stream, BOTH, false).unwrap();
            document.write(stream, 0, &data).unwrap();
        }
        document.set_class(verbund::ROOT, base::PACKAGE).unwrap();
        document.commit(verbund::ROOT, false).unwrap();
        drop(document);
        touch(disk.data());
    }
}
#[test]
fn broken_words() {
    let mut random = Random(7);
    let mut database = Database::open(Disk::new(include_bytes!("../pruef/abfragen.msi").to_vec()), "", Mode::Read).unwrap();
    let parts = ["SELECT", "*", "FROM", "`File`", "`Component`", "WHERE", "`Size`", "=", "<", ">", "'a'", "5", "?", "AND", "OR", "(", ")", ",", "`", "'", "ä", "NOT", "IS", "NULL", "[", "]", "{", "}", "[1]", "~", "\\", "\"", "$x", "-", ".", "INSERT", "INTO",
        "VALUES", "UPDATE", "SET", "CREATE", "TABLE", "CHAR", "SHORT", "PRIMARY", "KEY", "ORDER", "BY", "DELETE", "DISTINCT"];
    for _ in 0..200_000 {
        let text: String = (0..random.next(14)).map(|_| format!("{}{}", parts[random.next(parts.len())], ["", " "][random.next(2)])).collect();
        run(&mut database, &text);
        condition::check(&text, &Known);
        format::text(&text, Some(&Record::of(vec![Field::text(&text)])), &format::Nothing);
    }
    for part in ["[", "{", "{{", "[1]", "{[1]", "[\\", "}", "{{}", "[{"] {
        format::text(&part.repeat(100_000), None, &format::Nothing);
        condition::check(&part.repeat(100_000), &Known);
    }
    format::text(&("[".repeat(20_000) + &"]".repeat(20_000)), None, &format::Nothing);
}
#[test]
fn text_files() {
    let mut database = Database::open(Disk::new(include_bytes!("../pruef/abfragen.msi").to_vec()), "", Mode::Read).unwrap();
    database.set_page(1252);
    let mut new = Database::new("", Mode::Transact);
    for name in ["File", "Lang", "FC", "_ForceCodepage"] {
        let (data, _) = exchange::export(&mut database, name).unwrap();
        exchange::import(&mut new, &data, &mut |_| None).unwrap();
        if name != "_ForceCodepage" {
            let line = format!("SELECT * FROM `{name}`");
            let (mut left, mut right) = (run(&mut new, &line), run(&mut database, &line));
            left.sort();
            right.sort();
            assert_eq!(left, right);
        }
    }
    assert_eq!(new.page(), 1252);
}

#[test]
fn transforms() {
    let read = |data: &[u8]| Database::open(Disk::new(data.to_vec()), "", Mode::Transact).unwrap();
    let (old, new) = (include_bytes!("../pruef/alt.msi"), include_bytes!("../pruef/neu.msi"));
    let windows = read(include_bytes!("../pruef/neu.mst"));
    let wanted = transform::dump(&mut read(new));
    // Die von Windows
    let mut database = read(old);
    assert_eq!(transform::fits(&mut database, &windows), Some(0x1f));
    transform::apply(&mut database, &windows, 0).unwrap();
    assert_eq!(transform::dump(&mut database), wanted);
    // Sie passt nur zu einer Fassung bis 1.2.3, und noch einmal geht sie nur, wenn die Fehler nicht zählen.
    assert_eq!(transform::apply(&mut database, &windows, 0).unwrap_err().number, 2252);
    transform::apply(&mut database, &windows, 0x1f).unwrap();
    assert_eq!(transform::dump(&mut database), wanted);
    // Die eigene
    let disk = Disk::new(Vec::new());
    assert!(transform::generate(&mut read(new), &mut read(old), Some(disk.clone())).unwrap());
    let mut own = Database::open(disk.clone(), "", Mode::Transact).unwrap();
    transform::describe(&mut read(new), &mut read(old), &mut own, 0x1f, 0x823).unwrap();
    let (left, right) = (summary::Summary::of(&own), summary::Summary::of(&windows));
    for id in [7, 8, 9, 14, 16] {
        assert_eq!(left.get(id), right.get(id), "{id}");
    }
    // Damit liest `pruefen.py` das Ergebnis mit dem echten Windows.
    if let Ok(folder) = std::env::var("MSI_ZIEL") {
        own.commit().unwrap();
        std::fs::write(format!("{folder}/eigen.mst"), disk.data()).unwrap();
        let disk = Disk::new(Vec::new());
        let mut database = read(old);
        database.save_as(disk.clone(), Size::Large).unwrap();
        run(&mut database, "INSERT INTO `T` (`K`,`N`) VALUES ('x',1)");
        run(&mut database, "DELETE FROM `T` WHERE `K`='x'");
        database.commit().unwrap();
        std::fs::write(format!("{folder}/eigen.msi"), disk.data()).unwrap();
    }
    let mut database = read(old);
    transform::apply(&mut database, &own, 0).unwrap();
    assert_eq!(transform::dump(&mut database), wanted);
    assert!(!transform::generate(&mut read(new), &mut read(new), None).unwrap());
    // Zusammenführen: Aus `alt` kommt nur zurück, was `neu` fehlt.
    let mut database = Database::new("", Mode::Transact);
    assert!(transform::merge(&mut database, &mut read(old)).unwrap().is_empty());
    assert_eq!(transform::dump(&mut database), transform::dump(&mut read(old)));
}
#[test]
fn broken_transforms() {
    let mut random = Random(99);
    let good = include_bytes!("../pruef/neu.mst");
    for _ in 0..2000 {
        let mut data = good.to_vec();
        for _ in 0..=random.next(8) {
            let at = random.next(data.len());
            data[at] = random.next(256) as u8;
        }
        let Ok(broken) = Database::open(Disk::new(data), "", Mode::Read) else { continue };
        let mut database = Database::open(Disk::new(include_bytes!("../pruef/alt.msi").to_vec()), "", Mode::Transact).unwrap();
        transform::fits(&mut database, &broken);
        let _ = transform::apply(&mut database, &broken, 0x3f);
        let _ = database.commit();
    }
}
