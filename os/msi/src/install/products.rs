// SPDX-License-Identifier: GPL-2.0-or-later
//! Was installiert ist. Es steht in der Registry an denselben Stellen wie bei Windows, damit auch andere Programme es finden.
//!
//! Für alle am PC gilt nur, was unter `HKEY_LOCAL_MACHINE` steht, denn dort schreibt nur ein Administrator. Was ein Benutzer für sich
//! installiert, steht bei ihm. Windows legt auch davon einen Teil zentral ab, das ginge hier nur mit einem Dienst.
use super::world::{Hive, Key, World};
use alloc::{format, string::String, vec::Vec};

/// Zustand eines Produkts, Merkmals oder einer Komponente
pub mod state {
    pub const NOT_USED: i32 = -7;
    pub const BAD_CONFIG: i32 = -6;
    pub const SOURCE_ABSENT: i32 = -4;
    pub const INVALID_ARGUMENT: i32 = -2;
    pub const UNKNOWN: i32 = -1;
    pub const BROKEN: i32 = 0;
    pub const ADVERTISED: i32 = 1;
    pub const ABSENT: i32 = 2;
    pub const LOCAL: i32 = 3;
    pub const SOURCE: i32 = 4;
    pub const DEFAULT: i32 = 5;
}
/// Kennungen stehen in der Registry ohne Striche und in jedem Teil rückwärts.
const ORDER: [usize; 32] = [8, 7, 6, 5, 4, 3, 2, 1, 13, 12, 11, 10, 18, 17, 16, 15, 21, 20, 23, 22, 26, 25, 28, 27, 30, 29, 32, 31, 34, 33, 36, 35];
pub fn is_guid(text: &str) -> bool {
    text.len() == 38 && text.bytes().enumerate().all(|(at, byte)| match at {
        0 => byte == b'{',
        37 => byte == b'}',
        9 | 14 | 19 | 24 => byte == b'-',
        _ => byte.is_ascii_hexdigit(),
    })
}
pub fn packed(guid: &str) -> Option<String> {
    is_guid(guid).then(|| ORDER.iter().map(|&at| char::from(guid.as_bytes()[at].to_ascii_uppercase())).collect())
}
pub fn unpacked(text: &str) -> Option<String> {
    if text.len() != 32 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = *b"{00000000-0000-0000-0000-000000000000}";
    ORDER.iter().zip(text.bytes()).for_each(|(&at, byte)| out[at] = byte.to_ascii_uppercase());
    Some(out.iter().map(|&byte| char::from(byte)).collect())
}

