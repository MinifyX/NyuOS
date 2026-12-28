// SPDX-License-Identifier: GPL-2.0-or-later
//! Kekse (RFC 6265). Sie leben nur so lange wie die Sitzung des Programms.
use crate::{date::Date, url::Target};
use alloc::{format, string::String, vec::Vec};

#[derive(Clone, Debug)]
struct Cookie {
    name: String,
    value: String,
    domain: String,
    /// Gilt nur für genau diesen Rechner.
    host_only: bool,
    path: String,
    secure: bool,
    until: Option<i64>,
    /// Nur für Anfragen, das Programm bekommt ihn nicht zu sehen.
    hidden: bool,
}
#[derive(Default)]
pub struct Jar {
    all: Vec<Cookie>,
    /// Wie WinINet: der älteste zuerst, und ein Keks braucht keinen Namen.
    oldest_first: bool,
}
const MOST: usize = 1000;
const MOST_PER_DOMAIN: usize = 50;

fn is_under(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|rest| rest.ends_with('.')) && host.parse::<core::net::IpAddr>().is_err()
}
fn covers(path: &str, wanted: &str) -> bool {
    wanted.strip_prefix(path).is_some_and(|rest| rest.is_empty() || path.ends_with('/') || rest.starts_with('/'))
}
impl Jar {
    pub const fn oldest_first() -> Self {
        Jar { all: Vec::new(), oldest_first: true }
    }
    /// Vergisst alle, die nicht über das Programm hinaus gelten sollen.
    pub fn end_session(&mut self) {
        self.all.retain(|one| one.until.is_some());
    }
    /// `false`: Der Keks wäre für jemand anderen.
    pub fn take(&mut self, from: &Target, line: &str, now: i64) -> bool {
        let mut parts = line.split(';');
        let pair = parts.next().unwrap_or_default();
        let Some((name, value)) = pair.split_once('=').or(self.oldest_first.then_some(("", pair))) else { return true };
        let (name, value) = (name.trim(), value.trim());
        if name.is_empty() && (!self.oldest_first || value.is_empty()) || line.len() > 4096 {
            return true;
        }
        let folder = from.path.split('?').next().unwrap_or("/");
        // WinINet lässt den Schrägstrich am Ende stehen, der Keks gilt dann nur unterhalb.
        let end = folder.rfind('/').unwrap_or(0);
        let folder = &folder[..if self.oldest_first { end + 1 } else { end.max(1) }.min(folder.len())];
        let mut new = Cookie { name: name.into(), value: value.into(), domain: from.host.clone(), host_only: true, path: folder.into(), secure: false, until: None, hidden: false };
        let mut age = None;
        for part in parts {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            let value = value.trim();
            match &key.trim().to_ascii_lowercase()[..] {
                "domain" => {
                    let domain = value.trim_start_matches('.').to_ascii_lowercase();
                    if domain.is_empty() {
                        continue;
                    }
                    // Niemand setzt Kekse für andere oder gleich für eine ganze Endung.
                    if !is_under(&from.host, &domain) || !domain.contains('.') && domain != from.host {
                        return false;
                    }
                    (new.domain, new.host_only) = (domain, false);
                }
                "path" if value.starts_with('/') => new.path = value.into(),
                "secure" => new.secure = true,
                "httponly" => new.hidden = true,
                "expires" => new.until = Date::read(value).map(|date| date.seconds()),
                "max-age" => age = value.parse::<i64>().ok(),
                _ => {}
            }
        }
        if let Some(age) = age {
            new.until = Some(now.saturating_add(age.max(-1)));
        }
        if new.secure && !from.secure {
            return true;
        }
        let same = |one: &Cookie| one.name == new.name && one.domain == new.domain && one.path == new.path;
        // Über eine offene Leitung überschreibt niemand, was verschlüsselt kam.
        if !from.secure && self.all.iter().any(|one| same(one) && one.secure) {
            return true;
        }
        let old = self.all.iter().position(same);
        if let Some(at) = old.filter(|_| self.oldest_first && new.until.is_none_or(|until| until > now)) {
            self.all[at] = new;
            return true;
        }
        self.all.retain(|one| !same(one) && one.until.is_none_or(|until| until > now));
        if new.until.is_none_or(|until| until > now) {
            if self.all.iter().filter(|one| one.domain == new.domain).count() >= MOST_PER_DOMAIN {
                let mut all = self.all.iter();
                let oldest = if self.oldest_first { all.position(|one| one.domain == new.domain) } else { all.rposition(|one| one.domain == new.domain) };
                oldest.map(|at| self.all.remove(at));
            }
            // Der neueste steht vorn, so schickt sie auch Windows.
            if self.oldest_first {
                self.all.push(new);
                let extra = self.all.len().saturating_sub(MOST);
                self.all.drain(..extra);
            } else {
                self.all.insert(0, new);
                self.all.truncate(MOST);
            }
        }
        true
    }
    /// Was mitgeht, als eine Zeile
    pub fn give(&self, to: &Target, now: i64) -> Option<String> {
        self.show(to, now, None, true)
    }
    /// Was ein Programm davon sieht: alle oder nur den mit dem Namen, versteckte nur auf Wunsch
    pub fn show(&self, to: &Target, now: i64, name: Option<&str>, hidden: bool) -> Option<String> {
        let path = to.path.split('?').next().unwrap_or("/");
        let mut found: Vec<_> = self.all.iter().filter(|one| (hidden || !one.hidden) && name.is_none_or(|name| one.name == name) && (one.domain == to.host || !one.host_only && is_under(&to.host, &one.domain))
            && covers(&one.path, path) && (to.secure || !one.secure) && one.until.is_none_or(|until| until > now)).collect();
        // Genauere Pfade zuerst, bei WinINet danach der genauere Rechner
        found.sort_by_key(|one| core::cmp::Reverse((one.path.len(), if self.oldest_first { one.domain.len() } else { 0 })));
        let all: Vec<_> = found.iter().map(|one| if one.name.is_empty() { one.value.clone() } else { format!("{}={}", one.name, one.value) }).collect();
        (!all.is_empty()).then(|| all.join("; "))
    }
}
