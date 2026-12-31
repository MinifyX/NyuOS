// SPDX-License-Identifier: GPL-2.0-or-later
//! Führt zerlegte Befehle aus und verwaltet, was dabei gilt: Skripte, Variablen, letzter Fehler, Umleitungen.
use crate::{parse::{self, is_gap, If, Lines, Link, Node, Parser, Route, Test, Way}, sys::{self, Typed}, text::{self, bare, Names}};
use alloc::{boxed::Box, format, rc::Rc, string::{String, ToString}, vec, vec::Vec};
use core::cmp::Ordering;

/// Was `setlocal` festhält
pub struct Scope {
    pub names: Vec<(String, String)>,
    pub folder: String,
    pub delayed: bool,
}
/// Ein laufendes Skript oder ein mit `call :ZIEL` gerufener Teil davon
pub struct Batch {
    pub path: String,
    pub words: Vec<String>,
    pub rest: String,
    pub lines: Rc<Vec<String>>,
    pub at: usize,
    pub scopes: Vec<Scope>,
}
pub struct Shell {
    pub echo: bool,
    /// Ausgabe in Dateien und Leitungen als UTF-16
    pub wide: bool,
    pub delayed: bool,
    pub level: i32,
    /// Ergebnis des letzten Befehls, danach gehen `&&` und `||`.
    pub result: i32,
    pub batches: Vec<Batch>,
    pub loops: Vec<(char, String)>,
    pub pushed: Vec<String>,
    /// Alles bis zum nächsten Befehl des Skripts überspringen
    pub stop: bool,
    /// Ganz aufhören, mit dieser Zahl
    pub leave: Option<i32>,
    pub typed: bool,
    /// An der Konsole von NyuOS, mit deren eigenen Befehlen
    pub nyu: bool,
    /// Die zuletzt getippte Zeile
    pub last: String,
    /// Was nach einem Tippfehler gemeint sein könnte. Gilt nur für die nächste Zeile.
    pub meant: Option<String>,
    /// Mit `title` gewählt
    pub title: Option<String>,
    /// Alles bis zurück zur Eingabe abbrechen
    pub cancel: bool,
    chance: u64,
}

impl Names for Shell {
    fn value(&self, name: &str) -> Option<String> {
        sys::env(name).or_else(|| Some(match &name.to_ascii_uppercase()[..] {
            "ERRORLEVEL" => self.level.to_string(),
            "CD" => sys::folder(),
            "DATE" => {
                let [year, month, _, day, ..] = sys::now();
                format!("{day:02}.{month:02}.{year:04}")
            }
            "TIME" => {
                let [.., hour, minute, second, part] = sys::now();
                format!("{hour:2}:{minute:02}:{second:02},{:02}", part / 10)
            }
            "RANDOM" => (self.chance >> 20 & 0x7fff).to_string(),
            "CMDCMDLINE" => sys::command_line(),
            "CMDEXTVERSION" => "2".into(),
            "HIGHESTNUMANODENUMBER" => "0".into(),
            _ => return None,
        }))
    }
    fn argument(&self, number: usize) -> Option<String> {
        self.batches.last().map(|batch| batch.words.get(number).cloned().unwrap_or_default())
    }
    fn arguments(&self) -> Option<String> {
        self.batches.last().map(|batch| batch.rest.clone())
    }
    fn script(&self) -> Option<String> {
        self.batches.last().map(|batch| batch.path.clone())
    }
}

