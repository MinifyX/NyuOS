// SPDX-License-Identifier: GPL-2.0-or-later
//! Dieselben Bibliotheken für 64 und 32 Bit.
//!
//! Innen rechnen alle Funktionen mit 64 Bit, auch wo Windows nur die Breite eines Zeigers meint, etwa bei Handles. Für
//! 32-Bit-Programme entsteht hier zu jeder Funktion eine schmale Hülle. In den Signaturen gilt dabei:
//!
//! - `u64` und `i64` sind so breit wie ein Zeiger, `*const u64` und `*mut u64` zeigen auf genau einen solchen Wert.
//! - `Full` und `FullSigned` aus `nt` haben immer 64 Bit, ebenso alles hinter `*const i64` und `*mut i64`.
//! - Mehrere Werte hintereinander und Funktionszeiger mit `u64` lehnt die Hülle ab, dafür gibt es `nt::Word`.
//!
//! Handles behalten ihr Vorzeichen, wie bei Windows: Aus -1 wird -1. Adressen über 2 GiB vergibt der Kernel an 32-Bit-Programme
//! nicht, damit stimmen auch sie.
use proc_macro::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};

/// Statt `#[no_mangle]`: bietet eine Funktion unter ihrem Namen an.
#[proc_macro_attribute]
pub fn export(_: TokenStream, item: TokenStream) -> TokenStream {
    let tokens: Vec<_> = item.clone().into_iter().collect();
    let Some(function) = Function::read(&tokens) else { return error("Hier fehlt eine Funktion") };
    if function.is_same() {
        return code("#[no_mangle]").into_iter().chain(item).collect();
    }
    let inner = TokenStream::from(TokenTree::Ident(function.name.clone()));
    let shell = function.shell(Ident::new("narrow", Span::call_site()), inner, true);
    let name = Literal::string(&function.name.to_string());
    let mut attribute = code("export_name =");
    attribute.extend([TokenTree::Literal(name)]);
    let mut body = code("#[allow(unreachable_code, clippy::too_many_arguments)]");
    body.extend([TokenTree::Punct(Punct::new('#', Spacing::Alone))]);
    body.extend([group(Delimiter::Bracket, attribute)]);
    body.extend(shell);
    let mut out = code("#[cfg_attr(not(target_arch = \"x86\"), no_mangle)]");
    out.extend(item);
    out.extend(code("#[cfg(target_arch = \"x86\")] const _: () ="));
    out.extend([group(Delimiter::Brace, body)]);
    out.extend(code(";"));
    out
}

/// Für Funktionen, die Windows oder das Programm über ihre Adresse aufruft, etwa Fensterfunktionen und COM-Methoden. Mit 32 Bit hat
/// die Funktion unter ihrem Namen danach schmale Parameter.
#[proc_macro_attribute]
pub fn callback(_: TokenStream, item: TokenStream) -> TokenStream {
    let tokens: Vec<_> = item.clone().into_iter().collect();
    let Some(function) = Function::read(&tokens) else { return error("Hier fehlt eine Funktion") };
    if function.is_same() && !function.is_method() {
        return item;
    }
    let item = without_this(item);
    let tokens: Vec<_> = item.clone().into_iter().collect();
    let inner = Ident::new(&format!("wide_{}", function.name), Span::call_site());
    let shell = function.shell(function.name.clone(), TokenStream::from(TokenTree::Ident(inner.clone())), true);
    // Sichtbar wie das Original
    let seen: TokenStream = tokens.iter().skip_while(|token| matches!(token, TokenTree::Punct(_) | TokenTree::Group(_)))
        .take_while(|token| !matches!(token, TokenTree::Ident(name) if matches!(name.to_string().as_str(), "unsafe" | "extern" | "fn")))
        .cloned().collect();
    let mut out = code("#[cfg(not(target_arch = \"x86\"))]");
    out.extend(item);
    // Unter diesem Namen rechnet sie überall mit 64 Bit, für Aufrufe aus der eigenen Bibliothek.
    out.extend(code("#[cfg(not(target_arch = \"x86\"))] #[allow(unused_imports)]"));
    out.extend(seen.clone());
    out.extend(code(&format!("use {} as {inner};", function.name)));
    out.extend(code("#[cfg(target_arch = \"x86\")]"));
    let mut is_name = false;
    out.extend(tokens.iter().map(|token| {
        let renamed = if is_name { TokenTree::Ident(inner.clone()) } else { token.clone() };
        is_name = matches!(token, TokenTree::Ident(name) if name.to_string() == "fn");
        renamed
    }));
    out.extend(code("#[cfg(target_arch = \"x86\")]"));
    out.extend(code("#[allow(dead_code, non_snake_case, unreachable_code, clippy::too_many_arguments)]"));
    out.extend(seen);
    out.extend(shell);
    out
}

