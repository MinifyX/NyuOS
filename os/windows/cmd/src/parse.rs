// SPDX-License-Identifier: GPL-2.0-or-later
//! Zerlegt Befehle: Klammern, Verkettungen, `if`, `for`, Umleitungen und das `^` davor. Variablen in `%` sind da schon
//! ersetzt, die von `for` und die in `!` erst kurz vor dem Ausführen.
use alloc::{boxed::Box, format, string::String, vec::Vec};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Link {
    Always,
    Or,
    And,
    Pipe,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Way {
    Read,
    Write,
    Append,
    /// Dasselbe wie dieser andere Kanal
    Same(usize),
}
#[derive(Clone, Debug)]
pub struct Route {
    pub channel: usize,
    pub way: Way,
    pub target: String,
}
#[derive(Clone, Debug)]
pub enum Test {
    ErrorLevel(String),
    Exist(String),
    Defined(String),
    Version(String),
    Compare(String, String, String),
}
#[derive(Clone, Debug)]
pub struct If {
    pub not: bool,
    pub fold: bool,
    pub test: Test,
    pub then: Box<Node>,
    pub other: Option<Box<Node>>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Over {
    Items,
    Folders,
    Tree,
    TreeFolders,
    Numbers,
    Lines,
}
#[derive(Clone, Debug)]
pub struct For {
    pub over: Over,
    /// Startordner bei `/r`, Einstellungen bei `/f`
    pub options: String,
    pub name: char,
    pub set: String,
    pub body: Box<Node>,
}
#[derive(Clone, Debug)]
pub enum Node {
    Nothing,
    /// `@` davor: nicht mit anzeigen
    Quiet(Box<Node>),
    Simple(String, Vec<Route>),
    Block(Vec<Node>, Vec<Route>),
    Chain(Link, Box<Node>, Box<Node>),
    If(If),
    For(For),
}

/// Liefert die nächste Zeile, in der `%` schon ersetzt ist.
pub trait Lines {
    fn next(&mut self) -> Option<String>;
}
pub struct Parser<'a> {
    source: &'a mut dyn Lines,
    line: Vec<char>,
    at: usize,
    depth: usize,
}
/// Was dort nicht hingehört. Leer: Die Eingabe hörte mittendrin auf.
pub struct Wrong(pub String);
type Result<T> = core::result::Result<T, Wrong>;

pub fn is_gap(c: char) -> bool {
    matches!(c, ' ' | '\t' | ',' | ';' | '=' | '\u{b}' | '\u{c}' | '\u{a0}')
}

impl<'a> Parser<'a> {
    /// Nächster ganzer Befehl. `None`: Es kommt nichts mehr.
    pub fn parse(source: &'a mut dyn Lines) -> Result<Option<Node>> {
        let Some(line) = source.next() else { return Ok(None) };
        let mut parser = Parser { source, line: line.chars().collect(), at: 0, depth: 0 };
        parser.skip();
        if parser.peek().is_none() {
            return Ok(Some(Node::Nothing));
        }
        let node = parser.sequence()?;
        match parser.peek() {
            None => Ok(Some(node)),
            Some(_) => Err(parser.wrong()),
        }
    }

    fn peek(&self) -> Option<char> {
        self.line.get(self.at).copied()
    }
    fn skip(&mut self) {
        while self.peek().is_some_and(is_gap) {
            self.at += 1;
        }
    }
    fn next_line(&mut self) -> bool {
        let Some(line) = self.source.next() else { return false };
        (self.line, self.at) = (line.chars().collect(), 0);
        true
    }
    /// Alles, was an dieser Stelle stört
    fn wrong(&self) -> Wrong {
        let rest = &self.line[self.at.min(self.line.len())..];
        let length = match rest {
            [a, b, ..] if a == b && matches!(a, '&' | '|') => 2,
            [a, ..] if matches!(a, '&' | '|' | '(' | ')' | '<' | '>') => 1,
            _ => rest.iter().position(|&c| is_gap(c) || matches!(c, '&' | '|' | ')' | '<' | '>')).unwrap_or(rest.len()),
        };
        Wrong(rest[..length].iter().collect())
    }
    /// Steht hier dieses Wort? Groß und klein ist egal.
    fn is_word(&self, word: &str) -> bool {
        let rest = &self.line[self.at..];
        rest.len() >= word.len() && rest.iter().zip(word.chars()).all(|(a, b)| a.eq_ignore_ascii_case(&b))
            && rest.get(word.len()).is_none_or(|&c| is_gap(c) || matches!(c, '(' | '/' | '"' | '&' | '|' | '<' | '>' | ')'))
    }
    fn take_word(&mut self, word: &str) -> bool {
        let found = self.is_word(word);
        if found {
            self.at += word.len();
            self.skip();
        }
        found
    }

    fn sequence(&mut self) -> Result<Node> {
        self.chain(Link::Always)
    }
    fn chain(&mut self, link: Link) -> Result<Node> {
        let (tighter, sign): (_, &[char]) = match link {
            Link::Always => (Some(Link::Or), &['&']),
            Link::Or => (Some(Link::And), &['|', '|']),
            Link::And => (Some(Link::Pipe), &['&', '&']),
            Link::Pipe => (None, &['|']),
        };
        let mut left = match tighter {
            Some(tighter) => self.chain(tighter)?,
            None => self.command()?,
        };
        loop {
            self.skip();
            let rest = &self.line[self.at..];
            // Ein einzelnes Zeichen darf nicht der Anfang eines doppelten sein.
            if !rest.starts_with(sign) || sign.len() == 1 && rest.get(1) == Some(&sign[0]) {
                return Ok(left);
            }
            self.at += sign.len();
            self.skip();
            let ends = self.peek().is_none() || self.peek() == Some(')') && self.depth > 0;
            if ends && link == Link::Always {
                return Ok(left);
            }
            if ends {
                return Err(self.wrong());
            }
            let right = match tighter {
                Some(tighter) => self.chain(tighter)?,
                None => self.command()?,
            };
            left = Node::Chain(link, Box::new(left), Box::new(right));
        }
    }

    fn command(&mut self) -> Result<Node> {
        let mut routes = Vec::new();
        loop {
            self.skip();
            match self.peek() {
                Some('<' | '>') => self.route(None, &mut routes)?,
                Some(c) if c.is_ascii_digit() && matches!(self.line.get(self.at + 1), Some('<' | '>')) => {
                    self.at += 1;
                    self.route(c.to_digit(10), &mut routes)?;
                }
                _ => break,
            }
        }
        match self.peek() {
            Some('@') => {
                self.at += 1;
                return Ok(Node::Quiet(Box::new(self.command()?)));
            }
            Some('(') => return self.block(routes),
            // Sprungziele und eine Klammer zu viel gelten als Bemerkung.
            Some(':') => {
                self.at = self.line.len();
                return Ok(Node::Nothing);
            }
            Some(')') if self.depth == 0 => {
                self.at = self.line.len();
                return Ok(Node::Nothing);
            }
            Some('&' | '|' | ')') => return Err(self.wrong()),
            None if routes.is_empty() => return Err(self.wrong()),
            _ => {}
        }
        if self.is_word("if") {
            return self.condition();
        }
        if self.is_word("for") {
            return self.repeat();
        }
        if self.is_word("rem") {
            return Ok(self.remark());
        }
        let text = self.text(&mut routes)?;
        Ok(Node::Simple(text, routes))
    }
    /// Der Rest der Zeile gehört dazu, auch `&`. Nur wenn das erste Wort mit `^` endet, geht es in der nächsten weiter.
    fn remark(&mut self) -> Node {
        let start = self.at;
        self.at += 3;
        self.skip();
        let word = self.line[self.at..].iter().position(|&c| is_gap(c)).map_or(self.line.len(), |end| self.at + end);
        let more = word == self.line.len() && self.line.last() == Some(&'^');
        let text = self.line[start..].iter().collect();
        self.at = self.line.len();
        if more && self.next_line() {
            self.at = self.line.len();
        }
        Node::Simple(text, Vec::new())
    }

    /// Text eines Befehls bis zum Ende. Umleitungen darin kommen nach `routes`.
    fn text(&mut self, routes: &mut Vec<Route>) -> Result<String> {
        let mut text: Vec<char> = Vec::new();
        let mut quoted = false;
        // Ab hier steht nichts Ausdrückliches mehr vor dem letzten Zeichen.
        let mut plain = 0;
        // Hier endete gerade eine Umleitung, und die nächste folgt.
        let mut chained = None;
        while let Some(c) = self.peek() {
            match c {
                '"' => quoted = !quoted,
                _ if quoted => {}
                '^' => {
                    if let Some(c) = self.escaped() {
                        text.push(c);
                    }
                    plain = text.len();
                    continue;
                }
                '&' | '|' => break,
                ')' if self.depth > 0 => break,
                '<' | '>' => {
                    let digit = text.last().and_then(|c| c.to_digit(10)).filter(|_| text.len() > plain && (text.len() == 1 || is_gap(text[text.len() - 2]) || chained == Some(text.len() - 1)));
                    if digit.is_some() {
                        text.pop();
                    }
                    self.route(digit, routes)?;
                    plain = text.len();
                    // Lücken zwischen zwei Umleitungen fallen weg, alle anderen bleiben im Text.
                    let gap = self.line[self.at..].iter().take_while(|&&c| is_gap(c)).count();
                    let next = |at: usize| self.line.get(self.at + gap + at).copied();
                    if matches!(next(0), Some('<' | '>')) || next(0).is_some_and(|c| c.is_ascii_digit()) && gap > 0 && matches!(next(1), Some('<' | '>')) {
                        self.at += gap;
                        chained = Some(plain);
                    }
                    continue;
                }
                _ => {}
            }
            text.push(c);
            self.at += 1;
        }
        Ok(text.into_iter().collect())
    }
    /// Das Zeichen nach `^` gilt so, wie es dasteht. Am Ende der Zeile geht es in der nächsten weiter.
    fn escaped(&mut self) -> Option<char> {
        self.at += 1;
        if self.peek().is_none() && !self.next_line() {
            return None;
        }
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }
    fn route(&mut self, channel: Option<u32>, routes: &mut Vec<Route>) -> Result<()> {
        let reads = self.peek() == Some('<');
        self.at += 1;
        let mut way = if reads { Way::Read } else { Way::Write };
        if !reads && self.peek() == Some('>') {
            self.at += 1;
            way = Way::Append;
        }
        let channel = channel.unwrap_or(if reads { 0 } else { 1 }) as usize;
        if self.peek() == Some('&') {
            let digit = self.line.get(self.at + 1).and_then(|c| c.to_digit(10));
            let Some(digit) = digit else { return Err(self.wrong()) };
            self.at += 2;
            routes.push(Route { channel, way: Way::Same(digit as usize), target: String::new() });
            return Ok(());
        }
        self.skip();
        let target = self.word()?;
        if target.is_empty() {
            return Err(self.wrong());
        }
        routes.push(Route { channel, way, target });
        Ok(())
    }
    /// Ein Wort, Anführungszeichen bleiben dran.
    fn word(&mut self) -> Result<String> {
        let (mut word, mut quoted) = (String::new(), false);
        while let Some(c) = self.peek() {
            match c {
                '"' => quoted = !quoted,
                _ if quoted => {}
                '^' => {
                    word.extend(self.escaped());
                    continue;
                }
                '&' | '|' | '<' | '>' | '(' if !(c == '(' && !word.is_empty()) => break,
                ')' if self.depth > 0 => break,
                _ if is_gap(c) => break,
                _ => {}
            }
            word.push(c);
            self.at += 1;
        }
        Ok(word)
    }

    fn block(&mut self, mut routes: Vec<Route>) -> Result<Node> {
        self.at += 1;
        self.depth += 1;
        let mut nodes = Vec::new();
        loop {
            self.skip();
            match self.peek() {
                None => {
                    if !self.next_line() {
                        return Err(Wrong(String::new()));
                    }
                }
                Some(')') if nodes.is_empty() => return Err(self.wrong()),
                Some(')') => break,
                Some(_) => {
                    nodes.push(self.sequence()?);
                    self.skip();
                    if !matches!(self.peek(), None | Some(')')) {
                        return Err(self.wrong());
                    }
                }
            }
        }
        self.at += 1;
        self.depth -= 1;
        loop {
            self.skip();
            match self.peek() {
                Some('<' | '>') => self.route(None, &mut routes)?,
                Some(c) if c.is_ascii_digit() && matches!(self.line.get(self.at + 1), Some('<' | '>')) => {
                    self.at += 1;
                    self.route(c.to_digit(10), &mut routes)?;
                }
                None | Some('&' | '|') => break,
                Some(')') if self.depth > 0 => break,
                Some(_) if self.is_word("else") => break,
                Some(_) => return Err(self.wrong()),
            }
        }
        Ok(Node::Block(nodes, routes))
    }

    fn condition(&mut self) -> Result<Node> {
        self.at += 2;
        self.skip();
        let (mut not, mut fold) = (false, false);
        loop {
            if self.take_word("/i") {
                fold = true;
            } else if self.take_word("not") {
                not = !not;
            } else {
                break;
            }
        }
        let test = self.test()?;
        self.skip();
        if self.peek().is_none() {
            return Err(self.wrong());
        }
        let then = self.body()?;
        self.skip();
        let mut other = None;
        if self.take_word("else") {
            if self.peek().is_none() {
                return Err(self.wrong());
            }
            other = Some(Box::new(self.body()?));
        }
        Ok(Node::If(If { not, fold, test, then: Box::new(then), other }))
    }
    fn body(&mut self) -> Result<Node> {
        self.sequence()
    }
    fn test(&mut self) -> Result<Test> {
        for (name, make) in [("errorlevel", Test::ErrorLevel as fn(String) -> Test), ("exist", Test::Exist), ("defined", Test::Defined), ("cmdextversion", Test::Version)] {
            if self.take_word(name) {
                let word = self.word()?;
                return if word.is_empty() { Err(self.wrong()) } else { Ok(make(word)) };
            }
        }
        let left = self.word()?;
        while self.peek().is_some_and(|c| is_gap(c) && c != '=') {
            self.at += 1;
        }
        if self.line[self.at..].starts_with(&['=', '=']) {
            self.at += 2;
            self.skip();
            let right = self.word()?;
            return if right.is_empty() { Err(self.wrong()) } else { Ok(Test::Compare(left, "==".into(), right)) };
        }
        let how = self.word()?.to_ascii_uppercase();
        if left.is_empty() || !matches!(&how[..], "EQU" | "NEQ" | "LSS" | "LEQ" | "GTR" | "GEQ") {
            return Err(if how.is_empty() { self.wrong() } else { Wrong(how) });
        }
        self.skip();
        let right = self.word()?;
        if right.is_empty() { Err(self.wrong()) } else { Ok(Test::Compare(left, how, right)) }
    }

    fn repeat(&mut self) -> Result<Node> {
        self.at += 3;
        self.skip();
        let (mut over, mut options) = (Over::Items, String::new());
        while self.peek() == Some('/') {
            let kind = self.word()?;
            self.skip();
            over = match (&kind.to_ascii_lowercase()[..], over) {
                ("/d", Over::Tree) => Over::TreeFolders,
                ("/d", _) => Over::Folders,
                ("/r", before) => {
                    if !matches!(self.peek(), Some('%' | '/')) {
                        options = self.word()?;
                        self.skip();
                    }
                    if before == Over::Folders { Over::TreeFolders } else { Over::Tree }
                }
                ("/l", _) => Over::Numbers,
                ("/f", _) => {
                    if self.peek() != Some('%') {
                        options = self.word()?;
                        self.skip();
                    }
                    Over::Lines
                }
                _ => return Err(Wrong(kind)),
            };
        }
        let name = match self.line[self.at..] {
            ['%', name, ..] if !is_gap(name) => name,
            _ => return Err(self.wrong()),
        };
        self.at += 2;
        self.skip();
        if !self.take_word("in") || self.peek() != Some('(') {
            return Err(self.wrong());
        }
        self.at += 1;
        let (mut set, mut quoted) = (String::new(), false);
        loop {
            let Some(c) = self.peek() else {
                quoted = false;
                set.push(' ');
                if !self.next_line() {
                    return Err(Wrong(String::new()));
                }
                continue;
            };
            match c {
                '"' => quoted = !quoted,
                _ if quoted => {}
                '^' => {
                    set.extend(self.escaped());
                    continue;
                }
                ')' => break,
                _ => {}
            }
            set.push(c);
            self.at += 1;
        }
        self.at += 1;
        self.skip();
        if !self.take_word("do") || self.peek().is_none() {
            return Err(self.wrong());
        }
        Ok(Node::For(For { over, options, name, set, body: Box::new(self.body()?) }))
    }
}

/// Schreibt einen Befehl wieder hin, zum Anzeigen oder (`again`) für eine eigene Eingabezeile. Ein `^` ist da schon weg,
/// Zeichen dahinter gelten dann also doch. Das ist bei Windows genauso, Skripte schreiben deshalb `^^^&`.
pub fn show(node: &Node, again: bool) -> String {
    let routed = |routes: &[Route]| routes.iter().map(|route| {
        let sign = match route.way {
            Way::Read => "<",
            Way::Append => ">>",
            Way::Write => ">",
            Way::Same(other) => return format!("{}{}&{other} ", route.channel, if route.channel == 0 { "<" } else { ">" }),
        };
        format!("{}{sign}{} ", route.channel, route.target)
    }).collect::<String>();
    match node {
        Node::Nothing => String::new(),
        Node::Quiet(inner) => format!("@{}", show(inner, again)),
        Node::Simple(line, routes) if again || !routes.is_empty() => format!("{} {}", line.trim_end(), routed(routes)),
        Node::Simple(line, _) => format!("{line} "),
        Node::Block(nodes, routes) => {
            let inner = nodes.iter().filter(|node| !matches!(node, Node::Nothing)).map(|node| show(node, again)).collect::<Vec<_>>();
            let (start, sign, end) = if again { ("", "&", "") } else if inner.len() > 1 { ("\r\n", " \r\n ", "\r\n") } else { ("", "", "") };
            format!("({start}{}{end}) {}", inner.join(sign), routed(routes))
        }
        Node::Chain(link, left, right) => {
            let sign = match link {
                Link::Always => "&",
                Link::Or => "||",
                Link::And => "&&",
                Link::Pipe => "|",
            };
            format!("{}{}{sign} {}", show(left, again), if again { "" } else { " " }, show(right, again))
        }
        Node::If(found) => {
            let test = match &found.test {
                Test::ErrorLevel(word) => format!("errorlevel {}", word),
                Test::Exist(word) => format!("exist {}", word),
                Test::Defined(word) => format!("defined {}", word),
                Test::Version(word) => format!("cmdextversion {}", word),
                Test::Compare(left, how, right) => format!("{} {how} {}", left, right),
            };
            let other = found.other.as_ref().map_or(String::new(), |other| format!(" else {}", show(other, again)));
            format!("if {}{}{test} {}{other}", if found.fold { "/i " } else { "" }, if found.not { "not " } else { "" }, show(&found.then, again))
        }
        Node::For(found) => {
            let kind = match found.over {
                Over::Items => "",
                Over::Folders => "/d ",
                Over::Tree => "/r ",
                Over::TreeFolders => "/r /d ",
                Over::Numbers => "/l ",
                Over::Lines => "/f ",
            };
            let options = if found.options.is_empty() { String::new() } else { format!("{} ", found.options) };
            format!("for {kind}{options}%{} in ({}) do {}", found.name, found.set, show(&found.body, again))
        }
    }
}