/// Liefert die Zeilen des laufenden Skripts, sonst die getippten oder den Text von `/c`.
struct Feed<'a> {
    shell: &'a mut Shell,
    given: Option<String>,
    more: bool,
}
impl Lines for Feed<'_> {
    fn next(&mut self) -> Option<String> {
        self.shell.chance = self.shell.chance.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(sys::ticks() | 1);
        if let Some(batch) = self.shell.batches.last_mut() {
            let line = batch.lines.get(batch.at)?.clone();
            batch.at += 1;
            // Sprungziele und Bemerkungen mit `::` bleiben, wie sie sind.
            let label = line.trim_start_matches(is_gap).starts_with(':');
            return Some(if label { line } else { text::percent(&line, self.shell) });
        }
        if self.given.is_some() {
            return self.given.take().map(|line| text::percent(&line, self.shell));
        }
        if !self.shell.typed {
            return None;
        }
        let first = !core::mem::replace(&mut self.more, true);
        if !first {
            self.shell.say("Mehr? ");
        }
        let line = match if self.shell.nyu { self.shell.typed_line() } else { sys::read_line() } {
            Typed::Line(line) => line,
            Typed::End | Typed::Broken => {
                self.shell.meant = None;
                return None;
            }
        };
        // Enter auf der leeren Zeile nimmt den Vorschlag.
        let line = match self.shell.meant.take() {
            Some(meant) if first && line.trim().is_empty() => {
                self.shell.say(&format!("{meant}\r\n"));
                meant
            }
            _ => line,
        };
        self.shell.last = line.clone();
        Some(text::percent(&line, self.shell))
    }
}

/// Zerlegt an Leerzeichen und ähnlichem, Anführungszeichen halten zusammen.
pub fn words(text: &str) -> Vec<String> {
    let (mut all, mut word, mut quoted) = (Vec::new(), String::new(), false);
    for c in text.chars() {
        quoted ^= c == '"';
        if is_gap(c) && !quoted {
            if !word.is_empty() {
                all.push(core::mem::take(&mut word));
            }
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        all.push(word);
    }
    all
}
fn same(left: &str, right: &str, fold: bool) -> Ordering {
    // Wie im Wörterbuch: Groß und klein entscheidet erst, wenn sonst alles gleich ist, klein kommt zuerst.
    left.to_lowercase().cmp(&right.to_lowercase()).then_with(|| if fold { Ordering::Equal } else { right.cmp(left) })
}
/// Der Text zwischen dem ersten und dem letzten Anführungszeichen, so wie `/c` ihn versteht
fn unquoted(text: &str, always: bool) -> String {
    let Some(inner) = text.strip_prefix('"') else { return text.into() };
    let Some(last) = inner.rfind('"') else { return inner.into() };
    let whole = &inner[..last];
    if !always && !whole.contains(['"', '&', '<', '>', '(', ')', '@', '^', '|']) && whole.contains(' ') && locate(whole).is_some() {
        return text.into();
    }
    format!("{whole}{}", &inner[last + 1..])
}
/// Sucht ein Programm oder Skript, wie Windows es tut: im aktuellen Ordner, dann in `Path`, mit den Endungen aus `PATHEXT`
pub fn locate(name: &str) -> Option<String> {
    let last = name.rsplit(['\\', '/', ':']).next().filter(|last| !last.is_empty())?;
    let endings = sys::env("PATHEXT").unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into());
    let folders = if last.len() < name.len() {
        String::new()
    } else {
        // Mit dieser Variablen gilt der aktuelle Ordner nur, wenn man ihn mitnennt.
        let here = if sys::env("NoDefaultCurrentDirectoryInExePath").is_some() { "" } else { ".;" };
        format!("{here}{}", sys::env("Path").unwrap_or_default())
    };
    let folders: Vec<&str> = if folders.is_empty() { vec![""] } else { folders.split(';').map(bare).filter(|folder| !folder.is_empty()).collect() };
    let is_file = |path: &str| sys::attributes(path).is_some_and(|found| found & sys::FOLDER == 0);
    folders.iter().find_map(|folder| {
        let path = sys::full(&sys::join(folder, name));
        if last.contains('.') && is_file(&path) {
            return Some(path);
        }
        endings.split(';').filter(|ending| !ending.is_empty()).map(|ending| format!("{path}{}", ending.to_ascii_lowercase())).find(|path| is_file(path))
    })
}
pub fn is_script(path: &str) -> bool {
    path.get(path.len().saturating_sub(4)..).is_some_and(|end| end.eq_ignore_ascii_case(".bat") || end.eq_ignore_ascii_case(".cmd"))
}

