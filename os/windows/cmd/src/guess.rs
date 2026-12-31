// SPDX-License-Identifier: GPL-2.0-or-later
//! „Meintest du …?“ nach einem Tippfehler. Nichts davon läuft von selbst, und was löscht oder überschreibt, muss man noch einmal hinschreiben.
use alloc::{format, string::String, vec, vec::Vec};

/// Diese Befehle löschen, überschreiben, beenden oder ändern etwas, das sich nicht einfach zurückholen lässt.
const HARSH: &[&str] = &["del", "erase", "rm", "rd", "rmdir", "move", "mv", "copy", "cp", "ren", "rename", "robocopy", "xcopy", "format", "diskpart", "reg", "sc", "icacls", "takeown", "rechte", "schtasks",
    "shutdown", "ausschalten", "neustart", "reboot", "abmelden", "logoff", "taskkill", "beenden", "pakete", "msiexec", "admin", "runas", "powershell", "pwsh"];

/// Wie viele Zeichen man ändern, einfügen, weglassen oder mit dem Nachbarn tauschen muss. Mehr als `most` ist `None`.
fn distance(from: &[char], to: &[char], most: usize) -> Option<usize> {
    if from.len().abs_diff(to.len()) > most {
        return None;
    }
    let wide = to.len() + 1;
    let mut table = vec![0usize; (from.len() + 1) * wide];
    for down in 0..=from.len() {
        for across in 0..wide {
            table[down * wide + across] = if down == 0 || across == 0 {
                down + across
            } else {
                let same = from[down - 1] == to[across - 1];
                let mut best = (table[(down - 1) * wide + across] + 1).min(table[down * wide + across - 1] + 1).min(table[(down - 1) * wide + across - 1] + usize::from(!same));
                if down > 1 && across > 1 && from[down - 1] == to[across - 2] && from[down - 2] == to[across - 1] {
                    best = best.min(table[(down - 2) * wide + across - 2] + 1);
                }
                best
            };
        }
    }
    table.last().copied().filter(|&found| found <= most)
}
/// Der Name, der dem getippten am nächsten kommt. Bei Gleichstand gewinnt der frühere.
pub fn nearest<'a>(typed: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let typed: Vec<char> = typed.to_lowercase().chars().collect();
    // Bei zwei Zeichen passt fast alles, da zählt nur Vertauschtes.
    let most = match typed.len() {
        0 | 1 => return None,
        2..=4 => 1,
        5..=8 => 2,
        _ => 3,
    };
    let mut best: Option<(usize, &str)> = None;
    for name in names {
        let own: Vec<char> = name.to_lowercase().chars().collect();
        if typed.len() == 2 && !(own.len() == 2 && own[0] == typed[1] && own[1] == typed[0]) {
            continue;
        }
        let Some(found) = distance(&typed, &own, most) else { continue };
        // Am Anfang vertippt man sich selten.
        let found = found * 2 + usize::from(own.first() != typed.first());
        if found > 0 && best.is_none_or(|(old, _)| found < old) {
            best = Some((found, name));
        }
    }
    best.map(|(_, name)| name)
}
/// Die getippte Zeile mit dem richtigen Namen. `None`: Darin steckt mehr als ein einfacher Befehl, oder er gehört zu denen, die etwas kaputt machen können.
pub fn repaired(line: &str, wrong: &str, right: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix(wrong)?;
    let simple = !rest.contains(['&', '|', '<', '>', '(', ')', '^']) && rest.chars().next().is_none_or(|c| c == ' ' || c == '/' || c == '\t');
    (simple && !HARSH.contains(&&right.to_lowercase()[..])).then(|| format!("{right}{rest}"))
}

#[cfg(test)]
mod test {
    use super::*;
    const NAMES: [&str; 9] = ["dir", "del", "ls", "cd", "git", "ping", "ipconfig", "tasklist", "shutdown"];
    fn near(typed: &str) -> Option<&'static str> {
        nearest(typed, NAMES.into_iter())
    }
    #[test]
    fn names() {
        assert_eq!(near("gti"), Some("git"));
        assert_eq!(near("dri"), Some("dir"));
        assert_eq!(near("sl"), Some("ls"));
        assert_eq!(near("ab"), None);
        assert_eq!(near("x"), None);
        assert_eq!(near("ipcofnig"), Some("ipconfig"));
        assert_eq!(near("IPCONFG"), Some("ipconfig"));
        assert_eq!(near("taskliste"), Some("tasklist"));
        assert_eq!(near("firefox"), None);
        assert_eq!(near("dem"), Some("del"));
    }
    #[test]
    fn lines() {
        assert_eq!(repaired("  gti status \"a b\"", "gti", "git").as_deref(), Some("git status \"a b\""));
        assert_eq!(repaired("dri/b", "dri", "dir").as_deref(), Some("dir/b"));
        assert_eq!(repaired("dle a.txt", "dle", "del"), None);
        assert_eq!(repaired("gti log > x.txt", "gti", "git"), None);
        assert_eq!(repaired("dir & gti", "gti", "git"), None);
        assert_eq!(repaired("gti", "gti", "git").as_deref(), Some("git"));
    }
}
