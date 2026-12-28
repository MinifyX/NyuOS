import os, sys; sys.path.insert(0,os.environ['USERPROFILE']+'/AppData/Local/Temp/ich')
from ed import ed
F='netz/src/firewall.rs'
ed(F,[
("//! - Nach außen darf ein Programm erst, wenn der Benutzer es erlaubt hat.","//! - Beides gilt je Art des Netzes: privat, Domäne, öffentlich. Welche Art das Netz hat, sagt der Benutzer beim ersten Verbinden.\n//! - Nach außen darf ein Programm erst, wenn der Benutzer es erlaubt hat."),
("use alloc::{string::String, vec::Vec};","use crate::wire::Mac;\nuse alloc::{string::String, vec::Vec};\n\n/// Arten von Netzen, in einer Regel auch mehrere zusammen\npub const PRIVATE: u8 = 1;\npub const DOMAIN: u8 = 2;\npub const PUBLIC: u8 = 4;\npub const EVERYWHERE: u8 = PRIVATE | DOMAIN | PUBLIC;"),
("    pub allowed: bool,\n","    /// In diesen Netzen ist es erlaubt. 0 = nirgends\n    pub nets: u8,\n"),
('const HEAD: &str = "NyuOS Firewall 1";','const HEAD: &str = "NyuOS Firewall 2";\n/// Kannte noch keine Arten von Netzen.\nconst OLD: &str = "NyuOS Firewall 1";'),
("/// Eine Zeile je Regel: `ja` oder `nein`, Prüfsumme, Pfad.","/// Eine Zeile je Regel: `ja`, `nein` oder `ja:` mit der Zahl der erlaubten Netze, Prüfsumme, Pfad."),
('''        out.push_str(if rule.allowed { "ja " } else { "nein " });
''','''        match rule.nets {
            0 => out.push_str("nein "),
            EVERYWHERE => out.push_str("ja "),
            nets => out.push_str(&alloc::format!("ja:{nets} ")),
        }
'''),
('''    if lines.next() != Some(HEAD) {
        return Vec::new();
    }
''','''    let old = match lines.next() {
        Some(HEAD) => false,
        Some(OLD) => true,
        _ => return Vec::new(),
    };
'''),
("        let (allowed, digits, path)","        let (answer, digits, path)"),
('''        let (allowed, incoming) = match allowed {
            "ja" => (true, false),
            "nein" => (false, false),
            "herein-ja" => (true, true),
            "herein-nein" => (false, true),
            _ => return None,
        };
''','''        let (answer, incoming) = answer.strip_prefix("herein-").map_or((answer, false), |rest| (rest, true));
        let nets = match answer {
            // Gefragt war früher nur nach dem eigenen Netz. Unter Fremden gilt das nicht.
            "ja" if old && incoming => PRIVATE | DOMAIN,
            "ja" => EVERYWHERE,
            "nein" => 0,
            _ => answer.strip_prefix("ja:")?.parse().ok().filter(|nets| (1..EVERYWHERE).contains(nets))?,
        };
'''),
("Rule { path: path.into(), hash, allowed, incoming })\n    }).take","Rule { path: path.into(), hash, nets, incoming })\n    }).take"),
('''pub fn decide(rules: &[Rule], path: &str, hash: &[u8; 32], incoming: bool) -> Permission {
    match rules.iter().find(|rule| rule.incoming == incoming && rule.path.to_lowercase() == path.to_lowercase() && rule.hash == *hash) {
        Some(rule) if rule.allowed => Permission::Allowed,
''','''/// `net` ist das Netz, in dem der Rechner gerade steckt.
pub fn decide(rules: &[Rule], path: &str, hash: &[u8; 32], incoming: bool, net: u8) -> Permission {
    match nets_of(rules, path, hash, incoming) {
        Some(nets) if nets & net != 0 => Permission::Allowed,
'''),
('''/// Dieses Programm hat seine Regel gerade gebraucht.''','''/// Wo der Benutzer es erlaubt hat. `None`: noch nie gefragt
pub fn nets_of(rules: &[Rule], path: &str, hash: &[u8; 32], incoming: bool) -> Option<u8> {
    rules.iter().find(|rule| rule.incoming == incoming && rule.path.to_lowercase() == path.to_lowercase() && rule.hash == *hash).map(|rule| rule.nets)
}
/// Dieses Programm hat seine Regel gerade gebraucht.'''),
("new: Option<([u8; 32], bool)>","new: Option<([u8; 32], u8)>"),
("if let Some((hash, allowed)) = new","if let Some((hash, nets)) = new"),
("rules.push(Rule { path: path.into(), hash, allowed, incoming });","rules.push(Rule { path: path.into(), hash, nets: nets & EVERYWHERE, incoming });"),
])
b=open(F,'rb').read(); c=b'\r\n' in b
new='''
/// Ein Netz, dessen Art der Benutzer genannt hat. Erkannt wird es an seinem Router. Den kann jemand nachmachen, wie bei Windows auch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub router: Mac,
    /// `PRIVATE` oder `PUBLIC`
    pub kind: u8,
    pub name: String,
}
/// Mehr merkt er sich nicht, das älteste fällt weg.
pub const MOST_PLACES: usize = 256;
const PLACES: &str = "NyuOS Netze 1";

/// Eine Zeile je Netz: Art, Router, Name
pub fn write_places(places: &[Place]) -> String {
    let mut out = String::from(PLACES);
    out.push('\\n');
    for place in places {
        out.push_str(if place.kind == PRIVATE { "privat " } else { "öffentlich " });
        place.router.iter().for_each(|byte| out.push_str(&alloc::format!("{byte:02x}")));
        out.push_str(&alloc::format!(" {}\\n", place.name));
    }
    out
}
/// Was unverständlich ist, zählt nicht. Dann wird eben wieder gefragt.
pub fn read_places(text: &str) -> Vec<Place> {
    let mut lines = text.lines();
    if lines.next() != Some(PLACES) {
        return Vec::new();
    }
    lines.filter_map(|line| {
        let mut parts = line.splitn(3, ' ');
        let kind = match parts.next()? {
            "privat" => PRIVATE,
            "öffentlich" => PUBLIC,
            _ => return None,
        };
        let number = parts.next().filter(|digits| digits.len() == 12 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()))?;
        let number = u64::from_str_radix(number, 16).ok()?.to_be_bytes();
        let mut router = Mac::default();
        router.copy_from_slice(&number[2..]);
        Some(Place { router, kind, name: parts.next()?.into() })
    }).take(MOST_PLACES).collect()
}
/// Merkt sich die Antwort. Das zuletzt genannte steht am Ende.
pub fn set_place(places: &mut Vec<Place>, new: Place) {
    places.retain(|place| place.router != new.router);
    if places.len() >= MOST_PLACES {
        places.remove(0);
    }
    places.push(new);
}
'''
open(F,'wb').write(b+(new.replace('\n','\r\n') if c else new).encode())