/// `extern "thiscall"` steht für Methoden aus C++, die ihr Objekt mit 32 Bit in einem Register bekommen. Mit 64 Bit gibt es das nicht.
fn without_this(tokens: TokenStream) -> TokenStream {
    tokens.into_iter().map(|token| match token {
        TokenTree::Literal(text) if text.to_string() == THIS => Literal::string("system").into(),
        token => token,
    }).collect()
}
const THIS: &str = "\"thiscall\"";

/// Ruft auf, was unter einer Adresse steht: `call!(adresse; unsafe extern "system" fn(u64, *mut u64) -> u32; a, b)`
#[proc_macro]
pub fn call(input: TokenStream) -> TokenStream {
    let tokens: Vec<_> = input.into_iter().collect();
    let mut parts = tokens.splitn(3, |token| matches!(token, TokenTree::Punct(p) if p.as_char() == ';'));
    let (Some(address), Some(form), values) = (parts.next(), parts.next(), parts.next().unwrap_or_default()) else {
        return error("call!(adresse; Form; Werte)");
    };
    // Eine Form hat keinen Namen, `read` will aber einen.
    let named: Vec<_> = form.iter().flat_map(|token| match token {
        TokenTree::Ident(name) if name.to_string() == "fn" => vec![token.clone(), Ident::new("called", Span::call_site()).into()],
        TokenTree::Group(list) if list.delimiter() == Delimiter::Parenthesis => vec![group(Delimiter::Parenthesis, with_names(list.stream()))],
        _ => vec![token.clone()],
    }).collect();
    let Some(function) = Function::read(&named) else { return error("Hier fehlt eine Form") };
    let start = |narrow: bool| {
        let mut out = code("::core::mem::transmute::<usize, unsafe extern");
        let abi: TokenStream = function.abi.clone().map(TokenTree::Literal).into_iter().collect();
        out.extend(if narrow { abi } else { without_this(abi) });
        out.extend(code("fn"));
        out.extend(function.list(narrow));
        out.extend(code(">"));
        let mut place = TokenStream::from(group(Delimiter::Parenthesis, address.iter().cloned().collect()));
        place.extend(code("as usize"));
        out.extend([group(Delimiter::Parenthesis, place)]);
        out
    };
    let mut wide = start(false);
    wide.extend([group(Delimiter::Parenthesis, values.iter().cloned().collect())]);
    if function.is_same() && !function.is_method() {
        return group(Delimiter::Brace, wide).into();
    }
    if function.is_unclear() {
        return error("Diese Form braucht nt::Word oder nt::Full");
    }
    let mut inside = code("#[cfg(not(target_arch = \"x86\"))]");
    inside.extend([group(Delimiter::Brace, wide)]);
    inside.extend(code("#[cfg(target_arch = \"x86\")]"));
    let mut names = String::new();
    let mut kinds = TokenStream::new();
    for (i, argument) in function.arguments.iter().enumerate() {
        names += &format!("a{i},");
        kinds.extend(argument.clone());
        kinds.extend(code(","));
    }
    let mut narrow = code("let called =");
    narrow.extend(start(true));
    narrow.extend(code("; let"));
    narrow.extend([group(Delimiter::Parenthesis, code(&names))]);
    narrow.extend(code(":"));
    narrow.extend([group(Delimiter::Parenthesis, kinds)]);
    narrow.extend(code("="));
    let mut given: TokenStream = values.iter().cloned().collect();
    given.extend(code(","));
    narrow.extend([group(Delimiter::Parenthesis, given)]);
    narrow.extend(code(";"));
    narrow.extend(function.body(code("called"), false));
    inside.extend([group(Delimiter::Brace, narrow)]);
    group(Delimiter::Brace, inside).into()
}
/// Setzt vor jeden Parameter einer Form einen Namen, wie ihn eine Funktion hat.
fn with_names(list: TokenStream) -> TokenStream {
    let (mut out, mut starts, mut depth, mut before) = (TokenStream::new(), true, 0, ' ');
    for token in list {
        let sign = if let TokenTree::Punct(p) = &token { p.as_char() } else { ' ' };
        if starts {
            out.extend(code("a:"));
            starts = false;
        }
        match sign {
            '<' => depth += 1,
            '>' if before != '-' => depth -= 1,
            ',' if depth == 0 => starts = true,
            _ => {}
        }
        before = sign;
        out.extend([token]);
    }
    out
}

