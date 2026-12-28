// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie ein Programm heißt: aus den Angaben in der Datei, sonst nach der Datei. Die Angaben schreiben Fremde, für wahr hält sie niemand.
//!
//! Prüfen: `rustc --edition 2021 --test names.rs && ./names`
extern crate alloc;
use alloc::{format, string::String};

pub fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}
/// Dateiname ohne Endung, vorn groß
fn plain(path: &str) -> String {
    let file = file_name(path);
    let bare = file.get(..file.len().saturating_sub(4)).filter(|bare| !bare.is_empty() && file[bare.len()..].eq_ignore_ascii_case(".exe")).unwrap_or(file);
    let mut chars = bare.chars();
    chars.next().map_or(String::new(), |first| first.to_uppercase().chain(chars).collect())
}
/// Namen schreiben Fremde. Unsichtbares und alles, was die Schreibrichtung ändert, gäbe sonst einen anderen vor.
pub fn cleaned(text: &str) -> Option<String> {
    let hidden = |c: char| c.is_control() || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e000}'..='\u{f8ff}');
    let text: String = text.chars().filter(|&c| !hidden(c)).take(200).collect();
    Some(text.trim()).filter(|text| !text.is_empty()).map(String::from)
}
pub fn is_setup(name: &str) -> bool {
    let name = name.to_lowercase();
    ["setup", "install"].iter().any(|word| name.contains(word))
}
/// Sagt der Name nur, dass etwas installiert wird, aber nicht was?
fn is_vague(name: &str) -> bool {
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty())
        .all(|word| matches!(word, "setup" | "install" | "installer" | "installation" | "uninstall" | "program" | "programm" | "application" | "wizard" | "bootstrapper"
            | "installationsprogramm" | "stub" | "file" | "sfx" | "the" | "exe" | "x64" | "x86" | "64" | "32") || word.chars().all(|c| c.is_ascii_digit()))
}
/// Kurzer Name aus den Angaben, wie im Startmenü. Aus „setup.exe“ wird, was es installiert.
pub fn pick(path: &str, product: Option<String>, about: Option<String>) -> String {
    let file = plain(path);
    if !is_vague(&file) {
        if let Some(start) = product.as_deref().and_then(|product| product.get(..file.len())).filter(|start| start.eq_ignore_ascii_case(&file)) {
            return start.into();
        }
    }
    let short = |name: &String| name.chars().count() <= 32 && !is_vague(name);
    if let Some(about) = about.filter(short) {
        // Für welchen Prozessor es gebaut ist, will hier niemand wissen.
        return ["(x86)", "(x64)", "(32-bit)", "(64-bit)"].iter().find_map(|end| about.strip_suffix(end)).unwrap_or(&about).trim_end().into();
    }
    // Sonst ist das Produkt oft eine ganze Sammlung, zu der noch andere Programme gehören.
    match product.filter(|product| is_setup(&file) && short(product)) {
        Some(product) if !is_setup(&product) => format!("{product}-Installation"),
        Some(product) => product,
        None if is_vague(&file) => file_name(path).into(),
        None => file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let some = |text: &str| Some(String::from(text)).filter(|text| !text.is_empty());
        for (path, product, about, wanted) in [
            (r"C:\Programme\npp\notepad++.exe", "Notepad++", "Notepad++ : a free (GPL) source code editor", "Notepad++"),
            (r"C:\Programme\7zip\7zFM.exe", "7-Zip", "7-Zip File Manager", "7-Zip File Manager"),
            (r"C:\x\setup.exe", "Vivaldi", "Setup", "Vivaldi-Installation"),
            (r"C:\x\setup.exe", "Vivaldi", "Vivaldi Installer", "Vivaldi Installer"),
            (r"C:\x\ChromeSetup.exe", "Google Installer", "Google Installer (x86)", "Google Installer"),
            (r"C:\x\Setup.exe", "Setup Factory", "", "Setup Factory"),
            (r"C:\x\setup.exe", "", "Setup/Uninstall", "setup.exe"),
            (r"C:\x\ChromeSetup.exe", "Chrome", "", "Chrome-Installation"),
            (r"C:\x\hallo.exe", "", "", "Hallo"),
            (r"C:\x\hallo.exe", "", "Ein Satz, der viel zu lang ist, um ein Name zu sein", "Hallo"),
            (r"C:\x\ä.exe", "a", "", "Ä"), (r"C:\x\ohne", "", "", "Ohne"), (r"C:\x\.exe", "", "", ".exe"),
        ] {
            assert_eq!(pick(path, some(product), some(about)), wanted, "{path} {product} {about}");
        }
    }
    #[test]
    fn foreign() {
        assert_eq!(cleaned(" Fire\u{202e}fox\n\0").as_deref(), Some("Firefox"));
        assert_eq!(cleaned("\u{200b} \t"), None);
    }
}