impl Shell {
    pub fn say(&self, text: &str) {
        sys::write(1, text, self.wide);
    }
    /// Meldet einen Fehler. Liefert 1, das übliche Ergebnis dazu.
    pub fn complain(&self, text: &str) -> i32 {
        sys::write(2, &format!("{text}\r\n"), self.wide);
        1
    }
    /// Meldung zum letzten Fehler des Systems
    pub fn failed(&self) -> i32 {
        self.complain(&sys::message(sys::last_error()))
    }
    fn prompt(&self) -> String {
        let how = sys::env("PROMPT").unwrap_or_else(|| "$P$G".into());
        let (mut result, mut signs) = (String::new(), how.chars());
        while let Some(c) = signs.next() {
            if c != '$' {
                result.push(c);
                continue;
            }
            match signs.next().map(|c| c.to_ascii_uppercase()) {
                Some('P') => result.push_str(&sys::folder()),
                Some('G') => result.push('>'),
                Some('L') => result.push('<'),
                Some('N') => result.extend(sys::folder().chars().next()),
                Some('A') => result.push('&'),
                Some('B') => result.push('|'),
                Some('C') => result.push('('),
                Some('F') => result.push(')'),
                Some('Q') => result.push('='),
                Some('S') => result.push(' '),
                Some('$') => result.push('$'),
                Some('_') => result.push_str("\r\n"),
                Some('E') => result.push('\u{1b}'),
                Some('H') => {
                    result.pop();
                }
                Some('D') => result.push_str(&self.value("DATE").unwrap_or_default()),
                Some('T') => result.push_str(&self.value("TIME").unwrap_or_default()),
                Some('V') => result.push_str(crate::builtin::VERSION),
                Some('+') => (0..self.pushed.len()).for_each(|_| result.push('+')),
                _ => {}
            }
        }
        result
    }
    /// Auf dem Tab steht der Ordner, solange ein Programm läuft dessen Befehl, und was mit `title` gewählt ist, bleibt.
    fn name_tab(&self, running: Option<&str>) {
        if self.nyu && self.typed && !self.in_script() && self.title.is_none() {
            sys::title(running.unwrap_or(&sys::folder()));
        }
    }
    pub fn in_script(&self) -> bool {
        !self.batches.is_empty()
    }
    /// Setzt ein, was in `for` und in `!` steht.
    pub fn filled(&self, text: &str) -> String {
        let text = text::looped(text, &self.loops, self);
        if self.delayed { text::delayed(&text, self) } else { text }
    }