/// Vor einem Block `extern "system" { … }`: holt Funktionen aus einer anderen Bibliothek, für die dieselben Regeln gelten.
#[proc_macro_attribute]
pub fn import(_: TokenStream, item: TokenStream) -> TokenStream {
    let tokens: Vec<_> = item.clone().into_iter().collect();
    let Some((TokenTree::Group(block), head)) = tokens.split_last() else { return error("Hier fehlt ein Block") };
    let abi = head.iter().rev().find_map(|token| if let TokenTree::Literal(text) = token { Some(text.clone()) } else { None });
    let (mut inside, mut shells) = (TokenStream::new(), TokenStream::new());
    let all: Vec<_> = block.stream().into_iter().collect();
    for declaration in all.split_inclusive(|token| matches!(token, TokenTree::Punct(p) if p.as_char() == ';')) {
        let function = Function::read(declaration).filter(|function| !function.is_same());
        let Some(mut function) = function else {
            if let Some(name) = declared(declaration).filter(|name| name.starts_with('_')) {
                inside.extend(link_name(&name));
            }
            inside.extend(declaration.iter().cloned());
            continue;
        };
        function.abi = abi.clone();
        let real = Ident::new(&format!("narrow_{}", function.name), Span::call_site());
        inside.extend(named(declaration).unwrap_or_else(|| link_name(&function.name.to_string())));
        inside.extend(function.outside(&real));
        shells.extend(code("#[cfg(target_arch = \"x86\")] #[allow(non_snake_case, clippy::too_many_arguments)] #[inline]"));
        shells.extend(function.shell(function.name.clone(), TokenStream::from(TokenTree::Ident(real)), false));
    }
    let mut out = code("#[cfg(not(target_arch = \"x86\"))]");
    out.extend(item);
    out.extend(code("#[cfg(target_arch = \"x86\")]"));
    out.extend(head.iter().map(|token| match token {
        TokenTree::Group(group) if group.delimiter() == Delimiter::Bracket => plain_names(group),
        _ => token.clone(),
    }));
    out.extend([group(Delimiter::Brace, inside)]);
    out.extend(shells);
    out
}

