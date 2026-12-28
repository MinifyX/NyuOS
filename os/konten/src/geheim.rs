// SPDX-License-Identifier: GPL-2.0-or-later
//! Sieht ein Text nach Kennwort, Schlüssel oder Token aus? Dann steht er im Verlauf der Zwischenablage nur verdeckt.
//!
//! Sicher wissen kann das niemand. Im Zweifel verdeckt es zu viel, ein Klick zeigt es wieder. E-Mail-Adressen, gewöhnliche
//! Adressen, Pfade und Dateinamen bleiben lesbar.

/// Länger schaut niemand hin.
const MOST: usize = 16 * 1024;

/// So fangen Schlüssel bekannter Dienste an.
const PREFIXES: [&str; 22] = ["sk-", "sk_live_", "sk_test_", "rk_live_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "glpat-", "xoxb-", "xoxp-", "xapp-",
    "AKIA", "ASIA", "AIza", "npm_", "pypi-", "hf_", "dckr_pat_", "SG."];
/// Dahinter steht mit `:` oder `=` etwas, das niemand sehen soll.
const NAMES: [&str; 18] = ["passwort", "kennwort", "password", "passwd", "passphrase", "pwd", "pin", "secret", "geheimnis", "token", "api key", "apikey", "api_key", "api-key",
    "access_key", "client_secret", "private_key", "authorization"];

pub fn is_secret(text: &str) -> bool {
    let end = text.char_indices().nth(MOST).map_or(text.len(), |(at, _)| at);
    let text = text[..end].trim();
    if text.contains("PRIVATE KEY-----") || text.contains("PRIVATE KEY BLOCK-----") {
        return true;
    }
    if text.lines().any(names_one) {
        return true;
    }
    !text.contains(char::is_whitespace) && is_secret_word(text)
}

/// „Kennwort: abc“, auch mitten in einer Zeile
fn names_one(line: &str) -> bool {
    let lower = line.to_lowercase();
    NAMES.iter().any(|name| lower.match_indices(name).any(|(at, _)| {
        // „Spinnen: acht“ ist keine PIN.
        let begins = !lower[..at].chars().next_back().is_some_and(char::is_alphanumeric);
        let rest = lower[at + name.len()..].trim_start_matches(['"', '\'', ' ']);
        begins && rest.strip_prefix([':', '=']).map(|value| value.trim_matches(['"', '\'', ' ', ',', ';'])).is_some_and(|value| !value.is_empty())
    }))
}