ed('netz/src/dhcp.rs',[
("use alloc::vec::Vec;","use alloc::{string::String, vec::Vec};"),
("    asked: bool,\n}","    asked: bool,\n    /// So nennt der Server das Netz, etwa `fritz.box`. Leer: gar nicht\n    pub name: String,\n}\n/// Der Name kommt von einem Fremden. Mehr als ein gewöhnlicher Name im Netz darf er nicht sein.\nfn name(bytes: &[u8]) -> String {\n    let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());\n    let fits = end <= 40 && bytes[..end].iter().all(|&byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'));\n    bytes[..end].iter().filter(|_| fits).map(|&byte| char::from(byte)).collect()\n}"),
("tries: 0, asked: false }","tries: 0, asked: false, name: String::new() }"),
("out.extend([53, 1, kind, 55, 4, 1, 3, 6, 51]);","out.extend([53, 1, kind, 55, 5, 1, 3, 6, 15, 51]);"),
("let mut rest = &bytes[240..];","let mut called = String::new();\n        let mut rest = &bytes[240..];"),
("                        51 => time = first?,","                        15 => called = name(value),\n                        51 => time = first?,"),
("ip == wanted && server == chosen => self.bind(now, ip, mask, gateway, names, time, server),","ip == wanted && server == chosen => {\n                self.name = called;\n                self.bind(now, ip, mask, gateway, names, time, server)\n            }"),
])
ed('netz/src/stack.rs',[
("    neighbours: Vec<Neighbour>,\n","    neighbours: Vec<Neighbour>,\n    /// Der Router und wo er zu finden ist. Daran erkennt man das Netz wieder.\n    router: Option<(u128, Mac)>,\n"),
("sockets: Vec::new(), neighbours: Vec::new(),\n","sockets: Vec::new(), neighbours: Vec::new(), router: None,\n"),
('''    pub fn names6(&self)''','''    /// Woran sich dieses Netz erkennen lässt: der Router, und wie es sich nennt. `None`: noch nicht zu sagen, oder es gibt keinen.
    pub fn place(&mut self, now: u64) -> Option<(Mac, &str)> {
        let four = self.config.map_or(0, |config| config.gateway);
        let ip = match self.config6().gateway {
            _ if four != 0 => v4(four),
            // Am Anfang ist IPv6 oft schneller. Kommt noch eine Adresse über IPv4, zählt deren Router.
            0 => return None,
            _ if self.config.is_none() && self.dhcp.is_some() && now < self.line_since + PATIENCE => return None,
            ip => ip,
        };
        if self.router.is_none_or(|router| router.0 != ip) {
            match self.neighbours.iter().find(|neighbour| neighbour.ip == ip) {
                Some(neighbour) => self.router = neighbour.mac.map(|mac| (ip, mac)),
                None => {
                    self.router = None;
                    if self.neighbours.len() < MOST_NEIGHBOURS {
                        self.neighbours.push(Neighbour { ip, mac: None, until: now + 1000, tries: 1, waiting: Vec::new() });
                        self.ask(ip);
                    }
                }
            }
        }
        let name = self.dhcp.as_ref().filter(|_| four != 0).map_or("", |dhcp| &dhcp.name);
        self.router.map(|(_, mac)| (mac, name))
    }
    pub fn has_line(&self) -> bool {
        self.dhcp.is_some()
    }
    /// Zieht das Kabel, ohne es zu ziehen, oder steckt es wieder ein.
    pub fn set_line(&mut self, on: bool, now: u64) {
        if on == self.has_line() {
            return;
        }
        self.dhcp = on.then(|| Dhcp::new((self.random)()));
        self.six = on.then(|| Box::new(Discovery::new(self.mac, self.random)));
        self.line_since = now;
        self.set_config(None);
        self.check_own(false);
        self.neighbours.clear();
        self.frames.clear();
        self.router = None;
    }
    pub fn names6(&self)'''),
("        neighbour.until = now + NEIGHBOUR_TIME;\n","        neighbour.until = now + NEIGHBOUR_TIME;\n        // Steckt das Kabel inzwischen woanders, antwortet unter derselben Adresse ein anderer Router.\n        if let Some(router) = self.router.as_mut().filter(|router| router.0 == ip) {\n            router.1 = mac;\n        }\n"),
("const NEIGHBOUR_TIME: u64 = 60_000;","const NEIGHBOUR_TIME: u64 = 60_000;\n/// So lange darf der Router über IPv4 auf sich warten lassen.\nconst PATIENCE: u64 = 10_000;"),
("    dhcp: Option<Dhcp>,\n","    dhcp: Option<Dhcp>,\n    line_since: u64,\n"),
("dhcp: line.then(|| Dhcp::new(random())),","dhcp: line.then(|| Dhcp::new(random())), line_since: 0,"),
])
ed('netz/src/tests.rs',[
('r"\\Programme\\A b.exe", false, Some(([1; 32], true))','r"\\Programme\\A b.exe", false, Some(([1; 32], EVERYWHERE))'),
('assert!(set_rule(&mut rules, r"\\x.exe", false, Some(([2; 32], false))));','assert!(set_rule(&mut rules, r"\\x.exe", false, Some(([2; 32], 0))));'),
('"\\\\x\\nja", false, Some(([2; 32], true))','"\\\\x\\nja", false, Some(([2; 32], EVERYWHERE))'),
('r"\\X.exe", false, Some(([2; 32], true))','r"\\X.exe", false, Some(([2; 32], PRIVATE | DOMAIN))'),
('&[1; 32], false), Permission::Allowed)','&[1; 32], false, PUBLIC), Permission::Allowed)'),
('&[3; 32], false), Permission::Unknown)','&[3; 32], false, PUBLIC), Permission::Unknown)'),
('&[2; 32], false), Permission::Denied)','&[2; 32], false, PRIVATE), Permission::Denied)'),
('decide(&rules, r"\\x.exe", &[2; 32], false)), (2, Permission::Allowed));','decide(&rules, r"\\x.exe", &[2; 32], false, PRIVATE)), (2, Permission::Allowed));\n    // Erlaubt ist es nur zu Hause und in der Firma.\n    assert_eq!([DOMAIN, PUBLIC].map(|net| decide(&rules, r"\\x.exe", &[2; 32], false, net)), [Permission::Allowed, Permission::Denied]);\n    assert_eq!(read_rules(&write_rules(&rules)), rules);'),
('rule.hash[0], rule.allowed)','rule.hash[0], rule.nets)'),
('[(r"\\X.exe", 2, true), (r"\\Programme\\A b.exe", 1, true)]','[(r"\\X.exe", 2, 3), (r"\\Programme\\A b.exe", 1, 7)]'),
('nein 12 \\\\x").is_empty());\n','nein 12 \\\\x").is_empty());\n    // Aus der Zeit vor den Arten: Herein ging es nur aus dem eigenen Netz. Unbekannte Zahlen zählen nicht.\n    let line = |head: &str, answer: &str| read_rules(&format!("NyuOS Firewall {head}\\n{answer} {} \\\\x", "ab".repeat(32))).first().map(|rule| (rule.nets, rule.incoming));\n    for (head, answer, expected) in [("1", "ja", Some((7, false))), ("1", "herein-ja", Some((3, true))), ("2", "herein-ja", Some((7, true))), ("2", "herein-ja:4", Some((4, true))),\n        ("2", "ja:0", None), ("2", "ja:7", None), ("2", "ja:8", None), ("2", "ja:", None), ("2", "nein", Some((0, false))), ("3", "ja", None)] {\n        assert_eq!(line(head, answer), expected, "{head} {answer}");\n    }\n}\n\n#[test]\nfn places() {\n    let place = |last: u8, kind: u8| Place { router: [2, 0, 0, 0, 0, last], kind, name: format!("Netz {last}") };\n    let mut all = Vec::new();\n    (0..=255).for_each(|last| set_place(&mut all, place(last, PUBLIC)));\n    set_place(&mut all, place(3, PRIVATE));\n    assert!(all.len() == MOST_PLACES && all.last() == Some(&place(3, PRIVATE)) && read_places(&write_places(&all)) == all);\n    set_place(&mut all, Place { router: [9; 6], ..place(1, PRIVATE) });\n    assert!(all.len() == MOST_PLACES && all[0].router[5] == 1);\n    assert!(["", "privat 020000000001 x", "NyuOS Netze 1\\nprivat 02 x\\nfirma 020000000001 x\\nprivat +20000000001 x\\nprivat 020000000001"].iter().all(|text| read_places(text).is_empty()));\n'),
])
