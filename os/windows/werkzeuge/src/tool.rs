// SPDX-License-Identifier: GPL-2.0-or-later
//! Was alle brauchen: Angaben zerlegen, schreiben, Muster vergleichen
use crate::{files, lines, registry, services, sys, system, tasks};
use alloc::{format, string::{String, ToString}, vec::Vec};

/// Eine Angabe. Stand sie in Anführungszeichen, ist sie nie ein Schalter.
#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub quoted: bool,
}
impl Word {
    /// Name eines Schalters, klein und ohne `/`
    pub fn switch(&self) -> Option<String> {
        self.text.strip_prefix('/').filter(|_| !self.quoted).map(str::to_lowercase)
    }
}
pub type Work = Option<i32>;

pub fn say(text: &str) -> bool {
    sys::write(1, text, false)
}
pub fn complain(text: &str) {
    sys::write(2, &format!("{text}\r\n"), false);
}
/// Meldet einen Fehler und liefert die Endzahl.
pub fn fail(text: &str, code: i32) -> Work {
    complain(text);
    Some(code)
}
/// Zerlegt wie die C-Bibliothek: `\"` ist ein Zeichen, `"` hält zusammen.
pub fn words(line: &str) -> Vec<Word> {
    let (mut all, mut signs) = (Vec::new(), line.chars().peekable());
    loop {
        while signs.next_if(|c| matches!(c, ' ' | '\t')).is_some() {}
        if signs.peek().is_none() {
            return all;
        }
        let mut word = Word { text: String::new(), quoted: signs.peek() == Some(&'"') };
        let mut inside = false;
        while let Some(c) = signs.next_if(|c| inside || !matches!(c, ' ' | '\t')) {
            match c {
                '\\' if signs.peek() == Some(&'"') => word.text.extend(signs.next()),
                '"' => inside = !inside,
                c => word.text.push(c),
            }
        }
        all.push(word);
    }
}
/// Passt der Name zum Muster? `*` steht für beliebig viele, `?` für ein Zeichen. Groß und klein ist egal.
pub fn matches(name: &str, pattern: &str) -> bool {
    fn fits(name: &[char], pattern: &[char]) -> bool {
        match pattern {
            [] => name.is_empty(),
            ['*', rest @ ..] => (0..=name.len()).any(|at| fits(&name[at..], rest)),
            ['?', rest @ ..] => !name.is_empty() && fits(&name[1..], rest),
            [c, rest @ ..] => name.first() == Some(c) && fits(&name[1..], rest),
        }
    }
    let list = |text: &str| text.to_lowercase().chars().collect::<Vec<_>>();
    fits(&list(name), &list(pattern))
}
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (at, c) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            text.push('.');
        }
        text.push(c);
    }
    text
}

