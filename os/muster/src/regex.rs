// SPDX-License-Identifier: GPL-2.0-or-later
//! Reguläre Ausdrücke, die nie hängen bleiben: Alle Möglichkeiten laufen gleichzeitig Zeichen für Zeichen durch den Text, zurückgesprungen
//! wird nicht. Die Zeit wächst darum nur mit der Länge des Textes. Rückverweise und Umsehen (`\1`, `(?=…)`) gehen so nicht und werden abgelehnt.
//!
//! Bei mehreren Treffern an einer Stelle gewinnt der, den Perl und JavaScript auch nehmen. `^` und `$` gelten an jeder Zeile.
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use core::ops::Range;

/// Mehr Schritte bekommt kein Ausdruck, `(a{999}){999}` wäre sonst riesig.
const STEPS: usize = 20_000;
const DEPTH: usize = 100;
const NONE: usize = usize::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Digit,
    Word,
    Space,
    Letter,
    Number,
    Upper,
    Lower,
}
impl Kind {
    fn has(self, c: char) -> bool {
        match self {
            Kind::Digit => c.is_ascii_digit(),
            Kind::Word => is_word(c),
            Kind::Space => c.is_whitespace(),
            Kind::Letter => c.is_alphabetic(),
            Kind::Number => c.is_numeric(),
            Kind::Upper => c.is_uppercase(),
            Kind::Lower => c.is_lowercase(),
        }
    }
}

#[derive(Clone, Debug)]
enum Item {
    Range(char, char),
    /// Art und ob sie umgekehrt gilt, wie `\D`
    Kind(Kind, bool),
}
#[derive(Clone, Debug)]
struct Class {
    items: Vec<Item>,
    not: bool,
}
impl Class {
    fn has(&self, c: char, fold: bool) -> bool {
        let one = |c: char| {
            self.items.iter().any(|item| match item {
                Item::Range(low, high) => (*low..=*high).contains(&c),
                Item::Kind(kind, not) => kind.has(c) != *not,
            })
        };
        (one(c) || fold && (one(lower(c)) || one(upper(c)))) != self.not
    }
}

#[derive(Clone, Debug)]
enum Step {
    Char(char),
    Any,
    Class(Class),
    /// Zuerst der erste Weg, dann der zweite
    Split(usize, usize),
    Jump(usize),
    Save(usize),
    LineStart,
    LineEnd,
    /// Wortgrenze, oder gerade keine
    Edge(bool),
    Match,
}

enum Node {
    Empty,
    Step(Step),
    Cat(Vec<Node>),
    Alt(Vec<Node>),
    Group(Box<Node>, usize),
    Repeat { node: Box<Node>, min: u32, max: Option<u32>, greedy: bool },
}

pub(crate) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn single(mut chars: impl Iterator<Item = char>, or: char) -> char {
    match (chars.next(), chars.next()) {
        (Some(c), None) => c,
        _ => or,
    }
}
fn lower(c: char) -> char {
    single(c.to_lowercase(), c)
}
fn upper(c: char) -> char {
    single(c.to_uppercase(), c)
}