fn is_secret_word(word: &str) -> bool {
    let length = word.chars().count();
    if PREFIXES.iter().any(|prefix| word.starts_with(prefix)) && length >= 16 || is_web_token(word) {
        return true;
    }
    if let Some((_, rest)) = word.split_once("://") {
        // name:kennwort@server
        return rest.split('/').next().and_then(|place| place.rsplit_once('@')).is_some_and(|(who, _)| who.contains(':'))
            || ["token=", "key=", "secret=", "password=", "sig=", "signature="].iter().any(|name| rest.to_lowercase().contains(name));
    }
    if !(8..=512).contains(&length) || is_mail(word) || is_id(word) || is_place(word) {
        return false;
    }
    let has = |test: fn(char) -> bool| word.chars().any(test);
    let (small, large, digit) = (has(char::is_lowercase), has(char::is_uppercase), has(|c| c.is_ascii_digit()));
    let symbol = has(|c| !c.is_alphanumeric());
    let letters = small || large;
    // Lange Folgen aus Buchstaben und Ziffern sind fast immer Schlüssel, kürzere nur, wenn sie bunt gemischt sind.
    letters && digit && (length >= 20 || symbol || small && large) || small && large && has(|c| !c.is_alphanumeric() && !"-_.,:;!?()/'’".contains(c))
}
/// Drei Teile mit Punkten, der erste ist verpacktes JSON.
fn is_web_token(word: &str) -> bool {
    word.starts_with("eyJ") && word.split('.').count() == 3 && word.split('.').all(|part| part.chars().all(|c| c.is_ascii_alphanumeric() || "-_=".contains(c)))
}
fn is_mail(word: &str) -> bool {
    let word = word.trim_start_matches("mailto:").trim_matches(['<', '>', ',', ';']);
    word.split_once('@').is_some_and(|(name, place)| {
        !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || ".!#$%&'*+-/=?^_`{|}~".contains(c))
            && place.contains('.') && place.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '-'))
            && place.rsplit('.').next().is_some_and(|last| last.chars().count() > 1 && last.chars().all(char::is_alphabetic))
    })
}
/// Kennung aus 8-4-4-4-12 Hexziffern, oder eine Adresse aus dem Netz
fn is_id(word: &str) -> bool {
    let word = word.trim_matches(['{', '}']);
    if word.matches(':').count() > 1 && word.chars().all(|c| ":.%/".contains(c) || c.is_ascii_hexdigit()) {
        return true;
    }
    word.split('-').map(str::len).eq([8, 4, 4, 4, 12]) && word.chars().all(|c| c == '-' || c.is_ascii_hexdigit())
}
/// Pfad, Dateiname, Adresse ohne Protokoll oder Versionsnummer
fn is_place(word: &str) -> bool {
    let plain = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || "-_ .()+~%".contains(c));
    let parts = |cut: char| word.split(cut).filter(|part| !part.is_empty()).count();
    let path = word.contains(":\\") || word.starts_with(['/', '.', '\\', '~', '%']) || parts('/') > 1 && word.len() < 200 || parts('\\') > 1;
    let rest: &str = word.split_once(":\\").map_or(word, |(_, rest)| rest);
    if path && rest.split(['/', '\\']).all(|part| part.is_empty() || plain(part)) {
        return true;
    }
    // Endung mit höchstens fünf Zeichen, wenigstens ein Buchstabe
    word.rsplit_once('.').is_some_and(|(name, ending)| plain(name) && (1..=5).contains(&ending.len()) && ending.chars().all(|c| c.is_ascii_alphanumeric())
        && (ending.contains(|c: char| c.is_ascii_alphabetic()) || name.chars().all(|c| c.is_ascii_digit() || "v.".contains(c))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden() {
        for text in ["Tr0ub4dor&3", "  hunter2A!  ", "Sommer2024!", "correcthorse9Battery", "ghp_abcdefghijklmnopqrstuvwxyz0123456789", "sk-proj-abcdefgh12345678",
            "AKIAIOSFODNN7EXAMPLE", "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXI", "da39a3ee5e6b4b0d3255bfef95601890afd80709", "-----BEGIN OPENSSH PRIVATE KEY-----\nabc",
            "Benutzer: mia\nKennwort: abc", "password=geheim", "\"api_key\": \"x1\",", "PIN: 1234", "https://mia:geheim@example.com/", "https://example.com/?token=abc", "Abc$defgh"] {
            assert!(is_secret(text), "{text}");
        }
    }
    #[test]
    fn readable() {
        for text in ["", "Hallo", "Hallo Welt, wie geht es dir heute?", "mia@example.com", "mia.muster+post2@mail.example.com", "<Mia2@Example.com>", "https://example.com/seite?id=12", "example.com/Seite2",
            r"C:\Benutzer\Mia\Bild 2024.png", r"C:\Programme\7zip\7zFM.exe", "/usr/bin/python3", "Rechnung-2024.pdf", "IMG_20241223.JPG", "1.96.0", "v2.9.2", "23.12.2026", "+49 30 123456",
            "0301234567890", "550e8400-e29b-41d4-a716-446655440000", "{550E8400-E29B-41D4-A716-446655440000}", "Donaudampfschiff", "NyuOS-Design", "Spinnen: acht", "Das Kennwort habe ich vergessen",
            "Kennwort:", "192.0.2.1", "2001:db8::1", "Guten-Morgen!"] {
            assert!(!is_secret(text), "{text}");
        }
    }
    #[test]
    fn anything() {
        let mut seed = 1u32;
        let letters: Vec<char> = "aZ9 :=/\\.@-_\n\"ä€{}passwort://eyJ".chars().collect();
        for _ in 0..100_000 {
            let text: String = (0..seed % 24).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); letters[(seed >> 8) as usize % letters.len()] }).collect();
            seed = seed.wrapping_add(1);
            is_secret(&text);
        }
        is_secret(&"ä".repeat(100_000));
    }
}