    /// Führt alle Zeilen aus, die gerade dran sind: das innerste Skript, die getippten oder `given`.
    pub fn run(&mut self, mut given: Option<String>) {
        let depth = self.batches.len();
        loop {
            self.stop = false;
            if self.typed && depth == 0 && given.is_none() && self.echo {
                self.name_tab(None);
                self.say(&format!("\r\n{}", self.prompt()));
            }
            let once = given.is_some();
            let parsed = Parser::parse(&mut Feed { shell: self, given: given.take(), more: false });
            match parsed {
                // Mit Strg+C gilt nicht, was bis dahin getippt war.
                _ if sys::is_broken() => {}
                Ok(None) => break,
                Ok(Some(node)) => {
                    if self.in_script() {
                        self.announce(&node, false);
                    }
                    self.execute(&node);
                }
                Err(wrong) => {
                    if wrong.0.is_empty() && self.in_script() {
                        // Das Skript hört mitten im Befehl auf.
                    } else if wrong.0.is_empty() {
                        self.complain("Der Befehl ist unvollständig.");
                    } else {
                        self.complain(&format!("\"{}\" kann hier nicht stehen.", wrong.0));
                    }
                    (self.level, self.result) = (1, 1);
                    // In einem Skript ist danach Schluss, auch für alle, die es gerufen haben.
                    if self.in_script() {
                        self.leave = Some(self.leave.unwrap_or(255));
                    }
                }
            }
            if sys::take_broken() {
                self.broken(once);
            }
            if self.leave.is_some() || self.cancel || once && depth == 0 {
                break;
            }
        }
        if depth == 0 {
            self.cancel = false;
        }
    }
    /// Strg+C: Getipptes ist damit zu Ende, bei Skripten fragen wir wie Windows.
    fn broken(&mut self, once: bool) {
        const INTERRUPTED: i32 = 0xc000_013a_u32 as i32;
        if self.in_script() {
            loop {
                self.say("Skript abbrechen (J/N)? ");
                match sys::read_line() {
                    Typed::Line(line) => match line.trim().chars().next().map(|c| c.to_ascii_lowercase()) {
                        Some('j' | 'y') => break,
                        Some('n') => return,
                        _ => {}
                    },
                    Typed::Broken => _ = sys::take_broken(),
                    Typed::End => break,
                }
            }
            self.cancel = true;
        }
        self.level = INTERRUPTED;
        if once || !self.typed {
            self.leave = Some(INTERRUPTED);
        }
    }
    /// Zeigt den Befehl vor dem Ausführen, solange `echo` an ist.
    pub fn announce(&self, node: &Node, looped: bool) {
        if self.echo && !matches!(node, Node::Nothing | Node::Quiet(_)) {
            let line = parse::show(node, false);
            let line = if looped { text::looped(&line, &self.loops, self) } else { line };
            self.say(&format!("\r\n{}{line}\r\n", self.prompt()));
        }
    }

    pub fn execute(&mut self, node: &Node) {
        if self.stop || self.cancel || self.leave.is_some() || sys::is_broken() {
            return;
        }
        match node {
            Node::Nothing => {}
            Node::Quiet(inner) => self.execute(inner),
            Node::Simple(line, routes) => {
                let line = self.filled(line);
                self.routed(routes, |shell| shell.command(&line));
            }
            Node::Block(nodes, routes) => self.routed(routes, |shell| nodes.iter().for_each(|node| shell.execute(node))),
            Node::Chain(Link::Pipe, left, right) => self.piped(left, right),
            Node::Chain(link, left, right) => {
                self.execute(left);
                if *link == Link::Or && self.result != 0 {
                    self.level = self.result;
                }
                if *link == Link::Always || (*link == Link::And) == (self.result == 0) {
                    self.execute(right);
                }
            }
            Node::If(found) => self.decide(found),
            Node::For(found) => self.repeat(found),
        }
    }
    fn decide(&mut self, found: &If) {
        let holds = match &found.test {
            Test::ErrorLevel(word) => crate::math::number(self.filled(word).trim()).is_ok_and(|wanted| self.level >= wanted),
            Test::Version(word) => crate::math::number(self.filled(word).trim()).is_ok_and(|wanted| wanted <= 2),
            Test::Defined(word) => self.value(&self.filled(word)).is_some(),
            Test::Exist(word) => {
                let path = self.filled(word);
                let path = bare(&path);
                // `ORDNER\nul` gibt es in jedem Ordner.
                match path.get(path.len().saturating_sub(4)..) {
                    Some(end) if end.eq_ignore_ascii_case("\\nul") => sys::is_folder(&path[..path.len() - 4]),
                    _ if path.contains(['*', '?']) => !sys::find(path).is_empty(),
                    _ => sys::attributes(path).is_some(),
                }
            }
            Test::Compare(left, how, right) => {
                let (left, right) = (self.filled(left), self.filled(right));
                let numbers = (crate::math::number(&left), crate::math::number(&right));
                let order = match numbers {
                    (Ok(left), Ok(right)) if how != "==" => left.cmp(&right),
                    _ => same(&left, &right, found.fold),
                };
                match &how[..] {
                    "==" | "EQU" => order.is_eq(),
                    "NEQ" => order.is_ne(),
                    "LSS" => order.is_lt(),
                    "LEQ" => order.is_le(),
                    "GTR" => order.is_gt(),
                    _ => order.is_ge(),
                }
            }
        };
        if holds != found.not {
            self.execute(&found.then);
        } else if let Some(other) = &found.other {
            self.execute(other);
        }
    }

