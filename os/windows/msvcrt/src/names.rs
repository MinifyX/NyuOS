// SPDX-License-Identifier: GPL-2.0-or-later
//! Macht aus den verzierten Typnamen des Compilers lesbare, so wie `type_info::name` sie liefert.
use alloc::{format, string::String, vec::Vec};

/// Ein Typ besteht aus zwei Teilen, etwa `int (* __ptr64` und `)[4]`. Dazwischen stünde der Name.
#[derive(Clone)]
struct Type {
    before: String,
    after: String,
    /// Funktionen und Felder brauchen Klammern um den Zeiger.
    grouped: bool,
}
impl Type {
    fn plain(text: impl Into<String>) -> Self {
        Type { before: text.into(), after: String::new(), grouped: false }
    }
    fn whole(self) -> String {
        self.before + &self.after
    }
}
struct Reader<'a> {
    text: &'a [u8],
    /// Schon gelesene Namen und Typen. Eine Ziffer verweist darauf.
    names: Vec<String>,
    types: Vec<Type>,
    depth: usize,
}
/// Tiefer verschachtelt ist kein echter Name.
const DEEPEST: usize = 64;

/// Lesbarer Name, sonst `None`
pub fn readable(raw: &[u8]) -> Option<String> {
    let mut reader = Reader { text: raw.strip_prefix(b".").unwrap_or(raw), names: Vec::new(), types: Vec::new(), depth: 0 };
    if reader.accept(b"?") {
        reader.next()?;
    }
    let name = reader.a_type()?.whole();
    reader.text.is_empty().then_some(name)
}

