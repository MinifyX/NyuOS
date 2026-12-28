// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus einem Baum wird Text.
use crate::{Id, Kind, Tree};
use alloc::{string::String, vec};

fn escape(text: &str, attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '&' => out.push_str("&amp;"),
            '>' if !attribute => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            // Sonst käme beim nächsten Lesen etwas anderes heraus.
            '\r' => out.push_str("&#xD;"),
            '\n' if attribute => out.push_str("&#xA;"),
            '\t' if attribute => out.push_str("&#x9;"),
            _ => out.push(c),
        }
    }
}
enum Step {
    /// Knoten, Tiefe und ob daneben Text steht. Dann änderte jeder Zeilenumbruch den Inhalt.
    Open(Id, usize, bool),
    Close(Id, usize, bool),
}
impl Tree {
    /// Der Knoten mit allem darunter. Mit `indent` bekommt jedes Element eine eigene, eingerückte Zeile.
    pub fn write(&self, top: Id, indent: Option<(&str, &str)>) -> String {
        let mut out = String::new();
        let line = |out: &mut String, depth: usize| {
            if let Some((end, step)) = indent {
                if !out.is_empty() {
                    out.push_str(end);
                    (0..depth).for_each(|_| out.push_str(step));
                }
            }
        };
        let mut open = vec![Step::Open(top, 0, false)];
        while let Some(step) = open.pop() {
            let (id, depth, beside_text) = match step {
                Step::Close(id, depth, own_line) => {
                    if own_line {
                        line(&mut out, depth);
                    }
                    out.push_str("</");
                    out.push_str(self.name(id));
                    out.push('>');
                    continue;
                }
                Step::Open(id, depth, beside_text) => (id, depth, beside_text),
            };
            let text = matches!(self.kind(id), Kind::Text(_) | Kind::Data(_));
            if !text && !beside_text && *self.kind(id) != Kind::Document {
                line(&mut out, depth);
            }
            match self.kind(id) {
                Kind::Document => open.extend(self.children(id).iter().rev().map(|&child| Step::Open(child, depth, false))),
                Kind::Text(text) => escape(text, false, &mut out),
                Kind::Data(text) => {
                    out.push_str("<![CDATA[");
                    out.push_str(&text.replace("]]>", "]]]]><![CDATA[>"));
                    out.push_str("]]>");
                }
                Kind::Comment(text) => {
                    out.push_str("<!--");
                    out.push_str(text);
                    out.push_str("-->");
                }
                Kind::Instruction { target, content } => {
                    out.push_str("<?");
                    out.push_str(target);
                    if !content.is_empty() {
                        out.push(' ');
                        out.push_str(content);
                    }
                    out.push_str("?>");
                }
                Kind::Element { name, attributes } => {
                    out.push('<');
                    out.push_str(name);
                    for (name, value) in attributes {
                        out.push(' ');
                        out.push_str(name);
                        out.push_str("=\"");
                        escape(value, true, &mut out);
                        out.push('"');
                    }
                    if self.children(id).is_empty() {
                        out.push_str(if indent.is_some() { " />" } else { "/>" });
                        continue;
                    }
                    out.push('>');
                    let has_text = self.has_text(id);
                    open.push(Step::Close(id, depth, !has_text));
                    open.extend(self.children(id).iter().rev().map(|&child| Step::Open(child, depth + 1, has_text)));
                }
            }
        }
        out
    }
    fn has_text(&self, id: Id) -> bool {
        self.children(id).iter().any(|&child| matches!(self.kind(child), Kind::Text(_) | Kind::Data(_)))
    }
}