    /// Leitet um, führt aus und stellt danach alles wieder her.
    fn routed(&mut self, routes: &[Route], work: impl FnOnce(&mut Self)) {
        let mut before: Vec<(usize, u64, u64)> = Vec::new();
        let mut fine = true;
        for route in routes {
            let new = match route.way {
                Way::Same(other) if other < 3 => sys::twin(sys::standard(other)).ok_or_else(sys::last_error),
                Way::Same(_) => Err(6),
                _ => {
                    let target = self.filled(&route.target);
                    sys::open(bare(&target), match route.way {
                        Way::Read => sys::Open::Read,
                        Way::Append => sys::Open::Append,
                        _ => sys::Open::Write,
                    })
                }
            };
            match new {
                // Weitere Kanäle benutzt hier niemand.
                Ok(new) if route.channel > 2 => sys::close(new),
                Ok(new) => {
                    before.push((route.channel, sys::standard(route.channel), new));
                    sys::set_standard(route.channel, new);
                }
                Err(error) => {
                    self.complain(&sys::message(error));
                    // Der letzte Fehler bleibt dabei, wie er war, nur `||` merkt es.
                    (self.result, fine) = (1, false);
                    break;
                }
            }
        }
        if fine {
            work(self);
        }
        for (channel, old, new) in before.into_iter().rev() {
            sys::set_standard(channel, old);
            sys::close(new);
        }
    }

    /// Startet eine Seite von `|`: Programme direkt, alles andere in einer eigenen Eingabezeile.
    fn side(&mut self, node: &Node) -> Result<u64, u32> {
        if let Node::Simple(line, routes) = node {
            let line = self.filled(line);
            let (name, rest) = split_name(&line);
            if routes.is_empty() && !crate::builtin::is_builtin(&line) {
                match locate(bare(name)) {
                    Some(path) if !is_script(&path) => return sys::start(Some(&path), &format!("{name}{rest}"), None, 0, None),
                    _ => {}
                }
            }
            let node = Node::Simple(String::new(), routes.iter().map(|route| Route { target: self.filled(&route.target), ..route.clone() }).collect());
            return self.own(&format!("{line}{}", parse::show(&node, true).trim_end()));
        }
        let line = text::looped(&parse::show(node, true), &self.loops, self);
        self.own(&line)
    }
    /// Führt `line` in einer eigenen Eingabezeile aus, ohne darauf zu warten.
    pub fn own(&self, line: &str) -> Result<u64, u32> {
        let own = sys::own_path();
        sys::start(Some(&own), &format!("\"{own}\" {}/s /d /c \"{line}\"", if self.wide { "/u " } else { "" }), None, 0, None)
    }
    fn piped(&mut self, left: &Node, right: &Node) {
        let Some((read, write)) = sys::pipe() else {
            (self.level, self.result) = (1, self.failed());
            return;
        };
        // Jede Seite darf nur ihr eigenes Ende erben, sonst endet die Leitung nie.
        let (read, write) = (sys::private(read), sys::private(write));
        let mut started = Vec::new();
        for (channel, end, node) in [(1, write, left), (0, read, right)] {
            let old = sys::standard(channel);
            match sys::twin(end) {
                Some(own) => {
                    sys::set_standard(channel, own);
                    started.push(self.side(node));
                    sys::set_standard(channel, old);
                    sys::close(own);
                }
                None => started.push(Err(sys::last_error())),
            }
            sys::close(end);
        }
        for side in started {
            self.result = match side {
                Ok(process) => sys::wait(process),
                Err(error) => self.complain(&sys::message(error)),
            };
            self.level = self.result;
        }
    }