/// Für wen etwas installiert ist
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Whose {
    Everyone,
    /// Seine Kennung
    User(String),
}
const INSTALLER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer";
pub const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
pub const COUNTS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs";
impl Whose {
    fn hive(&self) -> Hive {
        if *self == Whose::Everyone { Hive::Machine } else { Hive::User }
    }
    /// `Products`, `Features` oder `UpgradeCodes`, wie Programme danach suchen
    pub fn public(&self, what: &str, code: &str) -> Key {
        let folder = if *self == Whose::Everyone { r"SOFTWARE\Classes\Installer" } else { r"SOFTWARE\Microsoft\Installer" };
        Key::new(self.hive(), &format!(r"{folder}\{what}\{code}"), true)
    }
    /// `Products` oder `Components` mit allen Einzelheiten
    pub fn data(&self, what: &str, code: &str) -> Key {
        let user = if let Whose::User(user) = self { user } else { "S-1-5-18" };
        Key::new(self.hive(), &format!(r"{INSTALLER}\UserData\{user}\{what}\{code}"), true)
    }
    /// Eintrag in der Programmliste
    pub fn listed(&self, code: &str, wide: bool) -> Key {
        Key::new(self.hive(), &format!(r"{UNINSTALL}\{code}"), wide)
    }
    pub fn classes(&self, wide: bool) -> Key {
        Key::new(self.hive(), r"SOFTWARE\Classes", wide)
    }
}
#[derive(Clone, Debug)]
pub struct Product {
    pub code: String,
    pub whose: Whose,
}
impl Product {
    pub fn packed(&self) -> String {
        packed(&self.code).unwrap_or_default()
    }
    /// Alle Installationen dieses Benutzers und die für alle
    pub fn all(world: &dyn World) -> Vec<Product> {
        let mut all = Vec::new();
        for whose in [Whose::User(world.user()), Whose::Everyone] {
            for name in world.keys(&whose.public("Products", "")).unwrap_or_default() {
                all.extend(unpacked(&name).map(|code| Product { code, whose: whose.clone() }));
            }
        }
        all
    }
    pub fn find(world: &dyn World, code: &str) -> Option<Product> {
        let short = packed(code)?;
        [Whose::User(world.user()), Whose::Everyone].into_iter().find(|whose| world.keys(&whose.public("Products", &short)).is_some()).map(|whose| Product { code: code.to_ascii_uppercase(), whose })
    }
    /// Alle mit demselben `UpgradeCode`
    pub fn related(world: &dyn World, upgrade: &str) -> Vec<Product> {
        let Some(short) = packed(upgrade) else { return Vec::new() };
        let mut all = Vec::new();
        for whose in [Whose::User(world.user()), Whose::Everyone] {
            for (name, _) in world.values(&whose.public("UpgradeCodes", &short)) {
                let code = unpacked(&name).filter(|_| world.keys(&whose.public("Products", &name)).is_some());
                all.extend(code.map(|code| Product { code, whose: whose.clone() }));
            }
        }
        all
    }
    pub fn properties(&self) -> Key {
        self.whose.data("Products", &self.packed()).child("InstallProperties")
    }
    /// Zustand eines Merkmals. `None`, wenn es das nicht gibt
    pub fn feature(&self, world: &dyn World, name: &str) -> Option<i32> {
        let text = world.value(&self.whose.public("Features", &self.packed()), name)?.to_text()?;
        Some(if text.starts_with('\u{6}') { state::ABSENT } else { state::LOCAL })
    }
    pub fn info(&self, world: &dyn World, name: &str) -> Option<String> {
        const PUBLIC: [(&str, &str); 7] = [("PackageCode", "PackageCode"), ("AssignmentType", "Assignment"), ("ProductName", "ProductName"), ("Language", "Language"), ("Transforms", "Transforms"),
            ("ProductIcon", "ProductIcon"), ("InstanceType", "InstanceType")];
        let public = self.whose.public("Products", &self.packed());
        if name == "PackageName" {
            return world.value(&public.child("SourceList"), name)?.to_text();
        }
        let (key, name) = match PUBLIC.iter().find(|one| one.0 == name) {
            Some(one) => (public, one.1),
            None => (self.properties(), match name {
                "InstalledProductName" => "DisplayName",
                "VersionString" => "DisplayVersion",
                name => name,
            }),
        };
        let value = world.value(&key, name)?;
        let text = value.to_text().or_else(|| value.to_number().map(|number| format!("{number}")))?;
        if name == "PackageCode" { unpacked(&text) } else { Some(text) }
    }
    /// Wo die Komponente liegt, als Text wie in der Registry
    pub fn component(&self, world: &dyn World, id: &str) -> Option<String> {
        world.value(&self.whose.data("Components", &packed(id)?), &self.packed())?.to_text()
    }
}
/// Schreibt `HKEY_LOCAL_MACHINE\Software\Firma` mit einer Zahl für den Zweig, wie es der Installer tut: `02:\Software\Firma\`.
pub fn key_path(key: &Key, name: &str) -> String {
    let hive = match key.hive {
        Hive::Classes => 0,
        Hive::User => 1,
        Hive::Machine => 2,
        Hive::Users => 3,
    };
    format!(r"{}{hive}:\{}\{name}", if key.wide { 2 } else { 0 }, key.path)
}
pub fn read_key_path(text: &str) -> Option<(Key, String)> {
    let (number, rest) = text.split_once(":\\")?;
    let (wide, hive) = match number.as_bytes() {
        [wide @ (b'0' | b'2'), hive] => (*wide == b'2', *hive),
        _ => return None,
    };
    let hive = [Hive::Classes, Hive::User, Hive::Machine, Hive::Users].get(usize::from(hive.wrapping_sub(b'0'))).copied()?;
    let (path, name) = rest.rsplit_once('\\')?;
    Some((Key::new(hive, path, wide), name.into()))
}
