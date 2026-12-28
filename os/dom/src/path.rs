// SPDX-License-Identifier: GPL-2.0-or-later
//! Knoten suchen: XPath 1.0 (W3C) und die Muster, die MSXML 3 ab Werk nimmt (`XSLPattern`). Beide haben denselben Auswerter.
//!
//! Muster zählen ab 0, vergleichen nur den ersten Knoten und kennen `$and$`, `!methode()` und eigene Namen für Knotenarten.
//! Es fehlen: die Achse `namespace`, Variablen, `id()` (Kennungen legt nur ein Dokumenttyp fest), die Zusatzfunktionen `ms:…` und in Mustern `date()`.
use crate::{Dom, Id, Kind, DOCUMENT, XML, XMLNS};
use alloc::{boxed::Box, string::String, vec, vec::Vec};
use core::cell::OnceCell;
use xml::split;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Language {
    Path,
    Pattern,
}
/// Vorsilben, die in Abfragen gelten, mit ihrem Namensraum
pub type Spaces = [(String, String)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Problem {
    Syntax,
    /// Funktion unbekannt oder mit falscher Zahl von Werten
    Function,
    Prefix,
    Variable,
    /// Die ganze Abfrage liefert keine Knoten.
    NotNodes,
    /// Zu tief verschachtelt
    Depth,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fault {
    pub problem: Problem,
    /// Abstand vom Anfang der Abfrage in Bytes
    pub at: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Axis {
    Child,
    Below,
    BelowOrSelf,
    Parent,
    Above,
    AboveOrSelf,
    NextSiblings,
    PreviousSiblings,
    Following,
    Preceding,
    Attribute,
    Own,
}
#[derive(Clone, PartialEq, Debug)]
enum Test {
    Any,
    /// `*`: jedes Element, auf der Attributachse jedes Attribut
    Named,
    /// Alle in diesem Namensraum
    InSpace(String),
    Name { space: String, local: String },
    /// In Mustern zählt ohne bekannte Vorsilbe der Name, wie er dasteht.
    Written(String),
    Is(Kind),
    /// Text samt CDATA
    Text,
    Target(String),
}
#[derive(Clone, PartialEq, Debug)]
struct Step {
    axis: Axis,
    test: Test,
    filters: Vec<Tree>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Compare {
    Equal,
    Different,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Math {
    Add,
    Subtract,
    Multiply,
    Divide,
    Rest,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Function {
    Last,
    Position,
    Count,
    LocalName,
    Space,
    Name,
    Text,
    Concat,
    StartsWith,
    Contains,
    Before,
    After,
    Part,
    Length,
    Normalize,
    Translate,
    Boolean,
    Not,
    True,
    False,
    Language,
    Number,
    Sum,
    Floor,
    Ceiling,
    Round,
    // Nur in Mustern
    Index,
    End,
    Value,
    NodeType,
    NodeTypeText,
}
#[derive(Clone, PartialEq, Debug)]
enum Expression {
    Or(Box<Tree>, Box<Tree>),
    And(Box<Tree>, Box<Tree>),
    /// `Some(false)`: ein beliebiger, `Some(true)`: alle Knoten links. `bool` am Ende: Groß und klein sind gleich.
    Compare(Compare, Box<Tree>, Box<Tree>, Option<bool>, bool),
    Math(Math, Box<Tree>, Box<Tree>),
    Negate(Box<Tree>),
    Union(Box<Tree>, Box<Tree>),
    /// Von wo: `None` der Knoten selbst, sonst das Ergebnis davon. `true`: vom Dokument.
    Path(Option<Box<Tree>>, bool, Vec<Step>),
    Filter(Box<Tree>, Vec<Tree>),
    Text(String),
    Number(f64),
    Call(Function, Vec<Tree>),
}
/// Ein Ausdruck und wie tief er ist. Die Auswertung ruft sich so oft selbst auf.
#[derive(Clone, PartialEq, Debug)]
struct Tree {
    what: Expression,
    depth: u16,
    at: usize,
}
const DEEPEST: u16 = 200;

#[derive(Clone, Debug)]
pub struct Query {
    tree: Tree,
    language: Language,
}

// ---- Lesen

struct Reader<'a> {
    text: &'a str,
    at: usize,
    language: Language,
    spaces: &'a Spaces,
    depth: u16,
}
type Found<T> = Result<T, Fault>;
fn begins(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}
fn inside(c: char) -> bool {
    begins(c) || matches!(c, '-' | '.' | '\u{b7}') || c.is_numeric()
}
impl<'a> Reader<'a> {
    fn fail<T>(&self, problem: Problem) -> Found<T> {
        Err(Fault { problem, at: self.at })
    }
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }
    fn gap(&mut self) {
        self.at = self.text.len() - self.rest().trim_start_matches([' ', '\t', '\r', '\n']).len();
    }
    fn is(&mut self, wanted: &str) -> bool {
        self.gap();
        let found = self.rest().starts_with(wanted);
        self.at += if found { wanted.len() } else { 0 };
        found
    }
    fn need(&mut self, wanted: &str) -> Found<()> {
        if self.is(wanted) { Ok(()) } else { self.fail(Problem::Syntax) }
    }
    /// Ein Name ohne Vorsilbe, ohne weiterzugehen
    fn peek_name(&mut self) -> &'a str {
        self.gap();
        let rest = self.rest();
        if rest.starts_with(begins) { &rest[..rest.find(|c| !inside(c)).unwrap_or(rest.len())] } else { "" }
    }
    /// Ein Wort zwischen zwei Werten: `and`, in Mustern auch `$and$`
    fn word(&mut self, wanted: &str) -> bool {
        self.gap();
        if self.language == Language::Pattern && self.rest().strip_prefix('$').and_then(|rest| rest.strip_prefix(wanted)).is_some_and(|rest| rest.starts_with('$')) {
            self.at += wanted.len() + 2;
            return true;
        }
        let found = matches!(wanted, "and" | "or") || self.language == Language::Path && matches!(wanted, "div" | "mod");
        if found && self.peek_name() == wanted {
            self.at += wanted.len();
            return true;
        }
        false
    }
    fn tree(&self, at: usize, what: Expression) -> Found<Tree> {
        let depth = |trees: &[Tree]| trees.iter().map(|tree| tree.depth).max().unwrap_or(0);
        let steps = |steps: &[Step]| steps.iter().map(|step| depth(&step.filters)).max().unwrap_or(0);
        let inner = match &what {
            Expression::Or(a, b) | Expression::And(a, b) | Expression::Compare(_, a, b, ..) | Expression::Math(_, a, b) | Expression::Union(a, b) => a.depth.max(b.depth),
            Expression::Negate(a) => a.depth,
            Expression::Path(from, _, all) => from.as_ref().map_or(0, |from| from.depth).max(steps(all)),
            Expression::Filter(from, filters) => from.depth.max(depth(filters)),
            Expression::Call(_, values) => depth(values),
            Expression::Text(_) | Expression::Number(_) => 0,
        };
        if inner >= DEEPEST { Err(Fault { problem: Problem::Depth, at }) } else { Ok(Tree { what, depth: inner + 1, at }) }
    }

    fn or(&mut self) -> Found<Tree> {
        self.depth += 1;
        if self.depth > DEEPEST / 2 {
            return self.fail(Problem::Depth);
        }
        self.gap();
        let at = self.at;
        let mut left = self.and()?;
        while self.word("or") || self.language == Language::Pattern && self.is("||") {
            let right = self.and()?;
            left = self.tree(at, Expression::Or(left.into(), right.into()))?;
        }
        self.depth -= 1;
        Ok(left)
    }
    fn and(&mut self) -> Found<Tree> {
        let at = self.at;
        let mut left = self.compare()?;
        while self.word("and") || self.language == Language::Pattern && self.is("&&") {
            let right = self.compare()?;
            left = self.tree(at, Expression::And(left.into(), right.into()))?;
        }
        Ok(left)
    }
    fn comparison(&mut self) -> Option<(Compare, bool)> {
        use Compare::*;
        for (word, compare) in [("eq", Equal), ("ne", Different), ("lt", Less), ("le", LessEqual), ("gt", Greater), ("ge", GreaterEqual)] {
            if self.language == Language::Pattern {
                if self.word(word) {
                    return Some((compare, false));
                }
                if self.word(&alloc::format!("i{word}")) {
                    return Some((compare, true));
                }
            }
        }
        [("!=", Different), ("<=", LessEqual), (">=", GreaterEqual), ("=", Equal), ("<", Less), (">", Greater)].into_iter().find(|&(sign, _)| self.is(sign)).map(|found| (found.1, false))
    }
    fn compare(&mut self) -> Found<Tree> {
        let at = self.at;
        // Vor jedem Vergleich, aber auch hintereinander, deshalb zählt jedes zur Tiefe.
        if self.word("not") {
            self.depth += 1;
            if self.depth > DEEPEST / 2 {
                return self.fail(Problem::Depth);
            }
            let inner = self.compare()?;
            self.depth -= 1;
            return self.tree(at, Expression::Call(Function::Not, vec![inner]));
        }
        let which = if self.word("any") { Some(false) } else if self.word("all") { Some(true) } else { None };
        let mut left = self.add()?;
        while let Some((compare, same_case)) = self.comparison() {
            let right = self.add()?;
            left = self.tree(at, Expression::Compare(compare, left.into(), right.into(), which, same_case))?;
        }
        Ok(left)
    }
    fn add(&mut self) -> Found<Tree> {
        let at = self.at;
        let mut left = self.multiply()?;
        while self.language == Language::Path {
            let math = if self.is("+") { Math::Add } else if self.is("-") { Math::Subtract } else { break };
            let right = self.multiply()?;
            left = self.tree(at, Expression::Math(math, left.into(), right.into()))?;
        }
        Ok(left)
    }
    fn multiply(&mut self) -> Found<Tree> {
        let at = self.at;
        let mut left = self.negate()?;
        while self.language == Language::Path {
            let math = if self.is("*") { Math::Multiply } else if self.word("div") { Math::Divide } else if self.word("mod") { Math::Rest } else { break };
            let right = self.negate()?;
            left = self.tree(at, Expression::Math(math, left.into(), right.into()))?;
        }
        Ok(left)
    }
    fn negate(&mut self) -> Found<Tree> {
        self.gap();
        let at = self.at;
        let mut signs = 0;
        while self.is("-") {
            signs += 1;
        }
        let inner = self.union()?;
        match (signs % 2, self.language) {
            // Muster haben nur negative Zahlen.
            (_, Language::Pattern) if signs > 0 => match inner.what {
                Expression::Number(number) if signs == 1 => self.tree(at, Expression::Number(-number)),
                _ => Err(Fault { problem: Problem::Syntax, at }),
            },
            (1, _) => self.tree(at, Expression::Negate(inner.into())),
            // Zweimal minus macht trotzdem eine Zahl daraus.
            _ if signs > 0 => self.tree(at, Expression::Call(Function::Number, vec![inner])),
            _ => Ok(inner),
        }
    }
    fn union(&mut self) -> Found<Tree> {
        let at = self.at;
        let mut left = self.path()?;
        loop {
            self.gap();
            if self.rest().starts_with("||") || !self.is("|") {
                break;
            }
            let right = self.path()?;
            if !left.is_nodes() || !right.is_nodes() {
                return Err(Fault { problem: Problem::NotNodes, at });
            }
            left = self.tree(at, Expression::Union(left.into(), right.into()))?;
        }
        Ok(left)
    }
    /// Beginnt hier ein Wert statt eines Schritts?
    fn is_value(&mut self) -> bool {
        self.gap();
        let rest = self.rest();
        if rest.starts_with(['"', '\'', '(', '$']) || rest.starts_with(|c: char| c.is_ascii_digit()) || self.language == Language::Path && rest.starts_with('.') && rest[1..].starts_with(|c: char| c.is_ascii_digit()) {
            return true;
        }
        let name = self.peek_name();
        let pattern = self.language == Language::Pattern;
        !name.is_empty() && rest[name.len()..].trim_start().starts_with('(') && !(node_test(name, pattern).is_some() || pattern && name == "ancestor")
    }
    fn path(&mut self) -> Found<Tree> {
        self.gap();
        let at = self.at;
        let (mut from, mut top, mut steps) = (None, false, Vec::new());
        if self.is_value() {
            let mut value = self.value()?;
            let filters = self.filters()?;
            if !filters.is_empty() {
                if !value.is_nodes() {
                    return Err(Fault { problem: Problem::NotNodes, at });
                }
                value = self.tree(at, Expression::Filter(value.into(), filters))?;
            }
            if let Some(call) = self.call_after()? {
                return self.tree(at, Expression::Call(call, vec![value]));
            }
            self.gap();
            if !self.rest().starts_with('/') {
                return Ok(value);
            }
            if !value.is_nodes() {
                return Err(Fault { problem: Problem::NotNodes, at });
            }
            from = Some(Box::new(value));
        } else if self.rest().starts_with('/') {
            top = true;
            if !self.rest().starts_with("//") {
                self.at += 1;
                self.gap();
                if self.rest().starts_with(|c| begins(c) || matches!(c, '*' | '@' | '.')) {
                    steps.push(self.step()?);
                } else {
                    return self.tree(at, Expression::Path(None, true, steps));
                }
            }
        } else {
            steps.push(self.step()?);
        }
        loop {
            if self.is("//") {
                self.gap();
                // Muster dürfen damit aufhören.
                let ends = self.language == Language::Pattern && !self.rest().starts_with(|c| begins(c) || matches!(c, '*' | '@' | '.'));
                let step = if ends { Step { axis: Axis::Child, test: Test::Any, filters: Vec::new() } } else { self.step()? };
                // Dasselbe Ergebnis ohne den Umweg über jeden Knoten, solange kein Filter die Plätze zählt.
                match step.axis {
                    Axis::Child if !step.filters.iter().any(Tree::counts) => steps.push(Step { axis: Axis::Below, ..step }),
                    _ => steps.extend([Step { axis: Axis::BelowOrSelf, test: Test::Any, filters: Vec::new() }, step]),
                }
            } else if self.is("/") {
                steps.push(self.step()?);
            } else {
                break;
            }
        }
        let call = self.call_after()?;
        let path = self.tree(at, Expression::Path(from, top, steps))?;
        match call {
            Some(call) => self.tree(at, Expression::Call(call, vec![path])),
            None => Ok(path),
        }
    }
    /// `!methode()` hinter einem Muster
    fn call_after(&mut self) -> Found<Option<Function>> {
        self.gap();
        if self.language == Language::Path || self.rest().starts_with("!=") || !self.is("!") {
            return Ok(None);
        }
        let name = self.peek_name();
        let Some((function, ..)) = function(name, true).filter(|found| found.1 == 0) else { return self.fail(Problem::Function) };
        self.at += name.len();
        self.need("(")?;
        self.need(")")?;
        Ok(Some(function))
    }
    fn step(&mut self) -> Found<Step> {
        self.gap();
        let pattern = self.language == Language::Pattern;
        let own = |axis| Step { axis, test: Test::Any, filters: Vec::new() };
        if self.rest().starts_with("..") {
            self.at += 2;
            return Ok(Step { filters: self.filters()?, ..own(Axis::Parent) });
        }
        if self.is(".") {
            return Ok(Step { filters: self.filters()?, ..own(Axis::Own) });
        }
        let mut axis = Axis::Child;
        if self.is("@") {
            axis = Axis::Attribute;
        } else if !pattern {
            let name = self.peek_name();
            if self.rest()[name.len()..].trim_start().starts_with("::") {
                axis = match name {
                    "child" => Axis::Child,
                    "descendant" => Axis::Below,
                    "descendant-or-self" => Axis::BelowOrSelf,
                    "parent" => Axis::Parent,
                    "ancestor" => Axis::Above,
                    "ancestor-or-self" => Axis::AboveOrSelf,
                    "following-sibling" => Axis::NextSiblings,
                    "preceding-sibling" => Axis::PreviousSiblings,
                    "following" => Axis::Following,
                    "preceding" => Axis::Preceding,
                    "attribute" => Axis::Attribute,
                    "self" => Axis::Own,
                    _ => return self.fail(Problem::Syntax),
                };
                self.at += name.len();
                self.need("::")?;
            }
        }
        let test = self.test(&mut axis)?;
        Ok(Step { axis, test, filters: self.filters()? })
    }
    fn test(&mut self, axis: &mut Axis) -> Found<Test> {
        self.gap();
        let start = self.at;
        if self.is("*") {
            return Ok(Test::Named);
        }
        let name = self.peek_name();
        if name.is_empty() {
            return self.fail(Problem::Syntax);
        }
        let pattern = self.language == Language::Pattern;
        let after = &self.rest()[name.len()..];
        if after.trim_start().starts_with('(') {
            // Nur am Anfang eines Musters
            if pattern && name == "ancestor" && !self.text[..start].trim_end().ends_with('/') {
                self.at += name.len();
                self.need("(")?;
                *axis = Axis::Above;
                let test = self.test(axis)?;
                self.need(")")?;
                return Ok(test);
            }
            let Some(test) = node_test(name, pattern) else { return self.fail(Problem::Function) };
            self.at += name.len();
            self.need("(")?;
            self.gap();
            let value = if self.rest().starts_with(['"', '\'']) { Some(self.quoted()?) } else { None };
            self.need(")")?;
            return match (test, value) {
                (Test::Is(Kind::Attribute), None) => {
                    *axis = Axis::Attribute;
                    Ok(Test::Named)
                }
                (test, None) => Ok(test),
                (Test::Is(Kind::Instruction), Some(target)) => Ok(Test::Target(target)),
                (Test::Is(Kind::Element), Some(name)) if pattern => Ok(Test::Written(name)),
                _ => Err(Fault { problem: Problem::Function, at: start }),
            };
        }
        self.at += name.len();
        let Some(second) = after.strip_prefix(':').filter(|rest| !rest.starts_with(':')) else {
            return Ok(if pattern { Test::Written(name.into()) } else { Test::Name { space: String::new(), local: name.into() } });
        };
        self.at += 1;
        let local = if second.starts_with('*') { "*" } else if second.starts_with(begins) { self.peek_name() } else { return self.fail(Problem::Syntax) };
        self.at += local.len();
        let space = if name == "xml" { Some(XML) } else { self.spaces.iter().find(|known| known.0 == name).map(|known| &*known.1) };
        match space {
            Some(space) if local == "*" => Ok(Test::InSpace(space.into())),
            Some(space) => Ok(Test::Name { space: space.into(), local: local.into() }),
            None if pattern && local != "*" => Ok(Test::Written(self.text[start..self.at].into())),
            None => Err(Fault { problem: Problem::Prefix, at: start }),
        }
    }
    fn filters(&mut self) -> Found<Vec<Tree>> {
        let mut all = Vec::new();
        while self.is("[") {
            all.push(self.or()?);
            self.need("]")?;
        }
        Ok(all)
    }
    fn quoted(&mut self) -> Found<String> {
        let quote = self.rest().as_bytes()[0] as char;
        let Some(end) = self.rest()[1..].find(quote) else { return self.fail(Problem::Syntax) };
        let text = &self.rest()[1..=end];
        self.at += end + 2;
        Ok(text.into())
    }
    fn value(&mut self) -> Found<Tree> {
        let (at, rest) = (self.at, self.rest());
        match rest.as_bytes()[0] {
            b'"' | b'\'' => {
                let text = self.quoted()?;
                self.tree(at, Expression::Text(text))
            }
            b'(' => {
                self.at += 1;
                let inner = self.or()?;
                self.need(")")?;
                // Sonst hinge ein Filter dahinter am letzten Schritt statt am Ganzen.
                Ok(inner)
            }
            b'$' => self.fail(Problem::Variable),
            b'0'..=b'9' | b'.' => {
                let whole = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
                let end = rest[whole..].strip_prefix('.').map_or(whole, |part| whole + 1 + part.find(|c: char| !c.is_ascii_digit()).unwrap_or(part.len()));
                self.at += end;
                self.tree(at, Expression::Number(number(&rest[..end])))
            }
            _ => {
                let name = self.peek_name();
                let Some((function, least, most)) = function(name, self.language == Language::Pattern) else { return self.fail(Problem::Function) };
                self.at += name.len();
                self.need("(")?;
                let mut values = Vec::new();
                if !self.is(")") {
                    loop {
                        values.push(self.or()?);
                        if self.is(")") {
                            break;
                        }
                        self.need(",")?;
                    }
                }
                let nodes = matches!(function, Function::Count | Function::Sum | Function::Name | Function::LocalName | Function::Space);
                if values.len() < least || values.len() > most || nodes && !values.iter().all(Tree::is_nodes) {
                    return Err(Fault { problem: Problem::Function, at });
                }
                self.tree(at, Expression::Call(function, values))
            }
        }
    }
}
fn node_test(name: &str, pattern: bool) -> Option<Test> {
    Some(match name {
        "node" => Test::Any,
        "text" => Test::Text,
        "comment" => Test::Is(Kind::Comment),
        "processing-instruction" if !pattern => Test::Is(Kind::Instruction),
        "pi" if pattern => Test::Is(Kind::Instruction),
        "textnode" if pattern => Test::Is(Kind::Text),
        "cdata" if pattern => Test::Is(Kind::Data),
        "element" if pattern => Test::Is(Kind::Element),
        "attribute" if pattern => Test::Is(Kind::Attribute),
        _ => return None,
    })
}
/// Funktion, wie viele Werte sie mindestens und höchstens nimmt
fn function(name: &str, pattern: bool) -> Option<(Function, usize, usize)> {
    use Function::*;
    const MANY: usize = usize::MAX;
    Some(if pattern {
        match name {
            "index" => (Index, 0, 0),
            "end" => (End, 0, 0),
            "value" => (Value, 0, 0),
            "nodeName" => (Name, 0, 0),
            "nodeType" => (NodeType, 0, 0),
            "nodeTypeString" => (NodeTypeText, 0, 0),
            "not" => (Not, 1, 1),
            "string" => (Text, 1, 1),
            "number" => (Number, 1, 1),
            _ => return None,
        }
    } else {
        match name {
            "last" => (Last, 0, 0),
            "position" => (Position, 0, 0),
            "count" => (Count, 1, 1),
            "local-name" => (LocalName, 0, 1),
            "namespace-uri" => (Space, 0, 1),
            "name" => (Name, 0, 1),
            "string" => (Text, 0, 1),
            "concat" => (Concat, 2, MANY),
            "starts-with" => (StartsWith, 2, 2),
            "contains" => (Contains, 2, 2),
            "substring-before" => (Before, 2, 2),
            "substring-after" => (After, 2, 2),
            "substring" => (Part, 2, 3),
            "string-length" => (Length, 0, 1),
            "normalize-space" => (Normalize, 0, 1),
            "translate" => (Translate, 3, 3),
            "boolean" => (Boolean, 1, 1),
            "not" => (Not, 1, 1),
            "true" => (True, 0, 0),
            "false" => (False, 0, 0),
            "lang" => (Language, 1, 1),
            "number" => (Number, 0, 1),
            "sum" => (Sum, 1, 1),
            "floor" => (Floor, 1, 1),
            "ceiling" => (Ceiling, 1, 1),
            "round" => (Round, 1, 1),
            _ => return None,
        }
    })
}
impl Tree {
    fn is_nodes(&self) -> bool {
        matches!(self.what, Expression::Path(..) | Expression::Union(..) | Expression::Filter(..))
    }
    /// Kommt es bei diesem Filter darauf an, der wievielte ein Knoten ist?
    fn counts(&self) -> bool {
        let truth = match &self.what {
            Expression::Call(function, _) => matches!(function, Function::Boolean | Function::Not | Function::True | Function::False | Function::Language | Function::Contains | Function::StartsWith),
            Expression::Number(_) | Expression::Math(..) | Expression::Negate(_) => false,
            _ => true,
        };
        !truth || self.asks_place()
    }
    fn asks_place(&self) -> bool {
        match &self.what {
            Expression::Or(a, b) | Expression::And(a, b) | Expression::Compare(_, a, b, ..) | Expression::Math(_, a, b) | Expression::Union(a, b) => a.asks_place() || b.asks_place(),
            Expression::Negate(a) | Expression::Filter(a, _) => a.asks_place(),
            Expression::Path(from, ..) => from.as_ref().is_some_and(|from| from.asks_place()),
            Expression::Call(function, values) => matches!(function, Function::Last | Function::Position | Function::Index | Function::End) || values.iter().any(Tree::asks_place),
            Expression::Text(_) | Expression::Number(_) => false,
        }
    }
}
impl Query {
    pub fn new(text: &str, language: Language, spaces: &Spaces) -> Result<Self, Fault> {
        let mut reader = Reader { text, at: 0, language, spaces, depth: 0 };
        reader.gap();
        if reader.rest().is_empty() {
            return reader.fail(Problem::NotNodes);
        }
        let tree = reader.or()?;
        reader.gap();
        if !reader.rest().is_empty() {
            return reader.fail(Problem::Syntax);
        }
        if !tree.is_nodes() {
            return Err(Fault { problem: Problem::NotNodes, at: tree.at });
        }
        Ok(Query { tree, language })
    }
    /// Alle passenden Knoten in der Reihenfolge des Dokuments
    pub fn nodes(&self, dom: &Dom, context: Id) -> Vec<Id> {
        let search = Search { dom, language: self.language, order: OnceCell::new(), top: dom.top(context) };
        match search.value(&self.tree, Place { node: context, at: 1, count: 1 }) {
            Value::Nodes(nodes) => nodes,
            _ => Vec::new(),
        }
    }
}

// ---- Auswerten

enum Value {
    Nodes(Vec<Id>),
    Text(String),
    Number(f64),
    Truth(bool),
}
#[derive(Clone, Copy)]
struct Place {
    node: Id,
    /// Ab 1
    at: usize,
    count: usize,
}
struct Search<'a> {
    dom: &'a Dom,
    language: Language,
    /// Platz jedes Knotens in der Reihenfolge des Dokuments, erst wenn es darauf ankommt
    order: OnceCell<Vec<u32>>,
    top: Id,
}

/// Wie `trunc`. Ohne C-Bibliothek gibt es das hier nicht.
fn whole(x: f64) -> f64 {
    if x.abs() < 4_503_599_627_370_496.0 { (x as i64) as f64 } else { x }
}
fn floor(x: f64) -> f64 {
    let cut = whole(x);
    if cut > x { cut - 1.0 } else { cut }
}
/// Rest mit dem Vorzeichen von `a`, genau
fn remainder(a: f64, b: f64) -> f64 {
    if !a.is_finite() || b.is_nan() || b == 0.0 {
        return f64::NAN;
    }
    if b.is_infinite() {
        return a;
    }
    let (mut rest, b) = (a.abs(), b.abs());
    while rest >= b {
        let mut part = b;
        while part <= rest / 2.0 {
            part *= 2.0;
        }
        rest -= part;
    }
    if a < 0.0 { -rest } else { rest }
}
/// Halbe gehen nach oben.
fn round(x: f64) -> f64 {
    if x.abs() < 4_503_599_627_370_496.0 { floor(x + 0.5) } else { x }
}
fn number(text: &str) -> f64 {
    let text = text.trim_matches([' ', '\t', '\r', '\n']);
    let digits = text.strip_prefix('-').unwrap_or(text);
    let good = digits.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.') && digits.bytes().any(|byte| byte.is_ascii_digit()) && digits.matches('.').count() < 2;
    if good { text.parse().unwrap_or(f64::NAN) } else { f64::NAN }
}
fn from_number(number: f64) -> String {
    match number {
        _ if number.is_nan() => "NaN".into(),
        f64::INFINITY => "Infinity".into(),
        f64::NEG_INFINITY => "-Infinity".into(),
        0.0 => "0".into(),
        _ => alloc::format!("{number}"),
    }
}
impl Compare {
    fn holds<T: PartialOrd + ?Sized>(self, a: &T, b: &T) -> bool {
        match self {
            Compare::Equal => a == b,
            Compare::Different => a != b,
            Compare::Less => a < b,
            Compare::LessEqual => a <= b,
            Compare::Greater => a > b,
            Compare::GreaterEqual => a >= b,
        }
    }
    fn is_order(self) -> bool {
        !matches!(self, Compare::Equal | Compare::Different)
    }
}
impl Search<'_> {
    fn place(&self, id: Id) -> u32 {
        let order = self.order.get_or_init(|| {
            let mut order = vec![0; self.dom.nodes.len()];
            for (at, id) in core::iter::once(self.top).chain(self.dom.below(self.top)).flat_map(|id| core::iter::once(id).chain(self.dom.attributes(id).iter().copied())).enumerate() {
                order[id as usize] = at as u32 + 1;
            }
            order
        });
        order[id as usize]
    }
    fn sort(&self, nodes: &mut Vec<Id>) {
        nodes.sort_unstable_by_key(|&id| self.place(id));
        nodes.dedup();
    }
    fn text(&self, value: &Value) -> String {
        match value {
            Value::Nodes(nodes) => nodes.first().map(|&id| self.dom.string(id)).unwrap_or_default(),
            Value::Text(text) => text.clone(),
            Value::Number(number) => from_number(*number),
            Value::Truth(truth) => (if *truth { "true" } else { "false" }).into(),
        }
    }
    fn number(&self, value: &Value) -> f64 {
        match value {
            Value::Number(number) => *number,
            Value::Truth(truth) => f64::from(u8::from(*truth)),
            _ => number(&self.text(value)),
        }
    }
    fn truth(value: &Value) -> bool {
        match value {
            Value::Nodes(nodes) => !nodes.is_empty(),
            Value::Text(text) => !text.is_empty(),
            Value::Number(number) => !number.is_nan() && *number != 0.0,
            Value::Truth(truth) => *truth,
        }
    }
    fn value(&self, tree: &Tree, place: Place) -> Value {
        match &tree.what {
            Expression::Or(a, b) => Value::Truth(Self::truth(&self.value(a, place)) || Self::truth(&self.value(b, place))),
            Expression::And(a, b) => Value::Truth(Self::truth(&self.value(a, place)) && Self::truth(&self.value(b, place))),
            Expression::Compare(compare, a, b, which, same_case) => {
                let (a, b) = (self.value(a, place), self.value(b, place));
                Value::Truth(if self.language == Language::Pattern { self.compare_pattern(*compare, a, b, *which, *same_case) } else { self.compare(*compare, &a, &b) })
            }
            Expression::Math(math, a, b) => {
                let (a, b) = (self.number(&self.value(a, place)), self.number(&self.value(b, place)));
                Value::Number(match math {
                    Math::Add => a + b,
                    Math::Subtract => a - b,
                    Math::Multiply => a * b,
                    Math::Divide => a / b,
                    Math::Rest => remainder(a, b),
                })
            }
            Expression::Negate(a) => Value::Number(-self.number(&self.value(a, place))),
            Expression::Union(a, b) => {
                let mut all = self.nodes(a, place);
                all.extend(self.nodes(b, place));
                self.sort(&mut all);
                Value::Nodes(all)
            }
            Expression::Path(from, top, steps) => {
                let mut nodes = match from {
                    Some(from) => self.nodes(from, place),
                    None => vec![if *top { self.top } else { place.node }],
                };
                for step in steps {
                    nodes = self.step(&nodes, step);
                }
                Value::Nodes(nodes)
            }
            Expression::Filter(from, filters) => Value::Nodes(self.filter(self.nodes(from, place), filters)),
            Expression::Text(text) => Value::Text(text.clone()),
            Expression::Number(number) => Value::Number(*number),
            Expression::Call(function, values) => self.call(*function, values, place),
        }
    }
    fn nodes(&self, tree: &Tree, place: Place) -> Vec<Id> {
        match self.value(tree, place) {
            Value::Nodes(nodes) => nodes,
            _ => Vec::new(),
        }
    }
    fn step(&self, from: &[Id], step: &Step) -> Vec<Id> {
        let mut all = Vec::new();
        for &node in from {
            let mut found = self.along(node, step.axis);
            found.retain(|&id| self.passes(id, step));
            all.append(&mut self.filter(found, &step.filters));
        }
        let backwards = matches!(step.axis, Axis::Above | Axis::AboveOrSelf | Axis::PreviousSiblings | Axis::Preceding);
        if all.len() > 1 && (from.len() > 1 || backwards) {
            self.sort(&mut all);
        }
        all
    }
    /// Alle Knoten einer Achse, die nächsten zuerst
    fn along(&self, node: Id, axis: Axis) -> Vec<Id> {
        let dom = self.dom;
        let above = |from: Option<Id>| core::iter::successors(from, |&at| dom.parent(at));
        let is_attribute = dom.kind(node) == Kind::Attribute;
        let siblings = || dom.parent(node).filter(|_| !is_attribute).map(|parent| (dom.children(parent), dom.position(node).unwrap_or(0)));
        match axis {
            Axis::Own => vec![node],
            // Der Text eines Attributs ist für Abfragen kein eigener Knoten.
            Axis::Child | Axis::Below if is_attribute => Vec::new(),
            Axis::Child => dom.children(node).to_vec(),
            Axis::Below => dom.below(node).collect(),
            Axis::BelowOrSelf => core::iter::once(node).chain(dom.below(node).filter(|_| !is_attribute)).collect(),
            Axis::Parent => dom.parent(node).into_iter().collect(),
            Axis::Above => above(dom.parent(node)).collect(),
            Axis::AboveOrSelf => above(Some(node)).collect(),
            Axis::Attribute => // Für XPath sind Namensräume und die Angaben der XML-Zeile keine Attribute.
                dom.attributes(node).iter().copied().filter(|&id| self.language == Language::Pattern || dom.kind(node) == Kind::Element && dom.space(id) != XMLNS).collect(),
            Axis::NextSiblings => siblings().map_or(Vec::new(), |(all, at)| all[at + 1..].to_vec()),
            Axis::PreviousSiblings => siblings().map_or(Vec::new(), |(all, at)| all[..at].iter().rev().copied().collect()),
            Axis::Following => {
                let mut all = Vec::new();
                let start = if is_attribute { dom.parent(node) } else { None };
                all.extend(start.iter().flat_map(|&owner| dom.below(owner)));
                for at in above(start.or(Some(node))) {
                    all.extend(self.along(at, Axis::NextSiblings).into_iter().flat_map(|next| core::iter::once(next).chain(dom.below(next))));
                }
                all
            }
            Axis::Preceding => {
                let mut all = Vec::new();
                for at in above(if is_attribute { dom.parent(node) } else { Some(node) }) {
                    for before in self.along(at, Axis::PreviousSiblings) {
                        let start = all.len();
                        all.extend(core::iter::once(before).chain(dom.below(before)));
                        all[start..].reverse();
                    }
                }
                all
            }
        }
    }
    fn passes(&self, id: Id, step: &Step) -> bool {
        let (dom, kind) = (self.dom, self.dom.kind(id));
        let named = kind == if step.axis == Axis::Attribute { Kind::Attribute } else { Kind::Element };
        match &step.test {
            Test::Any => true,
            Test::Named => named,
            Test::InSpace(space) => named && dom.space(id) == space,
            Test::Name { space, local } => named && dom.local(id) == local && dom.space(id) == space,
            Test::Written(name) => named && dom.name(id) == name,
            Test::Is(wanted) => kind == *wanted,
            Test::Text => matches!(kind, Kind::Text | Kind::Data),
            Test::Target(target) => kind == Kind::Instruction && dom.name(id) == target,
        }
    }
    fn filter(&self, mut nodes: Vec<Id>, filters: &[Tree]) -> Vec<Id> {
        for filter in filters {
            let count = nodes.len();
            let mut at = 0;
            nodes.retain(|&node| {
                at += 1;
                match self.value(filter, Place { node, at, count }) {
                    Value::Number(number) => number == at as f64 - if self.language == Language::Pattern { 1.0 } else { 0.0 },
                    value => Self::truth(&value),
                }
            });
        }
        nodes
    }
    /// XPath: Eine Knotenmenge passt, sobald einer passt.
    fn compare(&self, compare: Compare, a: &Value, b: &Value) -> bool {
        let simple = |a: &Value, b: &Value| {
            if compare.is_order() || !matches!((a, b), (Value::Truth(_), _) | (_, Value::Truth(_))) && matches!((a, b), (Value::Number(_), _) | (_, Value::Number(_))) {
                compare.holds(&self.number(a), &self.number(b))
            } else if matches!((a, b), (Value::Truth(_), _) | (_, Value::Truth(_))) {
                compare.holds(&Self::truth(a), &Self::truth(b))
            } else {
                compare.holds(&*self.text(a), &*self.text(b))
            }
        };
        match (a, b) {
            (Value::Nodes(_), Value::Truth(_)) | (Value::Truth(_), Value::Nodes(_)) => simple(&Value::Truth(Self::truth(a)), &Value::Truth(Self::truth(b))),
            (Value::Nodes(left), Value::Nodes(right)) => self.compare_nodes(compare, left, right),
            (Value::Nodes(nodes), _) => nodes.iter().any(|&id| simple(&Value::Text(self.dom.string(id)), b)),
            (_, Value::Nodes(nodes)) => nodes.iter().any(|&id| simple(a, &Value::Text(self.dom.string(id)))),
            _ => simple(a, b),
        }
    }
    /// Jeder mit jedem wäre bei großen Mengen zu viel. Für `=` reicht Nachschlagen, sonst reichen der kleinste und der größte.
    fn compare_nodes(&self, compare: Compare, left: &[Id], right: &[Id]) -> bool {
        let texts = |nodes: &[Id]| nodes.iter().map(|&id| self.dom.string(id)).collect::<alloc::collections::BTreeSet<_>>();
        if !compare.is_order() {
            let (left, right) = (texts(left), texts(right));
            return if compare == Compare::Equal { !left.is_disjoint(&right) } else { !left.is_empty() && !right.is_empty() && !(left.len() == 1 && left == right) };
        }
        let ends = |nodes: &[Id]| {
            let numbers = nodes.iter().map(|&id| number(&self.dom.string(id))).filter(|number| !number.is_nan());
            numbers.fold(None, |ends: Option<(f64, f64)>, number| Some(ends.map_or((number, number), |(low, high)| (low.min(number), high.max(number)))))
        };
        let (Some(left), Some(right)) = (ends(left), ends(right)) else { return false };
        if matches!(compare, Compare::Less | Compare::LessEqual) { compare.holds(&left.0, &right.1) } else { compare.holds(&left.1, &right.0) }
    }
    fn compare_pattern(&self, compare: Compare, a: Value, b: Value, which: Option<bool>, same_case: bool) -> bool {
        let one = |a: &Value| {
            // Eine Menge ohne Knoten passt zu nichts.
            if matches!(a, Value::Nodes(nodes) if nodes.is_empty()) || matches!(&b, Value::Nodes(nodes) if nodes.is_empty()) {
                return false;
            }
            if matches!((a, &b), (Value::Number(_), _) | (_, Value::Number(_))) {
                return compare.holds(&self.number(a), &self.number(&b));
            }
            let (a, b) = (self.text(a), self.text(&b));
            if same_case { compare.holds(&*a.to_lowercase(), &*b.to_lowercase()) } else { compare.holds(&*a, &*b) }
        };
        match (which, &a) {
            (Some(false), Value::Nodes(nodes)) => nodes.iter().any(|&id| one(&Value::Nodes(vec![id]))),
            (Some(true), Value::Nodes(nodes)) => nodes.iter().all(|&id| one(&Value::Nodes(vec![id]))),
            _ => one(&a),
        }
    }
    fn call(&self, function: Function, values: &[Tree], place: Place) -> Value {
        let dom = self.dom;
        let value = |at: usize| values.get(at).map(|tree| self.value(tree, place));
        let text = |at: usize| value(at).map_or_else(|| dom.string(place.node), |value| self.text(&value));
        let node = || match values.first() {
            Some(tree) => self.nodes(tree, place).first().copied(),
            None => Some(place.node),
        };
        let numeric = |at: usize| value(at).map_or_else(|| number(&dom.string(place.node)), |value| self.number(&value));
        let truth = |at: usize| value(at).is_some_and(|value| Self::truth(&value));
        match function {
            Function::Last => Value::Number(place.count as f64),
            Function::Position => Value::Number(place.at as f64),
            Function::Index => Value::Number(place.at as f64 - 1.0),
            Function::End => Value::Truth(place.at == place.count),
            Function::Count => Value::Number(values.first().map_or(0, |tree| self.nodes(tree, place).len()) as f64),
            Function::LocalName => Value::Text(node().map_or("", |id| dom.local(id)).into()),
            Function::Space => Value::Text(node().map_or("", |id| dom.space(id)).into()),
            Function::Name => Value::Text(node().map_or("", |id| dom.name(id)).into()),
            Function::NodeType => Value::Number(node().map_or(0.0, |id| f64::from(dom.kind(id) as u8))),
            Function::NodeTypeText => Value::Text(node().map_or("", |id| dom.kind(id).text()).into()),
            Function::Text => Value::Text(text(0)),
            Function::Value => node().map_or(Value::Nodes(Vec::new()), |id| Value::Text(dom.string(id))),
            Function::Concat => Value::Text((0..values.len()).map(text).collect()),
            Function::StartsWith => Value::Truth(text(0).starts_with(&*text(1))),
            Function::Contains => Value::Truth(text(0).contains(&*text(1))),
            Function::Before => Value::Text(text(0).split_once(&*text(1)).map_or("", |parts| parts.0).into()),
            Function::After => Value::Text(text(0).split_once(&*text(1)).map_or("", |parts| parts.1).into()),
            Function::Part => {
                let start = round(numeric(1));
                let end = if values.len() > 2 { start + round(numeric(2)) } else { f64::INFINITY };
                let units: Vec<u16> = text(0).encode_utf16().enumerate().filter(|&(at, _)| at as f64 + 1.0 >= start && at as f64 + 1.0 < end).map(|(_, unit)| unit).collect();
                Value::Text(String::from_utf16_lossy(&units))
            }
            Function::Length => Value::Number(text(0).encode_utf16().count() as f64),
            Function::Normalize => {
                let text = text(0);
                let words: Vec<&str> = text.split([' ', '\t', '\r', '\n']).filter(|word| !word.is_empty()).collect();
                Value::Text(words.join(" "))
            }
            Function::Translate => {
                let (from, to): (Vec<char>, Vec<char>) = (text(1).chars().collect(), text(2).chars().collect());
                Value::Text(text(0).chars().filter_map(|c| from.iter().position(|&old| old == c).map_or(Some(c), |at| to.get(at).copied())).collect())
            }
            Function::Boolean => Value::Truth(truth(0)),
            Function::Not => Value::Truth(!truth(0)),
            Function::True => Value::Truth(true),
            Function::False => Value::Truth(false),
            Function::Language => {
                let wanted = text(0).to_lowercase();
                let found = core::iter::successors(Some(place.node), |&at| dom.parent(at)).find_map(|at| dom.find_attribute(at, "xml:lang")).map(|id| dom.value(id).to_lowercase());
                Value::Truth(found.is_some_and(|found| found.strip_prefix(&*wanted).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))))
            }
            Function::Number => Value::Number(numeric(0)),
            Function::Sum => Value::Number(values.first().map_or(Vec::new(), |tree| self.nodes(tree, place)).iter().map(|&id| number(&dom.string(id))).sum()),
            Function::Floor => Value::Number(floor(numeric(0))),
            Function::Ceiling => Value::Number(-floor(-numeric(0))),
            Function::Round => Value::Number(round(numeric(0))),
        }
    }
}
impl Kind {
    /// Name der Art wie in `nodeTypeString`
    pub fn text(self) -> &'static str {
        match self {
            Kind::Element => "element",
            Kind::Attribute => "attribute",
            Kind::Text => "text",
            Kind::Data => "cdatasection",
            Kind::Reference => "entityreference",
            Kind::Instruction => "processinginstruction",
            Kind::Comment => "comment",
            Kind::Document => "document",
            Kind::Fragment => "documentfragment",
        }
    }
}
/// `xmlns:a='urn:a' xmlns:b="urn:b"`: die Vorsilben für Abfragen
pub fn spaces(text: &str) -> Option<Vec<(String, String)>> {
    let mut dom = Dom::read(&alloc::format!("<x {text}/>"), &xml::Options { keep: false, raw: true, deepest: 1 }).ok()?;
    let root = dom.root()?;
    dom.detach(root);
    if dom.children(DOCUMENT).len() != 0 || !dom.children(root).is_empty() {
        return None;
    }
    let all = dom.attributes(root).iter().map(|&id| {
        let (prefix, local) = split(dom.name(id));
        // Einen Namensraum ohne Vorsilbe beachtet MSXML in Abfragen nicht.
        (dom.space(id) == XMLNS).then(|| (if prefix.is_empty() { String::new() } else { local.into() }, dom.value(id)))
    });
    all.collect()
}