/// Name der Funktion einer Erklärung, wenn dort noch kein anderer genannt ist
fn declared(tokens: &[TokenTree]) -> Option<String> {
    let at = tokens.iter().position(|token| token.to_string() == "fn")?;
    let named = tokens[..at].iter().any(|token| token.to_string().contains("link_name"));
    tokens.get(at + 1).filter(|_| !named).map(|name| name.to_string())
}
/// Der Name, den die Erklärung selbst nennt. Ohne ihn suchte 32 Bit die Funktion unter ihrem Namen im Code.
fn named(tokens: &[TokenTree]) -> Option<TokenStream> {
    let at = tokens.iter().position(|token| matches!(token, TokenTree::Group(group) if group.to_string().contains("link_name")))?;
    Some(tokens[at.checked_sub(1)?..=at].iter().cloned().collect())
}
/// `undecorated` nimmt auch einen Unterstrich weg, der zum Namen gehört, darum steht dort einer mehr.
fn link_name(name: &str) -> TokenStream {
    let more = if name.starts_with('_') { "_" } else { "" };
    let mut attribute = code("link_name =");
    attribute.extend([TokenTree::Literal(Literal::string(&format!("{more}{name}")))]);
    [TokenTree::Punct(Punct::new('#', Spacing::Alone)), group(Delimiter::Bracket, attribute)].into_iter().collect()
}

/// Mit 32 Bit hängt der Linker sonst Zeichen an die Namen (`_Sleep@4`). So heißen die Funktionen in keiner Bibliothek.
fn plain_names(attribute: &Group) -> TokenTree {
    let inside: Vec<_> = attribute.stream().into_iter().collect();
    let [TokenTree::Ident(name), TokenTree::Group(values)] = &inside[..] else { return attribute.clone().into() };
    let mut values = values.stream();
    if name.to_string() != "link" || !values.to_string().contains("raw-dylib") {
        return attribute.clone().into();
    }
    values.extend(code(", import_name_type = \"undecorated\""));
    let mut new = TokenStream::from(TokenTree::from(name.clone()));
    new.extend([group(Delimiter::Parenthesis, values)]);
    group(Delimiter::Bracket, new)
}

/// Wie ein Wert über die Grenze kommt
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Same,
    Unsigned,
    Signed,
    /// Zeiger auf einen Wert, der nur gelesen wird
    Read,
    /// Zeiger auf einen Wert, der auch zurückkommt
    Write,
    Unknown,
}
fn kind(of: &TokenStream) -> Kind {
    let text = flat(of.clone()).to_string().split_whitespace().collect::<Vec<_>>().join(" ");
    match text.replace("* ", "*").as_str() {
        "u64" => Kind::Unsigned,
        "i64" => Kind::Signed,
        "*const u64" => Kind::Read,
        "*mut u64" => Kind::Write,
        "*const i64" | "*mut i64" => Kind::Same,
        text if has_word(of.clone()) && !text.contains("[i64") && !text.contains("(i64") => Kind::Unknown,
        _ => Kind::Same,
    }
}
fn has_word(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|token| match token {
        TokenTree::Group(inner) => has_word(inner.stream()),
        TokenTree::Ident(name) => matches!(name.to_string().as_str(), "u64" | "i64"),
        _ => false,
    })
}
/// Löst die unsichtbaren Klammern um Teile aus einem Makro auf.
fn flat(tokens: TokenStream) -> TokenStream {
    tokens.into_iter().flat_map(|token| match token {
        TokenTree::Group(inner) if inner.delimiter() == Delimiter::None => flat(inner.stream()),
        token => token.into(),
    }).collect()
}