/// Sonderzeichen mit `\` davor, damit sie nur sich selbst meinen
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if r"\.+*?()|[]{}^$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    groups: usize,
    depth: usize,
}
impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }
    fn eat(&mut self, text: &str) -> bool {
        let fits = text.chars().enumerate().all(|(i, c)| self.chars.get(self.at + i) == Some(&c));
        if fits {
            self.at += text.chars().count();
        }
        fits
    }

    fn alternatives(&mut self) -> Result<Node, String> {
        self.depth += 1;
        if self.depth > DEPTH {
            return Err("Zu viele Klammern ineinander.".into());
        }
        let mut all = vec![self.sequence()?];
        while self.eat("|") {
            all.push(self.sequence()?);
        }
        self.depth -= 1;
        Ok(if all.len() == 1 { all.remove(0) } else { Node::Alt(all) })
    }

    fn sequence(&mut self) -> Result<Node, String> {
        let mut all = Vec::new();
        while let Some(c) = self.peek().filter(|c| !matches!(c, '|' | ')')) {
            self.at += 1;
            let mut node = self.atom(c)?;
            while let Some((min, max)) = self.count()? {
                if matches!(node, Node::Repeat { .. }) {
                    return Err("Zwei Wiederholungen direkt hintereinander.".into());
                }
                node = Node::Repeat { node: Box::new(node), min, max, greedy: !self.eat("?") };
            }
            all.push(node);
        }
        Ok(match all.len() {
            0 => Node::Empty,
            1 => all.remove(0),
            _ => Node::Cat(all),
        })
    }

    /// `*`, `+`, `?` oder `{2,4}`. Eine geschweifte Klammer mit etwas anderem darin ist nur eine Klammer.
    fn count(&mut self) -> Result<Option<(u32, Option<u32>)>, String> {
        for (sign, count) in [("*", (0, None)), ("+", (1, None)), ("?", (0, Some(1)))] {
            if self.eat(sign) {
                return Ok(Some(count));
            }
        }
        let start = self.at;
        if self.eat("{") {
            if let Some(min) = self.number() {
                let max = if self.eat(",") { self.number() } else { Some(min) };
                if self.eat("}") {
                    if max.is_some_and(|max| max < min) {
                        return Err(format!("Bei {{{min},{}}} ist die erste Zahl größer.", max.unwrap_or(0)));
                    }
                    return Ok(Some((min, max)));
                }
            }
        }
        self.at = start;
        Ok(None)
    }
    fn number(&mut self) -> Option<u32> {
        let mut value = None;
        while let Some(digit) = self.peek().and_then(|c| c.to_digit(10)) {
            self.at += 1;
            value = Some(value.unwrap_or(0u32).saturating_mul(10).saturating_add(digit));
        }
        value
    }

    fn atom(&mut self, c: char) -> Result<Node, String> {
        Ok(Node::Step(match c {
            '.' => Step::Any,
            '^' => Step::LineStart,
            '$' => Step::LineEnd,
            '[' => Step::Class(self.class()?),
            '(' => return self.group(),
            '*' | '+' | '?' => return Err(format!("Vor „{c}“ fehlt, was sich wiederholen soll.")),
            '\\' if self.eat("b") => Step::Edge(true),
            '\\' if self.eat("B") => Step::Edge(false),
            '\\' => match self.escaped()? {
                Item::Range(c, _) => Step::Char(c),
                item => Step::Class(Class { items: vec![item], not: false }),
            },
            c => Step::Char(c),
        }))
    }

    fn group(&mut self) -> Result<Node, String> {
        let mut number = None;
        if self.eat("?") {
            if ["=", "!", "<=", "<!"].iter().any(|sign| self.eat(sign)) {
                return Err("Umsehen wie (?=…) geht hier nicht.".into());
            }
            if !self.eat(":") {
                if !(self.eat("P<") || self.eat("<")) {
                    return Err("Diese Art von Klammer gibt es hier nicht.".into());
                }
                while self.peek().is_some_and(is_word) {
                    self.at += 1;
                }
                if !self.eat(">") {
                    return Err("Beim Namen der Klammer fehlt „>“.".into());
                }
                number = Some(());
            }
        } else {
            number = Some(());
        }
        let number = number.map(|()| {
            self.groups += 1;
            self.groups
        });
        let inner = self.alternatives()?;
        if !self.eat(")") {
            return Err("Eine Klammer „(“ ist nicht geschlossen.".into());
        }
        Ok(match number {
            Some(number) => Node::Group(Box::new(inner), number),
            None => inner,
        })
    }

    fn class(&mut self) -> Result<Class, String> {
        let not = self.eat("^");
        let mut items = Vec::new();
        loop {
            let c = self.peek().ok_or("Eine Klammer „[“ ist nicht geschlossen.")?;
            self.at += 1;
            let item = match c {
                ']' if !items.is_empty() => return Ok(Class { items, not }),
                '\\' if self.eat("b") => Item::Range('\u{8}', '\u{8}'),
                '\\' => self.escaped()?,
                c => Item::Range(c, c),
            };
            // `a-z`, aber nicht `[\w-]` und nicht `[a-]`
            let until = self.peek() == Some('-') && self.chars.get(self.at + 1).is_some_and(|c| *c != ']');
            match item {
                Item::Range(low, _) if until => {
                    self.at += 1;
                    let c = self.peek().unwrap_or('-');
                    self.at += 1;
                    let high = if c == '\\' { self.escaped()? } else { Item::Range(c, c) };
                    match high {
                        Item::Range(high, _) if high >= low => items.push(Item::Range(low, high)),
                        Item::Range(high, _) => return Err(format!("Der Bereich {low}-{high} ist verkehrt herum.")),
                        kind => items.extend([Item::Range(low, low), Item::Range('-', '-'), kind]),
                    }
                }
                item => items.push(item),
            }
        }
    }

    fn escaped(&mut self) -> Result<Item, String> {
        let c = self.peek().ok_or("Am Ende steht ein einzelnes „\\“.")?;
        self.at += 1;
        let one = |c| Ok(Item::Range(c, c));
        match c {
            'd' | 'D' => Ok(Item::Kind(Kind::Digit, c == 'D')),
            'w' | 'W' => Ok(Item::Kind(Kind::Word, c == 'W')),
            's' | 'S' => Ok(Item::Kind(Kind::Space, c == 'S')),
            'p' | 'P' => {
                for (name, kind) in [("{L}", Kind::Letter), ("{N}", Kind::Number), ("{Lu}", Kind::Upper), ("{Ll}", Kind::Lower)] {
                    if self.eat(name) {
                        return Ok(Item::Kind(kind, c == 'P'));
                    }
                }
                Err("Von \\p{…} gibt es hier nur L, N, Lu und Ll.".into())
            }
            'n' => one('\n'),
            't' => one('\t'),
            'r' => one('\r'),
            'f' => one('\u{c}'),
            'v' => one('\u{b}'),
            '0' => one('\0'),
            'x' => self.hex(2).and_then(one),
            'u' if self.eat("{") => {
                let c = self.hex(6)?;
                if self.eat("}") {
                    one(c)
                } else {
                    Err("Bei \\u{…} fehlt „}“.".into())
                }
            }
            'u' => self.hex(4).and_then(one),
            '1'..='9' => Err(format!("Der Rückverweis \\{c} geht hier nicht.")),
            c if c.is_ascii_alphanumeric() => Err(format!("„\\{c}“ gibt es nicht.")),
            c => one(c),
        }
    }
    fn hex(&mut self, most: usize) -> Result<char, String> {
        let mut value = 0;
        let mut count = 0;
        while let Some(digit) = self.peek().and_then(|c| c.to_digit(16)).filter(|_| count < most) {
            value = value * 16 + digit;
            count += 1;
            self.at += 1;
        }
        // Mit Klammern sind es ein bis sechs Stellen, sonst genau so viele.
        if count == 0 || most < 6 && count < most {
            return Err("Nach \\x oder \\u fehlt die Nummer des Zeichens.".into());
        }
        char::from_u32(value).ok_or_else(|| "Dieses Zeichen gibt es nicht.".into())
    }
}