    /// Führt einen einzelnen Befehl aus, in dem schon alles eingesetzt ist.
    pub fn command(&mut self, line: &str) {
        let line = line.trim_start_matches(is_gap);
        if line.is_empty() {
            return;
        }
        if !self.builtin(line) {
            self.external(line, false);
        }
    }
    /// Startet ein Programm oder Skript. `call`: Danach geht es hier weiter.
    pub fn external(&mut self, line: &str, call: bool) {
        let (name, rest) = split_name(line);
        let Some(path) = locate(bare(name)) else {
            if self.nyu && !self.in_script() {
                if let Some(result) = self.own_command(line) {
                    (self.level, self.result) = (result, result);
                    return;
                }
            }
            self.complain(&format!("\"{}\" gibt es nicht als Befehl und nicht als Programm.", bare(name)));
            if self.nyu && self.typed && !self.in_script() {
                self.suggest(name);
            }
            // Fehlt schon der Ordner, ist es ein anderer Fehler.
            let name = bare(name);
            let folder = name.rfind('\\').map_or(true, |at| sys::is_folder(&name[..=at]));
            let code = if folder { 9009 } else { sys::PATH_NOT_FOUND as i32 };
            self.result = if self.in_script() && !call { code } else { 1 };
            self.level = if (self.in_script() || self.typed) && !call { code } else { 1 };
            return;
        };
        if is_script(&path) {
            return self.script(name, &path, rest, call);
        }
        let known = path.get(path.len().saturating_sub(4)..).is_some_and(|end| end.eq_ignore_ascii_case(".exe") || end.eq_ignore_ascii_case(".com"));
        self.name_tab(Some(line));
        let started = if known {
            sys::start(Some(&path), &format!("{name}{rest}"), None, 0, None)
        } else {
            crate::builtin::open_with(&path, rest)
        };
        match started {
            // Fensterprogramme laufen nebenher, solange man selbst tippt.
            Ok(process) if self.typed && !self.in_script() && (!known || sys::has_windows(&path)) => {
                sys::close(process);
                (self.level, self.result) = (0, 0);
            }
            Ok(process) => {
                self.result = sys::wait(process);
                self.level = self.result;
            }
            Err(error) => {
                self.complain(&sys::message(error));
                (self.level, self.result) = (error as i32, error as i32);
            }
        }
    }
    fn script(&mut self, name: &str, path: &str, rest: &str, call: bool) {
        let bytes = match sys::read_file(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.complain(&sys::message(error));
                (self.level, self.result) = (1, 1);
                return;
            }
        };
        let bytes = bytes.split(|&byte| byte == 0x1a).next().unwrap_or(&[]);
        let content = sys::decode(bytes);
        let mut lines: Vec<String> = content.split('\n').map(|line| line.trim_end_matches('\r').into()).collect();
        if lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let batch = Batch { path: path.into(), words: Vec::new(), rest: String::new(), lines: Rc::new(lines), at: 0, scopes: Vec::new() };
        // Ohne `call` kommt der Aufrufer danach nicht mehr dran.
        if let Some(batch) = self.batches.last_mut().filter(|_| !call) {
            batch.at = batch.lines.len();
        }
        self.enter(batch, name, rest);
        self.stop |= !call && self.in_script();
    }
    /// Führt ein Skript oder einen Teil davon bis zu seinem Ende aus.
    pub fn enter(&mut self, mut batch: Batch, name: &str, rest: &str) {
        if self.batches.len() >= 200 {
            self.complain("Die Skripte rufen sich zu oft gegenseitig auf.");
            (self.level, self.result) = (1, 1);
            self.leave = Some(1);
            return;
        }
        batch.words = [String::from(name)].into_iter().chain(words(rest)).collect();
        batch.rest = rest.trim_start_matches(is_gap).trim_end().into();
        let (loops, echo) = (core::mem::take(&mut self.loops), self.echo);
        self.batches.push(batch);
        self.run(None);
        while self.end_scope() {}
        self.batches.pop();
        self.loops = loops;
        self.stop = false;
        if self.batches.is_empty() {
            self.echo = echo;
        }
    }
    /// Stellt wieder her, was vor `setlocal` galt. Falsch: Es gibt keines.
    pub fn end_scope(&mut self) -> bool {
        let Some(scope) = self.batches.last_mut().and_then(|batch| batch.scopes.pop()) else { return false };
        let known = |name: &str| scope.names.iter().any(|(other, _)| other.eq_ignore_ascii_case(name));
        for (name, _) in sys::all_env() {
            if !known(&name) {
                sys::set_env(&name, None);
            }
        }
        for (name, value) in &scope.names {
            sys::set_env(name, Some(value));
        }
        sys::set_folder(&scope.folder);
        self.delayed = scope.delayed;
        true
    }
}
/// Name eines Programms und alles dahinter, unverändert
pub fn split_name(line: &str) -> (&str, &str) {
    let mut quoted = false;
    let end = line.char_indices().find(|&(_, c)| {
        quoted ^= c == '"';
        !quoted && c != '"' && (is_gap(c) || c == '/')
    });
    line.split_at(end.map_or(line.len(), |(at, _)| at))
}

