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
            if out.is_empty() || level > -60.0 {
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