#[derive(Default)]
struct Builder {
    steps: Vec<Step>,
    work: usize,
}
impl Builder {
    fn push(&mut self, step: Step) -> Result<usize, String> {
        self.steps.push(step);
        self.busy()?;
        Ok(self.steps.len() - 1)
    }
    /// Zählt auch Wiederholungen von nichts mit, sonst rechnete `((){999}){999}` ewig.
    fn busy(&mut self) -> Result<(), String> {
        self.work += 1;
        if self.work > STEPS {
            return Err("Der Ausdruck ist zu groß.".into());
        }
        Ok(())
    }
    fn split(&mut self, at: usize, body: usize, out: usize, greedy: bool) {
        self.steps[at] = if greedy { Step::Split(body, out) } else { Step::Split(out, body) };
    }
    fn add(&mut self, node: &Node) -> Result<(), String> {
        match node {
            Node::Empty => {}
            Node::Step(step) => {
                self.push(step.clone())?;
            }
            Node::Cat(all) => {
                for node in all {
                    self.add(node)?;
                }
            }
            Node::Alt(all) => {
                let mut ends = Vec::new();
                for (i, node) in all.iter().enumerate() {
                    if i + 1 == all.len() {
                        self.add(node)?;
                        break;
                    }
                    let split = self.push(Step::Match)?;
                    self.add(node)?;
                    ends.push(self.push(Step::Match)?);
                    self.split(split, split + 1, self.steps.len(), true);
                }
                let end = self.steps.len();
                for at in ends {
                    self.steps[at] = Step::Jump(end);
                }
            }
            Node::Group(node, number) => {
                self.push(Step::Save(number * 2))?;
                self.add(node)?;
                self.push(Step::Save(number * 2 + 1))?;
            }
            Node::Repeat { node, min, max, greedy } => {
                for _ in 0..*min {
                    self.busy()?;
                    self.add(node)?;
                }
                let Some(max) = max else {
                    let split = self.push(Step::Match)?;
                    self.add(node)?;
                    self.push(Step::Jump(split))?;
                    self.split(split, split + 1, self.steps.len(), *greedy);
                    return Ok(());
                };
                let mut splits = Vec::new();
                for _ in *min..*max {
                    splits.push(self.push(Step::Match)?);
                    self.add(node)?;
                }
                let end = self.steps.len();
                for at in splits {
                    self.split(at, at + 1, end, *greedy);
                }
            }
        }
        Ok(())
    }
}

