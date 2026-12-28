// SPDX-License-Identifier: GPL-2.0-or-later
//! Was auf der Befehlszeile steht
use crate::{fail, sys, Fail};
use alloc::{format, string::String, vec::Vec};

#[derive(Default)]
pub struct Options {
    pub urls: Vec<String>,
    /// Je Adresse eine Datei, `None` für den Namen aus der Adresse
    pub files: Vec<Option<String>>,
    pub method: Option<String>,
    pub headers: Vec<String>,
    pub data: Option<Vec<u8>>,
    pub user: Option<String>,
    pub agent: Option<String>,
    pub proxy: Option<String>,
    pub format: Option<String>,
    pub follow: bool,
    pub redirects: Option<u32>,
    pub head: bool,
    pub include: bool,
    pub silent: bool,
    pub show_errors: bool,
    pub fail: bool,
    pub insecure: bool,
    pub compressed: bool,
    pub old: bool,
    /// Millisekunden
    pub connect: Option<i32>,
    pub longest: Option<i32>,
    /// Fassungen von TLS als `WINHTTP_FLAG_SECURE_PROTOCOL_*`
    pub protocols: u32,
    pub help: bool,
}
pub const HELP: &str = "curl [ANGABEN] ADRESSE …\r\n\
    Lädt von HTTP- und HTTPS-Adressen.\r\n\
    \x20 -o DATEI  in diese Datei           -O  in eine Datei mit dem Namen aus der Adresse\r\n\
    \x20 -L        Umleitungen folgen       --max-redirs ANZAHL\r\n\
    \x20 -I        nur den Kopf             -i  Kopf und Inhalt\r\n\
    \x20 -s        still                    -S  Fehler trotzdem zeigen\r\n\
    \x20 -f        bei Fehlern des Servers nichts ausgeben\r\n\
    \x20 -X ART    GET, POST, PUT …         -H \"NAME: WERT\"\r\n\
    \x20 -d DATEN  mitschicken, @DATEI aus einer Datei    --data-raw, --data-binary\r\n\
    \x20 -u NAME:KENNWORT                   -A PROGRAMMNAME   -e HERKUNFT\r\n\
    \x20 -x VERMITTLER                      --compressed\r\n\
    \x20 -m SEKUNDEN                        --connect-timeout SEKUNDEN\r\n\
    \x20 -k        auch bei ungültigem Zertifikat\r\n\
    \x20 -w TEXT   am Ende ausgeben, mit %{http_code}, %{size_download}, %{url_effective}, %{content_type}\r\n\
    \x20 --tlsv1.0, --tlsv1.1, --tlsv1.2, --tlsv1.3  mindestens diese Fassung    -0  HTTP 1.0\r\n";

fn number(value: &str) -> Result<i32, Fail> {
    let (whole, part) = value.split_once('.').unwrap_or((value, ""));
    let part = format!("{part:0<3}");
    match (whole.parse::<i32>(), part.get(..3).and_then(|part| part.parse::<i32>().ok())) {
        (Ok(whole), Some(part)) if (0..2_000_000).contains(&whole) => Ok(whole * 1000 + part),
        _ => fail(2, format!("{value} ist keine Zahl.")),
    }
}
impl Options {
    pub fn read(words: &[String]) -> Result<Options, Fail> {
        let mut options = Options::default();
        let mut words = words.iter();
        let mut only_urls = false;
        while let Some(word) = words.next() {
            if only_urls || !word.starts_with('-') || word == "-" {
                options.urls.push(word.clone());
            } else if word == "--" {
                only_urls = true;
            } else if let Some(name) = word.strip_prefix("--") {
                options.take(name, &mut || words.next().cloned())?;
            } else {
                // Kurze dürfen zusammenstehen, der Wert auch gleich dahinter: `-sSLo datei`, `-odatei`
                let mut rest = &word[1..];
                while let Some(letter) = rest.chars().next() {
                    rest = &rest[letter.len_utf8()..];
                    let name = match letter {
                        'o' => "output",
                        'O' => "remote-name",
                        'L' => "location",
                        'I' => "head",
                        'i' => "include",
                        's' => "silent",
                        'S' => "show-error",
                        'f' => "fail",
                        'X' => "request",
                        'H' => "header",
                        'd' => "data",
                        'u' => "user",
                        'A' => "user-agent",
                        'e' => "referer",
                        'x' => "proxy",
                        'm' => "max-time",
                        'k' => "insecure",
                        'w' => "write-out",
                        '0' => "http1.0",
                        '1' => "tlsv1",
                        'h' => "help",
                        'V' => "version",
                        // Wie Punkte statt der Tabelle aussehen, ist uns gleich.
                        '#' | 'N' | 'g' | 'q' => continue,
                        letter => return fail(2, format!("-{letter} gibt es hier nicht.")),
                    };
                    options.take(name, &mut || if rest.is_empty() { words.next().cloned() } else { Some(core::mem::take(&mut rest).into()) })?;
                }
            }
        }
        Ok(options)
    }
    fn take(&mut self, name: &str, next: &mut dyn FnMut() -> Option<String>) -> Result<(), Fail> {
        let mut value = || next().ok_or_else(|| Fail(2, format!("Hinter {name} fehlt etwas.")));
        match name {
            "output" => self.files.push(Some(value()?)),
            "remote-name" => self.files.push(None),
            "location" => self.follow = true,
            "max-redirs" => self.redirects = Some(number(&value()?)? as u32 / 1000),
            "head" => self.head = true,
            "include" | "show-headers" => self.include = true,
            "silent" => self.silent = true,
            "show-error" => self.show_errors = true,
            "fail" => self.fail = true,
            "request" => self.method = Some(value()?),
            "header" => self.headers.push(value()?),
            "data" | "data-ascii" | "data-binary" | "data-raw" => {
                let text = value()?;
                let more = match text.strip_prefix('@') {
                    Some(file) if name != "data-raw" => {
                        let mut bytes = sys::read_file(file).map_err(|error| Fail(26, format!("{file}: {}", sys::message(error))))?;
                        if name != "data-binary" {
                            bytes.retain(|byte| !matches!(byte, b'\r' | b'\n' | 0));
                        }
                        bytes
                    }
                    _ => text.into_bytes(),
                };
                match &mut self.data {
                    Some(data) => {
                        data.push(b'&');
                        data.extend(more);
                    }
                    None => self.data = Some(more),
                }
            }
            "user" => self.user = Some(value()?),
            "user-agent" => self.agent = Some(value()?),
            "referer" => {
                let from = value()?;
                self.headers.push(format!("Referer: {from}"));
            }
            "proxy" => self.proxy = Some(value()?),
            "max-time" => self.longest = Some(number(&value()?)?),
            "connect-timeout" => self.connect = Some(number(&value()?)?),
            "insecure" => self.insecure = true,
            "write-out" => self.format = Some(value()?),
            "compressed" => self.compressed = true,
            "http1.0" => self.old = true,
            "http1.1" | "ssl-no-revoke" | "no-progress-meter" | "progress-bar" | "globoff" | "no-buffer" => {}
            "tlsv1" | "tlsv1.0" => self.protocols = 0x2a80,
            "tlsv1.1" => self.protocols = 0x2a00,
            "tlsv1.2" => self.protocols = 0x2800,
            "tlsv1.3" => self.protocols = 0x2000,
            "url" => {
                let url = value()?;
                self.urls.push(url);
            }
            "help" | "version" => self.help = true,
            name => return fail(2, format!("--{name} gibt es hier nicht.")),
        }
        Ok(())
    }
}