/// Liest die eigene Befehlszeile und läuft bis zum Ende.
pub fn main() -> i32 {
    let line = sys::command_line();
    let mut shell = Box::new(Shell { echo: true, wide: false, delayed: false, level: 0, result: 0, batches: Vec::new(), loops: Vec::new(),
        pushed: Vec::new(), stop: false, leave: None, typed: false, nyu: false, last: String::new(), meant: None, title: None, cancel: false, chance: sys::ticks() });
    // Der eigene Name, dann Schalter bis `/c` oder `/k`
    let mut rest = match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map_or("", |(_, rest)| rest),
        None => split_name(&line).1,
    };
    let (mut quotes, mut given, mut once) = (false, None, false);
    while let Some(at) = rest.find('/') {
        rest = &rest[at + 1..];
        let Some(c) = rest.chars().next().map(|c| c.to_ascii_lowercase()) else { break };
        let off = rest.get(1..5).is_some_and(|how| how.eq_ignore_ascii_case(":off"));
        match c {
            'c' | 'r' | 'k' => {
                given = Some(unquoted(rest[1..].trim_start(), quotes));
                once = c != 'k';
                break;
            }
            's' => quotes = true,
            'q' => shell.echo = false,
            'u' => shell.wide = true,
            'a' => shell.wide = false,
            'n' => shell.nyu = true,
            'v' => shell.delayed = !off,
            '?' => {
                shell.say(crate::builtin::ABOUT);
                return 0;
            }
            _ => {}
        }
        rest = &rest[c.len_utf8()..];
    }
    sys::watch_break();
    if sys::env("PROMPT").is_none() {
        sys::set_env("PROMPT", Some("$P$G"));
    }
    if given.is_none() {
        shell.say(&format!("{}\r\n", crate::builtin::VERSION));
        if shell.nyu {
            shell.say("hilfe zeigt alle Befehle.\r\n");
        }
    }
    shell.typed = !once;
    if let Some(line) = given {
        shell.run(Some(line));
    }
    if !once && shell.leave.is_none() {
        shell.run(None);
    }
    // An der Konsole ist `exit` immer ein gewöhnliches Ende. An anderen Zahlen erkennt sie, dass wir abgestürzt sind.
    if shell.nyu { 0 } else { shell.leave.unwrap_or(shell.result) }
}
