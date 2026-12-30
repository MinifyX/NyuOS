// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Befehlszeile von `msiexec`. Sie wird gelesen und für den Prozess mit Administratorrechten neu geschrieben: Dort steht dann alles
//! ausgeschrieben, was er tun wird, und genau das sieht der Benutzer, bevor er zustimmt.
use super::products::is_guid;
use crate::code;
use alloc::{format, string::{String, ToString}, vec::Vec};

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum What {
    Install,
    /// Nur auspacken
    Admin,
    Remove,
    /// Wie, steht als Buchstaben da, zum Beispiel `omus`.
    Repair(String),
    Help,
}
/// Wie viel zu sehen ist
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Silent = 2,
    Basic = 3,
    Reduced = 4,
    Full = 5,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Order {
    pub what: What,
    /// Paket oder Kennung eines Produkts
    pub target: String,
    /// Die Namen in Großbuchstaben: Nur solche Eigenschaften darf jemand von außen setzen.
    pub properties: Vec<(String, String)>,
    pub level: Level,
    /// Am Ende sagen, wie es ausging?
    pub tells: bool,
    /// Fragen und Fehler zeigen? Bei `/qb-` läuft nur der Balken.
    pub asks: bool,
    /// Protokoll, `true`: hinten anhängen
    pub log: Option<(String, bool)>,
    /// SHA-256 des Pakets, das jemand schon geprüft hat
    pub sum: Option<String>,
}
/// Ein Wort. Anführungszeichen halten es zusammen, zwei hintereinander darin sind eins.
fn word(line: &str) -> Option<(String, &str)> {
    let line = line.trim_start_matches([' ', '\t']);
    if line.is_empty() {
        return None;
    }
    let (mut out, mut inside) = (String::new(), false);
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' if inside && chars.peek().is_some_and(|next| next.1 == '"') => {
                chars.next();
                out.push('"');
            }
            '"' => inside = !inside,
            ' ' | '\t' if !inside => return Some((out, &line[at..])),
            c => out.push(c),
        }
    }
    Some((out, ""))
}
fn is_property(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}
/// `ab` für `/ab…`, ohne auf Groß und Klein zu achten
fn after<'a>(switch: &'a str, start: &str) -> Option<&'a str> {
    switch.get(..start.len()).filter(|own| own.eq_ignore_ascii_case(start)).map(|_| &switch[start.len()..])
}
impl Order {
    pub fn new(what: What, target: &str) -> Order {
        Order { what, target: target.into(), properties: Vec::new(), level: Level::Full, tells: true, asks: true, log: None, sum: None }
    }
    pub fn set(&mut self, name: &str, value: &str) {
        let name = name.to_ascii_uppercase();
        self.properties.retain(|one| one.0 != name);
        self.properties.push((name, value.into()));
    }
    pub fn is_product(&self) -> bool {
        is_guid(&self.target)
    }
    /// Nur Eigenschaften, wie sie `MsiInstallProduct` bekommt
    pub fn add_properties(&mut self, line: &str) -> Result<(), u32> {
        let mut rest = line;
        while let Some((text, after)) = word(rest) {
            let (name, value) = text.split_once('=').filter(|parts| is_property(parts.0)).ok_or(code::INVALID_COMMAND_LINE)?;
            self.set(name, value);
            rest = after;
        }
        Ok(())
    }
    /// `line` ohne den Namen des Programms
    pub fn read(line: &str) -> Result<Order, u32> {
        let wrong = code::INVALID_COMMAND_LINE;
        let mut order = Order::new(What::Help, "");
        let mut has_work = false;
        let mut rest = line;
        while let Some((text, next)) = word(rest) {
            rest = next;
            let Some(switch) = text.strip_prefix(['/', '-']) else {
                let (name, value) = text.split_once('=').filter(|parts| is_property(parts.0)).ok_or(wrong)?;
                order.set(name, value);
                continue;
            };
            let mut following = |own: &str| -> Result<String, u32> {
                if !own.is_empty() {
                    return Ok(own.into());
                }
                let (text, next) = word(rest).ok_or(wrong)?;
                rest = next;
                Ok(text)
            };
            // Lange Namen zuerst, sonst wäre `/passive` ein `/p`.
            let work = match &*switch.to_ascii_lowercase() {
                "?" | "h" | "help" => return Ok(Order::new(What::Help, "")),
                "quiet" => {
                    (order.level, order.tells, order.asks) = (Level::Silent, false, false);
                    continue;
                }
                "passive" => {
                    (order.level, order.tells, order.asks) = (Level::Basic, false, false);
                    continue;
                }
                "norestart" => {
                    order.set("REBOOT", "ReallySuppress");
                    continue;
                }
                "forcerestart" => {
                    order.set("REBOOT", "Force");
                    continue;
                }
                "promptrestart" => continue,
                "log" => {
                    order.log = Some((following("")?, false));
                    continue;
                }
                "nyu-summe" => {
                    order.sum = Some(following("")?);
                    continue;
                }
                "package" => Some((What::Install, following("")?)),
                "uninstall" => Some((What::Remove, following("")?)),
                _ => None,
            };
            let work = if work.is_some() {
                work
            } else if let Some(own) = after(switch, "i") {
                Some((What::Install, following(own)?))
            } else if let Some(own) = after(switch, "x") {
                Some((What::Remove, following(own)?))
            } else if let Some(own) = after(switch, "a") {
                Some((What::Admin, following(own)?))
            } else if let Some(own) = after(switch, "f") {
                let end = own.find(|c: char| !"poedcamusv".contains(c.to_ascii_lowercase())).unwrap_or(own.len());
                let modes = if end == 0 { "omus".to_string() } else { own[..end].to_ascii_lowercase() };
                Some((What::Repair(modes), following(&own[end..])?))
            } else {
                None
            };
            if let Some((what, target)) = work {
                // Nur ein Auftrag auf einmal
                if core::mem::replace(&mut has_work, true) || target.is_empty() {
                    return Err(wrong);
                }
                (order.what, order.target) = (what, target);
            } else if let Some(how) = after(switch, "q") {
                let how = how.to_ascii_lowercase();
                order.level = match how.chars().next() {
                    None | Some('n' | '+' | '-' | '!') => Level::Silent,
                    Some('b') => Level::Basic,
                    Some('r') => Level::Reduced,
                    Some('f') => Level::Full,
                    _ => return Err(wrong),
                };
                order.tells = how.contains('+') || order.level >= Level::Reduced;
                order.asks = order.level > Level::Silent && !how.contains('-');
            } else if let Some(how) = after(switch, "l") {
                if !how.chars().all(|c| "iwearucmopvx+!*".contains(c.to_ascii_lowercase())) {
                    return Err(wrong);
                }
                let adds = how.contains('+');
                order.log = Some((following("")?, adds));
            } else if after(switch, "t") == Some("") {
                let list = following("")?;
                order.set("TRANSFORMS", &list);
            } else if ["p", "update"].iter().any(|name| switch.eq_ignore_ascii_case(name)) {
                return Err(code::PATCH_PACKAGE_UNSUPPORTED);
            } else {
                return Err(wrong);
            }
        }
        if has_work || order.properties.is_empty() { Ok(order) } else { Err(wrong) }
    }
    /// Dieselbe Zeile, ausgeschrieben
    pub fn line(&self) -> String {
        let quoted = |text: &str| format!("\"{}\"", text.replace('"', "\"\""));
        let mut out = match &self.what {
            What::Install => "/i ".to_string(),
            What::Admin => "/a ".into(),
            What::Remove => "/x ".into(),
            What::Repair(modes) => format!("/f{modes} "),
            What::Help => return "/?".into(),
        };
        out += &quoted(&self.target);
        for (name, value) in &self.properties {
            out += &format!(" {name}={}", quoted(value));
        }
        out += match self.level {
            Level::Silent => " /qn",
            Level::Basic => " /qb",
            Level::Reduced => " /qr",
            Level::Full => " /qf",
        };
        if self.tells && self.level < Level::Reduced {
            out.push('+');
        }
        if !self.asks && self.level > Level::Silent {
            out.push('-');
        }
        if let Some((path, adds)) = &self.log {
            out += &format!(" /l*v{} {}", if *adds { "+" } else { "" }, quoted(path));
        }
        if let Some(sum) = &self.sum {
            out += &format!(" /nyu-summe {sum}");
        }
        out
    }
    /// Die Eigenschaften, mit denen die Installation beginnt
    pub fn start(&self) -> Vec<(String, String)> {
        let mut all = self.properties.clone();
        let mut put = |name: &str, value: &str| {
            all.retain(|one| one.0 != name);
            all.push((name.into(), value.into()));
        };
        put("UILevel", &(self.level as i32).to_string());
        match &self.what {
            What::Remove => put("REMOVE", "ALL"),
            What::Admin => put("ACTION", "ADMIN"),
            What::Repair(modes) => {
                put("REINSTALLMODE", modes);
                if !self.properties.iter().any(|one| one.0 == "REINSTALL") {
                    put("REINSTALL", "ALL");
                }
            }
            _ => {}
        }
        all
    }
}
#[cfg(test)]
mod test {
    use super::*;
    const CODE: &str = "{11111111-2222-3333-4444-555555555501}";
    fn read(line: &str) -> Order {
        let order = Order::read(line).unwrap_or_else(|error| panic!("{line}: {error}"));
        assert_eq!(Order::read(&order.line()).as_ref(), Ok(&order), "{line} wird zu {}", order.line());
        order
    }
    #[test]
    fn lines() {
        let order = read(r#" /i "C:\Ein Ort\a.msi" /qn /norestart /L*v C:\log.txt ort="C:\Mein ""Platz""" LEER="" "#);
        assert_eq!((order.what.clone(), &*order.target, order.level, order.tells, order.asks), (What::Install, r"C:\Ein Ort\a.msi", Level::Silent, false, false));
        let named = [("REBOOT", "ReallySuppress"), ("ORT", "C:\\Mein \"Platz\""), ("LEER", "")].map(|(name, value)| (name.to_string(), value.to_string()));
        assert_eq!(order.properties, named);
        assert_eq!(order.log, Some((r"C:\log.txt".into(), false)));
        for line in ["/X{11111111-2222-3333-4444-555555555501}", "/uninstall {11111111-2222-3333-4444-555555555501}", "-x \"{11111111-2222-3333-4444-555555555501}\""] {
            assert_eq!((read(line).what, read(line).target.as_str()), (What::Remove, CODE), "{line}");
        }
        assert_eq!(read("/fvomus a.msi").what, What::Repair("vomus".into()));
        assert_eq!(read(&format!("/fa{CODE}")), Order { what: What::Repair("a".into()), ..Order::new(What::Install, CODE) });
        assert_eq!(read(&format!("/f {CODE}")).start()[1..], [("REINSTALLMODE", "omus"), ("REINSTALL", "ALL")].map(|(name, value)| (name.to_string(), value.to_string())));
        assert_eq!((read("/package a.msi /passive").level, read("/i a.msi /qb-!").asks, read("/i a.msi /qb+").tells, read("/i a.msi /q").level), (Level::Basic, false, true, Level::Silent));
        assert_eq!(read("/i a.msi /t a.mst;b.mst").properties[0].1, "a.mst;b.mst");
        assert_eq!(read("").what, What::Help);
        assert_eq!(read("/i a.msi /?").what, What::Help);
        for bad in ["/i", "/i a.msi /x b.msi", "/w", "/i a.msi wort", "NAME=1", "/i a.msi =1", "/i a.msi /qz", "/i a.msi /lz a.txt", "/i \"\"", "/i a.msi A-B=1"] {
            assert_eq!(Order::read(bad), Err(1639), "{bad}");
        }
        assert_eq!(Order::read("/p a.msp"), Err(1637));
    }
}