/// Was ein Treffer gefunden hat. Nummer 0 ist der ganze Treffer.
#[derive(Clone, Debug, PartialEq)]
pub struct Captures(Vec<usize>);
impl Captures {
    pub fn get(&self, number: usize) -> Option<Range<usize>> {
        let (start, end) = (*self.0.get(number * 2)?, *self.0.get(number * 2 + 1)?);
        (start != NONE && end != NONE).then_some(start..end)
    }
    pub fn whole(&self) -> Range<usize> {
        self.0[0]..self.0[1]
    }
    pub fn len(&self) -> usize {
        self.0.len() / 2
    }
    pub fn is_empty(&self) -> bool {
        false
    }
}

#[derive(Clone, Debug)]
pub struct Regex {
    steps: Vec<Step>,
    slots: usize,
    fold: bool,
    /// Der ganze Ausdruck ist nur dieser Text
    plain: Option<String>,
    /// Mit welchen Bytes ein Treffer anfangen kann. `None`, wenn er auch leer sein kann
    first: Option<Box<[bool; 256]>>,
}

/// Die laufenden Möglichkeiten, die beste zuerst. Jede merkt sich, wo ihre Klammern anfangen und enden.
struct Threads {
    list: Vec<usize>,
    /// Bei welchem Zeichen ein Schritt zuletzt dazukam, damit er es nur einmal tut
    seen: Vec<usize>,
    slots: Vec<usize>,
}
enum Todo {
    Go(usize),
    Put(usize, usize),
}

impl Regex {
    /// Ein Fehler ist ein Satz für den Benutzer. `(?i)` am Anfang geht auch.
    pub fn new(source: &str, ignore_case: bool) -> Result<Regex, String> {
        let mut parser = Parser { chars: source.chars().collect(), at: 0, groups: 0, depth: 0 };
        let fold = parser.eat("(?i)") || ignore_case;
        let node = parser.alternatives()?;
        if parser.peek().is_some() {
            return Err("Eine Klammer „)“ ist zu viel.".into());
        }
        let mut builder = Builder::default();
        builder.push(Step::Save(0))?;
        builder.add(&node)?;
        builder.push(Step::Save(1))?;
        builder.push(Step::Match)?;
        let mut regex = Regex { steps: builder.steps, slots: (parser.groups + 1) * 2, fold, plain: None, first: None };
        let text: String = regex.steps.iter().filter_map(|step| if let Step::Char(c) = step { Some(*c) } else { None }).collect();
        if !fold && !text.is_empty() && text.chars().count() + 3 == regex.steps.len() {
            regex.plain = Some(text);
        }
        regex.first = regex.first_bytes();
        Ok(regex)
    }

    fn first_bytes(&self) -> Option<Box<[bool; 256]>> {
        let mut bytes = Box::new([false; 256]);
        let mut seen = vec![false; self.steps.len()];
        let mut todo = vec![0];
        while let Some(at) = todo.pop() {
            if core::mem::replace(&mut seen[at], true) {
                continue;
            }
            match &self.steps[at] {
                Step::Match => return None,
                Step::Jump(to) => todo.push(*to),
                Step::Split(one, two) => todo.extend([*one, *two]),
                Step::Save(_) | Step::LineStart | Step::LineEnd | Step::Edge(_) => todo.push(at + 1),
                step => {
                    for (byte, can) in bytes.iter_mut().enumerate() {
                        // Alles jenseits von ASCII bleibt möglich, genau geprüft wird danach ohnehin.
                        *can |= byte >= 128 || self.takes(step, char::from(byte as u8));
                    }
                }
            }
        }
        Some(bytes)
    }

