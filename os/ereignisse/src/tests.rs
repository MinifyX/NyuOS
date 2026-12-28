// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn entry(program: &str, text: &str) -> Entry {
    Entry { time: 5, level: ERROR, id: 7, source: "Quelle".into(), program: program.into(), texts: vec![text.into()], ..Entry::default() }
}

#[test]
fn same_after_saving() {
    let hard = Entry { user: "S-1-5-21-1".into(), account: "Mia\\\t".into(), data: vec![0, 0xff, 0x1a], named: true, category: 3,
        texts: vec!["a\tb\r\nc\\n".into(), String::new(), "ü„“🦊".into()], ..entry("p", "") };
    let mut log = Log::new();
    log.add(hard.clone());
    log.add(Entry { texts: vec![], ..hard.clone() });
    let text = write(&log.all());
    assert_eq!(text.lines().count(), 2);
    let again = Log::read(&text);
    assert_eq!(again.all(), log.all());
    assert_eq!(*again.all()[0], Entry { number: 1, ..hard });
}
#[test]
fn damaged_lines_are_left_out() {
    let mut log = Log::new();
    (0..3).for_each(|i| log.add(entry("p", &i.to_string())));
    let text = write(&log.all());
    let lines: Vec<&str> = text.lines().collect();
    let broken = format!("{}\nMüll\n{}\n\n{}\n{}", lines[0], &lines[1][..9], lines[2], lines[0]);
    let numbers: Vec<u32> = Log::read(&broken).all().iter().map(|entry| entry.number).collect();
    assert_eq!(numbers, [1, 3]);
    // Jede denkbare Kürzung und jedes verdrehte Byte übersteht er.
    (0..text.len()).filter(|&at| text.is_char_boundary(at)).for_each(|at| _ = Log::read(&text[..at]));
}
#[test]
fn stays_small() {
    let mut log = Log::new();
    (0..3 * MOST_ENTRIES).for_each(|i| log.add(entry(&(i % 7).to_string(), "x")));
    assert_eq!(log.all().len(), MOST_ENTRIES);
    assert_eq!(log.newest().unwrap().number as usize, 3 * MOST_ENTRIES);
    let large = "y".repeat(MOST_TEXT);
    (0..50).for_each(|_| log.add(entry("groß", &large)));
    assert!(log.bytes <= MOST_BYTES && write(&log.all()).len() <= 2 * MOST_BYTES);
    assert_eq!(log.bytes, log.all().iter().map(|entry| entry.size()).sum());
}
#[test]
fn nobody_pushes_out_others() {
    let mut log = Log::new();
    (0..20).for_each(|_| log.add(entry("leise", "wichtig")));
    (0..5 * MOST_ENTRIES).for_each(|_| log.add(entry("laut", "x")));
    assert_eq!(log.all().iter().filter(|entry| entry.program == "leise").count(), 20);
}
#[test]
fn numbers_go_on() {
    let mut log = Log::new();
    log.add(entry("p", ""));
    log.clear();
    log.add(entry("p", ""));
    assert_eq!(log.all()[0].number, 2);
    log.last = u32::MAX;
    log.add(entry("p", ""));
    assert_eq!((log.all().len(), log.all()[0].number), (1, 1));
}
