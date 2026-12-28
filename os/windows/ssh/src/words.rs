// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Befehlszeile in Wörtern, für `ssh`, `scp` und `curl`
use alloc::{string::String, vec::Vec};

/// Zerlegt die Befehlszeile wie `CommandLineToArgvW`, ohne den Namen des Programms.
pub fn words(line: &str) -> Vec<String> {
    let rest = match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map_or("", |(_, rest)| rest),
        None => line.split_once([' ', '\t']).map_or("", |(_, rest)| rest),
    };
    let (mut all, mut word, mut quoted, mut slashes) = (Vec::new(), None::<String>, false, 0);
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        let count = core::mem::take(&mut slashes);
        if count > 0 {
            // Vor einem Anführungszeichen zählen je zwei als einer, ein übriger nimmt ihm die Bedeutung.
            word.get_or_insert_default().extend(core::iter::repeat_n('\\', if c == '"' { count / 2 } else { count }));
        }
        match c {
            '"' if count % 2 == 1 => word.get_or_insert_default().push('"'),
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                word.get_or_insert_default().push('"');
            }
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            ' ' | '\t' if !quoted => all.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    if slashes > 0 {
        word.get_or_insert_default().extend(core::iter::repeat_n('\\', slashes));
    }
    all.extend(word);
    all
}