pub const TOOLS: [(&str, fn(&[Word]) -> Work, &str); 18] = [
    ("attrib", files::attrib, "attrib [+r | -r] [+a | -a] [+s | -s] [+h | -h] [DATEI] [/s] [/d]\r\nZeigt oder ändert Merkmale: r schreibgeschützt, a geändert, s System, h versteckt."),
    ("find", lines::find, "find [/v] [/c] [/n] [/i] \"TEXT\" [DATEI …]\r\nZeigt Zeilen mit diesem Text. /v ohne ihn, /c nur zählen, /n mit Nummer, /i Groß und klein egal."),
    ("findstr", lines::findstr, "findstr [/b] [/e] [/l | /r] [/s] [/i] [/x] [/v] [/n] [/m] [/o] [/c:TEXT] [/g:DATEI] TEXTE [DATEI …]\r\nZeigt Zeilen, die zu einem der Muster passen. Wörter trennt ein Leerzeichen, /c: nimmt alles als ein Muster."),
    ("hostname", system::hostname, "hostname\r\nZeigt den Namen dieses PCs."),
    ("more", lines::more, "more [+ZEILE] [DATEI …]\r\nZeigt Text Seite für Seite."),
    ("net", services::net, "net start [DIENST]\r\nnet stop DIENST\r\nZeigt, startet oder beendet Dienste.\r\n\r\n\
        net use\r\nnet use [X: | *] \\\\RECHNER\\FREIGABE [KENNWORT | *] [/user:NAME] [/persistent:yes | no]\r\nnet use X: | \\\\RECHNER\\FREIGABE | * /delete [/y]\r\nnet view \\\\RECHNER\r\n\
        Verbindet Ordner auf anderen Rechnern, trennt sie oder zeigt, was es dort gibt. Ein Laufwerk ist nach dem Anmelden wieder da, außer mit /persistent:no."),
    ("reg", registry::reg, "reg query SCHLÜSSEL [/v NAME | /ve] [/s]\r\nreg add SCHLÜSSEL [/v NAME | /ve] [/t ART] [/d INHALT] [/f]\r\nreg delete SCHLÜSSEL [/v NAME | /ve | /va] [/f]\r\nreg import DATEI\r\nreg export SCHLÜSSEL DATEI [/y]"),
    ("sc", services::sc, "sc query | queryex [DIENST] [type= service | driver | all | own | share] [state= active | inactive | all] [group= GRUPPE]\r\n\
        sc create | config DIENST [binPath= PROGRAMM] [type= own | share] [start= auto | delayed-auto | demand | disabled] [error= normal | ignore | severe | critical]\r\n\
        \x20   [depend= DIENST/DIENST] [obj= KONTO] [DisplayName= NAME] [group= GRUPPE]\r\n\
        sc start DIENST [ANGABEN …]\r\nsc stop | pause | continue | interrogate | delete DIENST\r\nsc control DIENST NUMMER\r\n\
        sc description DIENST TEXT\r\nsc failure DIENST reset= SEKUNDEN actions= restart/60000/run/1000 [command= BEFEHL]\r\nsc failureflag DIENST 0 | 1\r\n\
        sc qc | qdescription | qfailure | enumdepend | getdisplayname | getkeyname DIENST"),
    ("schtasks", tasks::schtasks, "schtasks /query [/tn NAME] [/fo table | list | csv] [/nh] [/v] [/xml]\r\n\
        schtasks /create /tn NAME /tr PROGRAMM /sc minute | hourly | daily | weekly | monthly | once | onlogon | onstart | onidle\r\n\
        \x20   [/mo ANZAHL] [/d TAGE] [/st 20:00] [/sd 31.12.2026] [/ru SYSTEM] [/rl limited | highest] [/f]\r\n\
        schtasks /create /tn NAME /xml DATEI [/f]\r\nschtasks /run /tn NAME [/i]\r\nschtasks /end /tn NAME\r\nschtasks /change /tn NAME [/tr PROGRAMM] [/enable | /disable]\r\n\
        schtasks /delete /tn NAME [/f]\r\nZeigt, plant, startet und löscht Aufgaben. /i startet auch, wenn die Bedingungen gerade nicht passen."),
    ("setx", registry::setx, "setx NAME WERT [/m]\r\nsetx NAME /k SCHLÜSSEL\\WERT [/m]\r\nSpeichert eine Umgebungsvariable für dein Konto, mit /m für den ganzen PC. Sie gilt für Programme, die du danach öffnest."),
    ("shutdown", system::shutdown, "shutdown /s | /r | /l [/t SEKUNDEN]\r\nshutdown /a bricht ab. /s aus, /r neu starten, /l abmelden."),
    ("sort", lines::sort, "sort [/r] [/+SPALTE] [/unique] [DATEI] [/o DATEI]\r\nSortiert Zeilen."),
    ("taskkill", system::taskkill, "taskkill [/f] [/t] /pid NUMMER | /im NAME\r\nBeendet Programme. /t auch alles, was sie gestartet haben."),
    ("tasklist", system::tasklist, "tasklist [/fo table | list | csv] [/nh] [/fi \"FILTER\"]\r\nZeigt laufende Programme. Filter: imagename, pid, session, memusage, dazu eq, ne, gt, lt, ge, le."),
    ("timeout", system::timeout, "timeout [/t] SEKUNDEN [/nobreak]\r\nWartet."),
    ("where", files::find, "where [/q] [/r ORDNER] MUSTER …\r\nSucht Dateien im aktuellen Ordner und in Path."),
    ("whoami", system::whoami, "whoami\r\nZeigt, wer angemeldet ist."),
    ("xcopy", files::xcopy, "xcopy QUELLE [ZIEL] [/s] [/e] [/i] [/y] [/q] [/f] [/l] [/h] [/r] [/k] [/d] [/c] [/t] [/u]\r\nKopiert Dateien und ganze Ordner."),
];

pub fn main() -> i32 {
    let path = sys::own_path();
    let name = path.rsplit('\\').next().unwrap_or("").to_lowercase();
    let Some((_, work, about)) = TOOLS.iter().find(|tool| tool.0 == name.trim_end_matches(".exe").trim_end_matches(".com")) else {
        complain("Dieses Programm heißt normalerweise findstr, sort oder ähnlich. Unter diesem Namen tut es nichts.");
        return 1;
    };
    let mut words = words(&sys::command_line());
    words.drain(..1.min(words.len()));
    if words.iter().any(|word| word.text == "/?" && !word.quoted) {
        say(&format!("{about}\r\n"));
        return 0;
    }
    work(&words).unwrap_or_else(|| {
        complain(&format!("So geht es:\r\n{about}"));
        // `find` und `findstr` melden das mit 2, 1 heißt dort „nichts gefunden“.
        if name.starts_with("find") { 2 } else { 1 }
    })
}