struct Function {
    abi: Option<Literal>,
    name: Ident,
    /// Platzhalter für Typen samt spitzer Klammern
    generics: Vec<TokenTree>,
    arguments: Vec<TokenStream>,
    answer: TokenStream,
}
impl Function {
    fn read(tokens: &[TokenTree]) -> Option<Self> {
        let at = tokens.iter().position(|token| matches!(token, TokenTree::Ident(name) if name.to_string() == "fn"))?;
        let abi = tokens[..at].last().and_then(|token| if let TokenTree::Literal(text) = token { Some(text.clone()) } else { None });
        let mut name = tokens.get(at + 1)?.clone();
        while let TokenTree::Group(inner) = &name {
            name = inner.stream().into_iter().next()?;
        }
        let mut generics = Vec::new();
        let mut at = at;
        while let Some(token @ (TokenTree::Punct(_) | TokenTree::Ident(_) | TokenTree::Literal(_))) = tokens.get(at + 2) {
            generics.push(token.clone());
            at += 1;
        }
        let (TokenTree::Ident(name), TokenTree::Group(list)) = (name, tokens.get(at + 2)?) else { return None };
        let mut arguments = Vec::new();
        let (mut now, mut seen, mut depth, mut before) = (TokenStream::new(), false, 0, ' ');
        for token in list.stream() {
            let sign = if let TokenTree::Punct(p) = &token { p.as_char() } else { ' ' };
            match sign {
                ',' if depth == 0 => {
                    if seen {
                        arguments.push(core::mem::take(&mut now));
                    }
                    (seen, before) = (false, ' ');
                    continue;
                }
                ':' if !seen => {
                    // Alles davor war der Name.
                    (seen, now, before) = (true, TokenStream::new(), ' ');
                    continue;
                }
                '<' => depth += 1,
                '>' if before != '-' => depth -= 1,
                _ => {}
            }
            before = sign;
            now.extend([token]);
        }
        if seen {
            arguments.push(now);
        }
        let end = |token: &&TokenTree| match token {
            // Aus einem Makro steckt der Körper noch in unsichtbaren Klammern.
            TokenTree::Group(body) if body.delimiter() == Delimiter::None =>
                !matches!(body.stream().into_iter().next(), Some(TokenTree::Group(inner)) if inner.delimiter() == Delimiter::Brace),
            TokenTree::Group(body) => body.delimiter() != Delimiter::Brace,
            TokenTree::Punct(p) => p.as_char() != ';',
            _ => true,
        };
        let answer = tokens[at + 3..].iter().take_while(end).skip(2).cloned().collect();
        Some(Function { abi, name, generics, arguments, answer })
    }
    fn is_same(&self) -> bool {
        self.arguments.iter().chain([&self.answer]).all(|part| kind(part) == Kind::Same)
    }
    fn is_method(&self) -> bool {
        self.abi.as_ref().is_some_and(|abi| abi.to_string() == THIS)
    }
    /// Die Namen der Platzhalter für den Aufruf: `::<T, U>`
    fn chosen(&self) -> TokenStream {
        let (mut depth, mut starts, mut names) = (0, false, String::new());
        for token in &self.generics {
            match token {
                TokenTree::Punct(p) if p.as_char() == '<' => (depth, starts) = (depth + 1, depth == 0),
                TokenTree::Punct(p) if p.as_char() == '>' => depth -= 1,
                TokenTree::Punct(p) if p.as_char() == ',' && depth == 1 => starts = true,
                TokenTree::Ident(name) if starts && name.to_string() != "const" => {
                    names += &format!("{name},");
                    starts = false;
                }
                _ => {}
            }
        }
        if names.is_empty() { TokenStream::new() } else { code(&format!("::<{names}>")) }
    }
    /// Parameter mit der Breite des Programms, samt Klammer und Antwort
    fn list(&self, narrow: bool) -> TokenStream {
        let mut inside = TokenStream::new();
        for (i, argument) in self.arguments.iter().enumerate() {
            inside.extend(code(&format!("a{i}:")));
            inside.extend(if narrow { narrowed(argument) } else { argument.clone() });
            inside.extend(code(","));
        }
        let mut out = TokenStream::from(group(Delimiter::Parenthesis, inside));
        if !self.answer.is_empty() {
            out.extend(code("->"));
            out.extend(if narrow { narrowed(&self.answer) } else { self.answer.clone() });
        }
        out
    }
    /// Deklaration der echten Funktion
    fn outside(&self, name: &Ident) -> TokenStream {
        let mut out = code("fn");
        out.extend([TokenTree::Ident(name.clone())]);
        out.extend(self.list(true));
        out.extend(code(";"));
        out
    }
    fn is_unclear(&self) -> bool {
        self.arguments.iter().any(|part| kind(part) == Kind::Unknown)
            || matches!(kind(&self.answer), Kind::Unknown | Kind::Read | Kind::Write)
    }
    /// Rechnet die Werte `a0`, `a1` … um, ruft `inner` auf und liefert dessen Antwort.
    fn body(&self, inner: TokenStream, widen: bool) -> TokenStream {
        let (mut before, mut given, mut after) = (String::new(), String::new(), String::new());
        let (there, back, from, to) = if widen {
            ("as i32 as i64 as u64", "as u32", "u32", "u64")
        } else {
            ("as u32", "as i32 as i64 as u64", "u64", "u32")
        };
        for (i, argument) in self.arguments.iter().enumerate() {
            let part = match kind(argument) {
                Kind::Unsigned => format!("a{i} {there},"),
                Kind::Signed if widen => format!("a{i} as i64,"),
                Kind::Signed => format!("a{i} as i32,"),
                kind @ (Kind::Read | Kind::Write) => {
                    let (raw, null) = if kind == Kind::Read { ("const", "null") } else { ("mut", "null_mut") };
                    before += &format!("let mut b{i}: {to} = if a{i}.is_null() {{ 0 }} else {{ a{i}.cast::<{from}>().read_unaligned() {there} }};");
                    if kind == Kind::Write {
                        after += &format!("if !a{i}.is_null() {{ a{i}.cast::<{from}>().write_unaligned(b{i} {back}); }}");
                    } else {
                        before = before.replace(&format!("let mut b{i}"), &format!("let b{i}"));
                    }
                    format!("if a{i}.is_null() {{ ::core::ptr::{null}() }} else {{ &raw {raw} b{i} }},")
                }
                _ => format!("a{i},"),
            };
            given += &part;
        }
        let mut body = code(&before);
        body.extend(code("let answer ="));
        body.extend(inner);
        body.extend(self.chosen());
        body.extend([group(Delimiter::Parenthesis, code(&given))]);
        body.extend(code(";"));
        body.extend(code(&after));
        body.extend(code(&match kind(&self.answer) {
            Kind::Unsigned => format!("answer {back}"),
            Kind::Signed if widen => "answer as i32".into(),
            Kind::Signed => "answer as i64".into(),
            _ => "answer".into(),
        }));
        body
    }
    /// Eine Funktion, die alles umrechnet und `inner` aufruft. `widen`: von außen schmal, innen breit, sonst umgekehrt.
    fn shell(&self, name: Ident, inner: TokenStream, widen: bool) -> TokenStream {
        if self.is_unclear() {
            return error(&format!("{}: Diese Signatur braucht nt::Word oder nt::Full", self.name));
        }
        let body = self.body(inner, widen);
        let mut out = code(if widen { "unsafe extern" } else { "pub unsafe" });
        if widen {
            out.extend(self.abi.clone().map(TokenTree::Literal));
        }
        out.extend(code("fn"));
        out.extend([TokenTree::Ident(name)]);
        out.extend(self.generics.iter().cloned());
        out.extend(self.list(widen));
        out.extend([group(Delimiter::Brace, body)]);
        out
    }
}
fn narrowed(argument: &TokenStream) -> TokenStream {
    match kind(argument) {
        Kind::Unsigned => code("u32"),
        Kind::Signed => code("i32"),
        Kind::Read => code("*const u32"),
        Kind::Write => code("*mut u32"),
        _ => argument.clone(),
    }
}

fn code(text: &str) -> TokenStream {
    text.parse().expect("eigener Text")
}
fn group(delimiter: Delimiter, inside: TokenStream) -> TokenTree {
    TokenTree::Group(Group::new(delimiter, inside))
}
fn error(text: &str) -> TokenStream {
    code(&format!("::core::compile_error!({text:?});"))
}