impl Reader<'_> {
    fn next(&mut self) -> Option<u8> {
        let (&first, rest) = self.text.split_first()?;
        self.text = rest;
        Some(first)
    }
    fn accept(&mut self, wanted: &[u8]) -> bool {
        let rest = self.text.strip_prefix(wanted);
        self.text = rest.unwrap_or(self.text);
        rest.is_some()
    }
    fn deeper<T>(&mut self, work: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth == DEEPEST {
            return None;
        }
        self.depth += 1;
        let result = work(self);
        self.depth -= 1;
        result
    }
    /// `0` bis `9` heißt 1 bis 10, sonst Sechzehnerziffern `A` bis `P` bis zum `@`
    fn number(&mut self) -> Option<i128> {
        let sign = if self.accept(b"?") { -1 } else { 1 };
        let mut value = 0;
        for i in 0..17 {
            match self.next()? {
                c @ b'0'..=b'9' if i == 0 => return Some(sign * i128::from(c - b'0' + 1)),
                c @ b'A'..=b'P' => value = value * 16 + i128::from(c - b'A'),
                b'@' if i > 0 => return Some(sign * value),
                _ => return None,
            }
        }
        None
    }
    fn remember(&mut self, name: &str) {
        if self.names.len() < 10 && !self.names.iter().any(|known| known == name) {
            self.names.push(name.into());
        }
    }
    fn simple(&mut self) -> Option<String> {
        let end = self.text.iter().position(|&c| c == b'@')?;
        let name = core::str::from_utf8(&self.text[..end]).ok().filter(|name| !name.is_empty())?;
        self.text = &self.text[end + 1..];
        Some(name.into())
    }
    /// Name samt den Klassen und Namensräumen darum, von innen nach außen gelesen
    fn path(&mut self) -> Option<String> {
        let mut path = String::new();
        while !self.accept(b"@") {
            let part = self.deeper(Self::part)?;
            path = if path.is_empty() { part } else { format!("{part}::{path}") };
        }
        (!path.is_empty()).then_some(path)
    }
    fn part(&mut self) -> Option<String> {
        if let Some(c @ b'0'..=b'9') = self.text.first().copied() {
            self.next();
            return self.names.get(usize::from(c - b'0')).cloned();
        }
        if self.accept(b"?A") {
            self.simple()?;
            self.remember("`anonymous namespace'");
            return Some("`anonymous namespace'".into());
        }
        if self.accept(b"?$") {
            // Vorlagen zählen ihre Namen und Typen selbst.
            let outer = (core::mem::take(&mut self.names), core::mem::take(&mut self.types));
            let name = self.template();
            (self.names, self.types) = outer;
            let name = name?;
            self.remember(&name);
            return Some(name);
        }
        if self.accept(b"?") {
            if self.accept(b"?") {
                return Some(format!("`{}'", self.function()?));
            }
            return Some(format!("`{}'", self.number()?));
        }
        let name = self.simple()?;
        self.remember(&name);
        Some(name)
    }
    /// Die Funktion um einen örtlichen Typ
    fn function(&mut self) -> Option<String> {
        let path = self.path()?;
        let (access, member) = match self.next()? {
            b'Y' => ("", false),
            b'A' => ("private: ", true),
            b'C' => ("private: static ", false),
            b'E' => ("private: virtual ", true),
            b'I' => ("protected: ", true),
            b'K' => ("protected: static ", false),
            b'M' => ("protected: virtual ", true),
            b'Q' => ("public: ", true),
            b'S' => ("public: static ", false),
            b'U' => ("public: virtual ", true),
            _ => return None,
        };
        let this = if member { self.this()? } else { String::new() };
        let call = self.signature()?;
        Some(format!("{access}{} {path}{}{this}", call.before, call.after))
    }
    /// Wie `this` in einer Methode aussieht: ` const`, `&`, `__ptr64`
    fn this(&mut self) -> Option<String> {
        let wide = self.accept(b"E");
        let side = if self.accept(b"G") { " &" } else if self.accept(b"H") { " &&" } else { "" };
        let mut text: String = match self.next()? {
            b'A' => "",
            b'B' => "const",
            b'C' => "volatile",
            b'D' => "const volatile",
            _ => return None,
        }.into();
        if wide {
            text += " __ptr64";
        }
        Some(text + side)
    }
    fn template(&mut self) -> Option<String> {
        let name = self.simple()?;
        self.remember(&name);
        let mut arguments = Vec::new();
        while !self.accept(b"@") {
            if self.accept(b"$$V") || self.accept(b"$$Z") || self.accept(b"$S") {
                continue; // leere Liste, Grenze zwischen Listen
            }
            arguments.push(if self.accept(b"$0") { format!("{}", self.number()?) } else { self.argument()?.whole() });
        }
        let list = arguments.join(",");
        let gap = if list.ends_with('>') { " " } else { "" };
        Some(format!("{name}<{list}{gap}>"))
    }
    /// Ein Typ in einer Liste. Längere merkt sich der Compiler.
    fn argument(&mut self) -> Option<Type> {
        if let Some(c @ b'0'..=b'9') = self.text.first().copied() {
            self.next();
            return self.types.get(usize::from(c - b'0')).cloned();
        }
        let length = self.text.len();
        let found = self.a_type()?;
        if length - self.text.len() > 1 && self.types.len() < 10 {
            self.types.push(found.clone());
        }
        Some(found)
    }
    /// Aufrufart, Ergebnis und Parameter
    fn signature(&mut self) -> Option<Type> {
        let call = match self.next()? {
            b'A' | b'B' => "__cdecl",
            b'E' | b'F' => "__thiscall",
            b'G' | b'H' => "__stdcall",
            b'I' | b'J' => "__fastcall",
            b'Q' => "__vectorcall",
            _ => return None,
        };
        let result = if self.accept(b"@") { Type::plain("") } else { self.accept(b"?A"); self.a_type()? };
        let mut list = Vec::new();
        if self.accept(b"X") {
            list.push("void".into());
        } else {
            loop {
                if self.accept(b"@") {
                    break;
                }
                if self.accept(b"Z") {
                    list.push("...".into());
                    break;
                }
                list.push(self.argument()?.whole());
            }
        }
        let quiet = self.accept(b"_E");
        if !quiet && !self.accept(b"Z") {
            return None;
        }
        let end = if quiet { " noexcept" } else { "" };
        Some(Type {
            before: format!("{} {call}", result.before),
            after: format!("({}){}{end}", list.join(","), result.after),
            grouped: true,
        })
    }
    fn array(&mut self) -> Option<Type> {
        let count = self.number().filter(|count| (1..=32).contains(count))?;
        let mut sizes = String::new();
        for _ in 0..count {
            sizes += &format!("[{}]", self.number()?);
        }
        let element = self.a_type()?;
        Some(Type { before: element.before + " ", after: sizes + &element.after, grouped: true })
    }
    fn a_type(&mut self) -> Option<Type> {
        self.deeper(Self::type_inside)
    }
    fn type_inside(&mut self) -> Option<Type> {
        let word = match self.next()? {
            b'C' => "signed char",
            b'D' => "char",
            b'E' => "unsigned char",
            b'F' => "short",
            b'G' => "unsigned short",
            b'H' => "int",
            b'I' => "unsigned int",
            b'J' => "long",
            b'K' => "unsigned long",
            b'M' => "float",
            b'N' => "double",
            b'O' => "long double",
            b'X' => "void",
            b'_' => match self.next()? {
                b'D' => "__int8",
                b'E' => "unsigned __int8",
                b'F' => "__int16",
                b'G' => "unsigned __int16",
                b'H' => "__int32",
                b'I' => "unsigned __int32",
                b'J' => "__int64",
                b'K' => "unsigned __int64",
                b'L' => "__int128",
                b'M' => "unsigned __int128",
                b'N' => "bool",
                b'Q' => "char8_t",
                b'S' => "char16_t",
                b'U' => "char32_t",
                b'W' => "wchar_t",
                _ => return None,
            },
            b'T' => return Some(Type::plain(format!("union {}", self.path()?))),
            b'U' => return Some(Type::plain(format!("struct {}", self.path()?))),
            b'V' => return Some(Type::plain(format!("class {}", self.path()?))),
            b'W' => {
                self.next()?; // Größe
                return Some(Type::plain(format!("enum {}", self.path()?)));
            }
            b'Y' => return self.array(),
            b'P' => return self.pointer("*", ""),
            b'Q' => return self.pointer("*", " const"),
            b'R' => return self.pointer("*", " volatile"),
            b'S' => return self.pointer("*", " const volatile"),
            b'A' => return self.pointer("&", ""),
            b'B' => return self.pointer("&", " volatile"),
            b'$' if self.accept(b"$T") => "std::nullptr_t",
            b'$' if self.accept(b"$Q") => return self.pointer("&&", ""),
            b'$' if self.accept(b"$R") => return self.pointer("&&", " volatile"),
            b'$' if self.accept(b"$B") => return self.a_type(),
            b'$' if self.accept(b"$A6") => return self.signature(),
            b'$' if self.accept(b"$C") => {
                let kind = self.next()?;
                let mut inner = self.a_type()?;
                inner.before += constant(kind)?;
                if kind != b'A' {
                    inner.before.push(' ');
                }
                return Some(inner);
            }
            _ => return None,
        };
        Some(Type::plain(word))
    }
    fn pointer(&mut self, sign: &str, own: &str) -> Option<Type> {
        if self.accept(b"6") {
            let call = self.signature()?;
            return Some(Type { before: format!("{}{sign}{own}", grouped(call.before)), after: format!("){}", call.after), grouped: false });
        }
        if self.accept(b"8") {
            let class = self.path()?;
            let this = self.this()?;
            let call = self.signature()?;
            return Some(Type {
                before: format!("{} {class}::{sign}{own}", grouped(call.before)),
                after: format!("){}{this}", call.after),
                grouped: false,
            });
        }
        let wide = if self.accept(b"E") { " __ptr64" } else { "" };
        self.accept(b"F");
        let restrict = if self.accept(b"I") { " __restrict" } else { "" };
        let kind = self.next()?;
        let class = match kind {
            b'Q'..=b'T' => format!("{}::", self.path()?),
            _ => String::new(),
        };
        let inner = self.a_type()?;
        let kind = if class.is_empty() { kind } else { kind - b'Q' + b'A' };
        // Ein Zeiger bringt sein `const` schon selbst mit.
        let constant = constant(kind)?;
        let mut before = inner.before;
        if inner.grouped {
            before = format!("{}{constant}(", before);
        } else {
            if !before.ends_with(constant) {
                before += constant;
            }
            before.push(' ');
        }
        let after = if inner.grouped { format!("){}", inner.after) } else { inner.after };
        Some(Type { before: format!("{before}{class}{sign}{wide}{own}{restrict}"), after, grouped: false })
    }
}
fn constant(kind: u8) -> Option<&'static str> {
    Some(match kind {
        b'A' => "",
        b'B' => " const",
        b'C' => " volatile",
        b'D' => " const volatile",
        _ => return None,
    })
}
/// `void __cdecl` wird zu `void (__cdecl`.
fn grouped(call: String) -> String {
    match call.rfind(' ') {
        Some(at) => format!("{} ({}", &call[..at], &call[at + 1..]),
        None => call,
    }
}
