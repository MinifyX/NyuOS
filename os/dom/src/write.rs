// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus Knoten wird Text. Wo Leerraum weggelassen wurde, steht danach ein Umbruch mit Einzug, sonst nirgends. Fehlende Angaben zu
//! Namensräumen kommen dazu.
use crate::{Dom, Id, Kind};
use alloc::{string::String, vec, vec::Vec};
use xml::split;

#[derive(Clone, Copy)]
pub struct Style {
    /// Wie MSXML 6, sonst wie MSXML 3
    pub new: bool,
    /// Leerraum wurde behalten. Dann kommt oben auch bei MSXML 6 keiner dazu.
    pub keep: bool,
    /// Für eine Datei: Die erste Zeile nennt dann den Zeichensatz.
    pub file: bool,
    /// Welche Zeichen das Ziel kennt. Andere stehen in Texten und Attributen als Nummer.
    pub knows: fn(char) -> bool,
}
/// Umbrüche gehen immer als `\r\n` hinaus.
fn lines(text: &str, out: &mut String) {
    let mut before = '\0';
    for c in text.chars() {
        if c == '\n' && before != '\r' {
            out.push('\r');
        }
        out.push(c);
        before = c;
    }
}
fn escape(text: &str, attribute: bool, style: Style, out: &mut String) {
    let mut rest = text;
    while let Some(at) = rest.find(['<', '&', '>', '"', '\r', '\n']) {
        plain(&rest[..at], style, out);
        let c = rest.as_bytes()[at];
        rest = &rest[at + 1..];
        out.push_str(match c {
            b'<' => "&lt;",
            b'&' => "&amp;",
            b'>' => "&gt;",
            b'"' if attribute => "&quot;",
            b'"' => "\"",
            _ => {
                if c == b'\r' && rest.starts_with('\n') {
                    rest = &rest[1..];
                } else if c == b'\r' {
                    out.push_str("&#xD;");
                    continue;
                }
                if attribute && style.new { "&#xA;" } else { "\r\n" }
            }
        });
    }
    plain(rest, style, out);
}
fn plain(text: &str, style: Style, out: &mut String) {
    let mut rest = text;
    while let Some(at) = rest.find(|c| !(style.knows)(c)) {
        out.push_str(&rest[..at]);
        let c = rest[at..].chars().next().unwrap_or_default();
        out.push_str(&alloc::format!("&#{};", u32::from(c)));
        rest = &rest[at + c.len_utf8()..];
    }
    out.push_str(rest);
}
enum Step {
    Open(Id, usize),
    Close(Id, usize),
    Break(usize),
}
impl Dom {
    pub fn write(&self, top: Id, style: Style) -> String {
        let mut out = String::new();
        // Namensräume, die an dieser Stelle der Ausgabe gelten: Tiefe, Vorsilbe, Namensraum
        let mut spaces: Vec<(usize, &str, String)> = Vec::new();
        let mut open = vec![Step::Open(top, 0)];
        while let Some(step) = open.pop() {
            let (id, depth) = match step {
                Step::Break(depth) => {
                    out.push_str("\r\n");
                    (0..depth).for_each(|_| out.push('\t'));
                    continue;
                }
                Step::Close(id, depth) => {
                    out.push_str("</");
                    out.push_str(self.name(id));
                    out.push('>');
                    while spaces.pop_if(|space| space.0 >= depth).is_some() {}
                    continue;
                }
                Step::Open(id, depth) => (id, depth),
            };
            let node = self.node(id);
            match node.kind {
                Kind::Document => {
                    let lines = !(style.new && style.keep);
                    open.extend(node.children.iter().rev().flat_map(|&child| [lines.then_some(Step::Break(0)), Some(Step::Open(child, 0))]).flatten());
                }
                Kind::Fragment => open.extend(node.children.iter().rev().map(|&child| Step::Open(child, 0))),
                Kind::Attribute => self.write_attribute(id, style, &mut out),
                Kind::Text => escape(&node.value, false, style, &mut out),
                Kind::Data => {
                    out.push_str("<![CDATA[");
                    lines(&node.value.replace("]]>", "]]]]><![CDATA[>"), &mut out);
                    out.push_str("]]>");
                }
                Kind::Comment => {
                    out.push_str("<!--");
                    lines(&node.value, &mut out);
                    out.push_str("-->");
                }
                Kind::Reference => {
                    out.push('&');
                    out.push_str(&node.name);
                    out.push(';');
                }
                Kind::Instruction => self.write_instruction(id, style, &mut out),
                Kind::Element => {
                    out.push('<');
                    out.push_str(&node.name);
                    self.write_start(id, depth, style, &mut spaces, &mut out);
                    if node.children.is_empty() && !node.start && !node.own_end {
                        out.push_str("/>");
                        while spaces.pop_if(|space| space.0 >= depth).is_some() {}
                        continue;
                    }
                    out.push('>');
                    open.push(Step::Close(id, depth));
                    for (at, &child) in node.children.iter().enumerate().rev() {
                        if self.node(child).after {
                            open.push(Step::Break(if at + 1 == node.children.len() { depth } else { depth + 1 }));
                        }
                        open.push(Step::Open(child, depth + 1));
                    }
                    if node.start {
                        // Ohne Kinder steht der Umbruch vor dem Endtag, trotzdem so tief wie ein Kind.
                        open.push(Step::Break(if node.children.is_empty() { depth } else { depth + 1 }));
                    }
                }
            }
        }
        out
    }
    fn write_attribute(&self, id: Id, style: Style, out: &mut String) {
        out.push_str(self.name(id));
        out.push_str("=\"");
        escape(&self.value(id), true, style, out);
        out.push('"');
    }
    /// Alle Attribute eines Elements. Was an Namensräumen fehlt, kommt genau davor.
    fn write_start<'a>(&'a self, id: Id, depth: usize, style: Style, spaces: &mut Vec<(usize, &'a str, String)>, out: &mut String) {
        for &attribute in self.attributes(id) {
            let name = self.name(attribute);
            if let Some(prefix) = if name == "xmlns" { Some("") } else { name.strip_prefix("xmlns:") } {
                spaces.push((depth, prefix, self.value(attribute)));
            }
        }
        for at in core::iter::once(id).chain(self.attributes(id).iter().copied()) {
            let (prefix, space) = (split(self.name(at)).0, self.space(at));
            let plain = if at == id { space.is_empty() && !prefix.is_empty() } else { space.is_empty() || prefix.is_empty() };
            if !plain && !matches!(prefix, "xml" | "xmlns") {
                let known = spaces.iter().rev().find(|known| known.1 == prefix);
                // Was das Element selbst angibt, gilt, auch wenn es nicht passt.
                if known.map_or("", |known| &known.2) != space && known.is_none_or(|known| known.0 != depth) {
                    out.push_str(if prefix.is_empty() { " xmlns" } else { " xmlns:" });
                    out.push_str(prefix);
                    out.push_str("=\"");
                    escape(space, true, style, out);
                    out.push('"');
                    spaces.push((depth, prefix, space.into()));
                }
            }
            if at != id {
                out.push(' ');
                self.write_attribute(at, style, out);
            }
        }
    }
    fn write_instruction(&self, id: Id, style: Style, out: &mut String) {
        out.push_str("<?");
        out.push_str(self.name(id));
        if self.name(id) == "xml" {
            for &attribute in self.attributes(id) {
                // Der Text im Speicher ist UTF-16. Einen anderen Zeichensatz zu nennen, wäre falsch.
                let wide = self.value(attribute).get(..6).is_some_and(|start| start.eq_ignore_ascii_case("utf-16"));
                if style.file || wide || self.name(attribute) != "encoding" {
                    out.push(' ');
                    self.write_attribute(attribute, style, out);
                }
            }
        } else if !self.node(id).value.is_empty() || !style.new {
            out.push(' ');
            lines(&self.node(id).value, out);
        }
        out.push_str("?>");
    }
}
