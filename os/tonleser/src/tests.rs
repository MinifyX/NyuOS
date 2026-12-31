// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::{eprintln, fs, vec::Vec};

fn all(data: &[u8]) -> Option<(Reading, Vec<Pair>)> {
    let mut source = open(data)?;
    let mut out = Vec::new();
    while source.more(&mut out) {}
    Some((source.about(), out))
}
/// Vergleicht echte Dateien aus `TON_EIN` mit dem, was ffmpeg daraus macht (`NAME.f32`, zwei Kanäle).
#[test]
fn like_others() {
    let Ok(folder) = std::env::var("TON_EIN") else { return };
    let mut bad = Vec::new();
    for file in fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()) {
        let other = file.with_extension(std::format!("{}.f32", file.extension().unwrap_or_default().to_string_lossy()));
        let (Ok(data), Ok(right)) = (fs::read(&file), fs::read(&other)) else { continue };
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let right: Vec<Pair> = right.chunks_exact(8).map(|all| [f32::from_le_bytes(all[..4].try_into().unwrap()), f32::from_le_bytes(all[4..].try_into().unwrap())]).collect();
        let begin = std::time::Instant::now();
        let Some((about, own)) = all(&data) else {
            bad.push(std::format!("{name}: nicht gelesen"));
            continue;
        };
        let took = begin.elapsed();
        let far = |own: &[Pair], right: &[Pair]| {
            let (mut wrong, mut loud, mut most) = (0.0f64, 1e-9f64, 0.0f32);
            for (a, b) in own.iter().zip(right) {
                for side in 0..2 {
                    wrong += f64::from(a[side] - b[side]).powi(2);
                    loud += f64::from(b[side]).powi(2);
                    most = most.max((a[side] - b[side]).abs());
                }
            }
            (10.0 * (wrong / loud).max(1e-20).log10(), most)
        };
        let (level, most) = far(&own, &right);
        eprintln!("{name}: {about:?}, {} statt {} Paare, Fehler {level:.0} dB, höchstens {most:.5}, {took:?}", own.len(), right.len());
        if level > -60.0 || own.len() != right.len() || about.length != own.len() as u64 {
            bad.push(name.clone());
        }
        // Springen führt zu denselben Paaren.
        let mut source = open(&data).unwrap();
        for part in [3u64, 1, 2, 0] {
            let to = about.length * part / 4 + 77 * part;
            source.seek(to);
            let mut out = Vec::new();
            while out.len() < 6000 && source.more(&mut out) {}
            let level = far(&out[2000.min(out.len())..], &own[(to as usize + 2000).min(own.len())..]).0;
            // Sprache in Opus erinnert sich bei reinen Tönen sehr lange, da bleibt ein leiser Rest.
            if out.is_empty() || level > if name.ends_with(".opus") { -45.0 } else { -60.0 } {
                bad.push(std::format!("{name}: Sprung nach {to}: {level:.0} dB, {} Paare", out.len()));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn dump() {
    let Ok(file) = std::env::var("TON_AUS") else { return };
    let (_, own) = all(&fs::read(&file).unwrap()).unwrap();
    fs::write(std::format!("{file}.own"), own.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
}
/// Zahlen, die jedes Mal gleich zufällig sind
struct Dice(u64);
impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % below
    }
}
/// Rauschen statt Opus: Es darf klingen, wie es will, aber nie abstürzen, und die Länge steht im ersten Byte.
#[test]
fn opus_noise() {
    let mut dice = Dice(0x1234_5678_9abc_def1);
    for (channels, map) in [(1u8, std::vec![0]), (2, std::vec![0]), (6, std::vec![1, 4, 2, 0, 4, 1, 2, 3, 5])] {
        let mut head = std::vec![1, channels, 0, 0, 0x80, 0xbb, 0, 0, 0, 0];
        head.extend(map);
        let mut opus = opus::Opus::new(&head).unwrap();
        for _ in 0..4000 {
            let data: Vec<u8> = (0..1 + dice.roll(200)).map(|_| dice.roll(256) as u8).collect();
            let mut out = Vec::new();
            ogg::Codec::packet(&mut opus, &data, &mut out);
            assert!(out.len() <= 5760 && out.len() % 120 == 0);
            assert!(out.iter().flatten().all(|value| value.is_finite()), "{:?}", &data[..data.len().min(8)]);
        }
    }
}
/// Echte Dateien aus `TON_EIN`, in denen ein paar Bytes nicht stimmen oder das Ende fehlt
#[test]
fn torn() {
    let Ok(folder) = std::env::var("TON_EIN") else { return };
    let mut dice = Dice(77);
    for file in fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()).filter(|file| !file.to_string_lossy().ends_with(".f32")) {
        let Ok(mut data) = fs::read(&file) else { continue };
        data.truncate(200_000);
        for round in 0..12 {
            let mut data = data.clone();
            data.truncate(1 + dice.roll(data.len()));
            for _ in 0..1 << (round % 10) {
                let at = dice.roll(if round % 3 == 0 { data.len().min(4000) } else { data.len() });
                data[at] = dice.roll(256) as u8;
            }
            let _ = tags(&data);
            let Some(mut source) = open(&data) else { continue };
            let mut out = Vec::new();
            source.more(&mut out);
            source.seek(dice.roll(300_000) as u64);
            while out.len() < 3_000_000 && source.more(&mut out) {}
        }
    }
}
/// Eine Wave-Datei mit sechs Kanälen: Der Mittelkanal kommt auf beiden Seiten gleich an, links nur links.
#[test]
fn many_channels() {
    let file = |loud: usize| {
        let mut data = Vec::from(*b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x06\0\x80\xbb\0\0\0\xca\x08\0\x0c\0\x10\0data");
        data.extend((12u32 * 100).to_le_bytes());
        for _ in 0..100 {
            (0..6).for_each(|channel| data.extend((if channel == loud { 16384i16 } else { 0 }).to_le_bytes()));
        }
        data
    };
    let (about, left) = all(&file(0)).unwrap();
    assert_eq!((about.rate, about.channels, about.length), (48000, 6, 100));
    assert!(left[50][0] > 0.1 && left[50][1] == 0.0);
    let middle = all(&file(2)).unwrap().1[50];
    assert!(middle[0] > 0.1 && middle[0] == middle[1]);
}
/// Aus Anfang und Ende kommt fast dieselbe Länge heraus wie aus der ganzen Datei.
#[test]
fn glances() {
    let Ok(folder) = std::env::var("TON_EIN") else { return };
    for file in std::fs::read_dir(folder).unwrap().flatten() {
        let data = std::fs::read(file.path()).unwrap();
        let Some((about, _)) = all(&data) else { continue };
        let (front, back) = (&data[..data.len().min(64 << 10)], &data[data.len().saturating_sub(16 << 10)..]);
        let (tags, seconds) = crate::glance(front, back, data.len() as u64).unwrap_or_else(|| panic!("{:?}", file.path()));
        let whole = about.length as f64 / f64::from(about.rate);
        let wrong = (seconds - whole).abs() / whole.max(0.1);
        std::println!("{:?} {seconds:.2} {whole:.2}", file.file_name());
        assert!(wrong < 0.12, "{:?}: {seconds} statt {whole}", file.path());
        assert!(tags.title == crate::tags(&data).title);
    }
}