    fn takes(&self, step: &Step, c: char) -> bool {
        match step {
            Step::Char(want) => *want == c || self.fold && lower(*want) == lower(c),
            Step::Any => c != '\n' && c != '\r',
            Step::Class(class) => class.has(c, self.fold),
            _ => false,
        }
    }

    pub fn is_match(&self, text: &str) -> bool {
        self.captures_at(text, 0).is_some()
    }

    /// Der erste Treffer ab `from`. Was davor steht, zählt für `^` und Wortgrenzen mit.
    pub fn captures_at(&self, text: &str, from: usize) -> Option<Captures> {
        if !text.is_char_boundary(from) {
            return None;
        }
        if let Some(plain) = &self.plain {
            let start = from + text[from..].find(plain.as_str())?;
            return Some(Captures(vec![start, start + plain.len()]));
        }
        let count = self.steps.len();
        let new = || Threads { list: Vec::with_capacity(count), seen: vec![NONE; count], slots: vec![NONE; count * self.slots] };
        let (mut now, mut next) = (new(), new());
        let mut slots = vec![NONE; self.slots];
        let mut found = None;
        let mut todo = Vec::new();
        let mut before = text[..from].chars().next_back();
        let mut at = from;
        loop {
            if now.list.is_empty() {
                if found.is_some() {
                    break;
                }
                if let Some(first) = &self.first {
                    let skip = text.as_bytes()[at..].iter().position(|byte| first[usize::from(*byte)])?;
                    // Mitten in einem Zeichen gilt jedes Byte als möglich, übersprungen wird also nur bis zu seinem Anfang.
                    if skip > 0 {
                        at += skip;
                        before = text[..at].chars().next_back();
                    }
                }
            }
            let c = text[at..].chars().next();
            if found.is_none() {
                slots.fill(NONE);
                self.follow(0, &mut now, &mut slots, &mut todo, (text, at, before, c));
            }
            next.list.clear();
            let after = at + c.map_or(1, char::len_utf8);
            let then = text.get(after..).and_then(|rest| rest.chars().next());
            for i in 0..now.list.len() {
                let step = now.list[i];
                let own = step * self.slots..(step + 1) * self.slots;
                if matches!(self.steps[step], Step::Match) {
                    found = Some(Captures(now.slots[own].to_vec()));
                    // Was danach kommt, ist weniger gut.
                    break;
                }
                if c.is_some_and(|c| self.takes(&self.steps[step], c)) {
                    slots.copy_from_slice(&now.slots[own]);
                    self.follow(step + 1, &mut next, &mut slots, &mut todo, (text, after, c, then));
                }
            }
            if c.is_none() {
                break;
            }
            core::mem::swap(&mut now, &mut next);
            before = c;
            at = after;
        }
        found
    }

    /// Geht alle Schritte ohne Zeichen und hängt an, wo es mit dem nächsten Zeichen weitergeht.
    fn follow(&self, start: usize, to: &mut Threads, slots: &mut [usize], todo: &mut Vec<Todo>, (text, at, before, after): (&str, usize, Option<char>, Option<char>)) {
        todo.push(Todo::Go(start));
        while let Some(one) = todo.pop() {
            let step = match one {
                Todo::Go(step) => step,
                Todo::Put(slot, old) => {
                    slots[slot] = old;
                    continue;
                }
            };
            if core::mem::replace(&mut to.seen[step], at) == at {
                continue;
            }
            let word = |c: Option<char>| c.is_some_and(is_word);
            let on = match &self.steps[step] {
                Step::Jump(to) => {
                    todo.push(Todo::Go(*to));
                    false
                }
                Step::Split(one, two) => {
                    todo.push(Todo::Go(*two));
                    todo.push(Todo::Go(*one));
                    false
                }
                Step::Save(slot) => {
                    todo.push(Todo::Put(*slot, slots[*slot]));
                    slots[*slot] = at;
                    true
                }
                Step::LineStart => before.is_none_or(|c| c == '\n'),
                Step::LineEnd => match after {
                    None | Some('\n') => true,
                    Some('\r') => text[at..].starts_with("\r\n"),
                    _ => false,
                },
                Step::Edge(edge) => (word(before) != word(after)) == *edge,
                _ => {
                    to.slots[step * self.slots..(step + 1) * self.slots].copy_from_slice(slots);
                    to.list.push(step);
                    false
                }
            };
            if on {
                todo.push(Todo::Go(step + 1));
            }
        }
    }
}
