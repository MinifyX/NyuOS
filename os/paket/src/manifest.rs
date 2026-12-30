// SPDX-License-Identifier: GPL-2.0-or-later
//! Was in einem Paket steckt und was es verlangt: `AppxManifest.xml`, dazu das Verzeichnis eines Bündels und die Prüfsummen
use crate::{length, name::*};
use alloc::{string::String, vec::Vec};
use krypto::rsa::Kind;
use ordner::{zip, Path};
use xml::{Id, Tree};

const SPACES: [&str; 2] = ["http://schemas.microsoft.com/appx/manifest/foundation/windows10", "http://schemas.microsoft.com/appx/2010/manifest"];
const RESTRICTED: &str = "http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities";
const BUNDLES: [&str; 5] = ["http://schemas.microsoft.com/appx/2013/bundle", "http://schemas.microsoft.com/appx/2016/bundle", "http://schemas.microsoft.com/appx/2017/bundle",
    "http://schemas.microsoft.com/appx/2018/bundle", "http://schemas.microsoft.com/appx/2019/bundle"];
const BLOCK_MAP: &str = "http://schemas.microsoft.com/appx/2010/blockmap";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Architecture {
    X86,
    X64,
    Arm,
    Arm64,
    /// 64-Bit-ARM, führt auch Teile für x86 aus
    X86OnArm64,
    Neutral,
}
impl Architecture {
    fn read(text: Option<&str>) -> Option<Self> {
        Some(match text.unwrap_or("neutral").to_ascii_lowercase().as_str() {
            "x86" => Self::X86,
            "x64" => Self::X64,
            "arm" => Self::Arm,
            "arm64" => Self::Arm64,
            "x86a64" => Self::X86OnArm64,
            "neutral" => Self::Neutral,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::X86 => "x86",
            Self::X64 => "x64",
            Self::Arm => "arm",
            Self::Arm64 => "arm64",
            Self::X86OnArm64 => "x86a64",
            Self::Neutral => "neutral",
        }
    }
}
/// Ein Paket, ohne das es nicht geht
#[derive(Clone, Debug, PartialEq)]
pub struct Dependency {
    pub name: String,
    pub publisher: String,
    pub least: Version,
}
/// Für welches Windows es gedacht ist, etwa `Windows.Desktop`
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub name: String,
    pub least: Version,
    pub tested: Version,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CapabilityKind {
    /// Darf jede App verlangen
    Usual,
    /// Braucht bei Microsoft eine Genehmigung, etwa `runFullTrust`
    Restricted,
    /// Ein Gerät wie die Kamera
    Device,
    /// Vom Hersteller eines Geräts
    Custom,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Capability {
    pub name: String,
    pub kind: CapabilityKind,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Application {
    pub id: String,
    /// Ab dem Ordner des Pakets, leer bei Seiten aus dem Netz
    pub program: Path,
    /// Die Klasse, mit der es anfängt, bei klassischen Programmen `Windows.FullTrustApplication`
    pub entry: String,
    /// Ein gewöhnliches Programm in einem Paket, keine UWP-App
    pub is_classic: bool,
    /// Kann auch `ms-resource:…` sein. Der Text dazu steht dann in `resources.pri`.
    pub title: String,
    pub about: String,
    /// Bild für die Liste der Programme, ohne den Zusatz für die Größe
    pub picture: Path,
    pub is_hidden: bool,
    /// Adressen wie `beispiel:`, ohne den Doppelpunkt
    pub protocols: Vec<String>,
    /// Endungen mit Punkt
    pub file_types: Vec<String>,
    /// Unter diesen Namen startet es in der Konsole.
    pub aliases: Vec<String>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Threading {
    Both,
    /// Nur in Threads, die ihre Objekte selbst bedienen
    Single,
    /// Nur in den gemeinsamen
    Free,
}
/// Eine Bibliothek im Paket und die Klassen der Windows Runtime darin
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub library: Path,
    pub classes: Vec<(String, Threading)>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub identity: Identity,
    pub title: String,
    pub company: String,
    pub logo: Path,
    /// Nur für andere Pakete da, etwa eine Laufzeit
    pub is_framework: bool,
    /// Nur Sprachen oder Bilder für ein anderes
    pub is_resource: bool,
    pub targets: Vec<Target>,
    pub dependencies: Vec<Dependency>,
    pub capabilities: Vec<Capability>,
    pub applications: Vec<Application>,
    pub servers: Vec<Server>,
}

fn space(tree: &Tree, id: Id) -> &str {
    tree.space(id, xml::split(tree.name(id)).0).unwrap_or("")
}
fn root(bytes: &[u8], name: &str, spaces: &[&str]) -> Option<(Tree, Id)> {
    let tree = xml::parse(&xml::decode(bytes).ok()?, false).ok()?;
    let root = tree.root()?;
    (tree.local(root) == name && spaces.contains(&space(&tree, root))).then_some((tree, root))
}
/// Ein Attribut, egal mit welcher Vorsilbe
fn attribute<'a>(tree: &'a Tree, id: Id, name: &str) -> Option<&'a str> {
    tree.attribute(id, name).or_else(|| tree.attributes(id).iter().find(|one| !one.0.starts_with("xmlns:") && xml::split(&one.0).1 == name).map(|one| &*one.1))
}
fn text(tree: &Tree, id: Id, name: &str) -> String {
    tree.child(id, name).map(|id| tree.text(id).trim().into()).unwrap_or_default()
}
fn flag(text: &str) -> bool {
    matches!(text, "true" | "1")
}
/// Ein Pfad im Paket. Fehlt er, ist er leer, führt er hinaus, gilt das ganze Manifest nicht.
fn path(text: Option<&str>) -> Option<Path> {
    match text.unwrap_or("") {
        "" => Some(Path::new()),
        text => zip::inner(text),
    }
}
fn identity(tree: &Tree, root: Id) -> Option<Identity> {
    let id = tree.child(root, "Identity")?;
    let get = |name| tree.attribute(id, name);
    let identity = Identity { name: get("Name")?.into(), version: Version::read(get("Version")?)?, publisher: get("Publisher")?.into(),
        architecture: Architecture::read(get("ProcessorArchitecture"))?, resource: get("ResourceId").unwrap_or("").into() };
    identity.is_fine().then_some(identity)
}
fn application(tree: &Tree, id: Id) -> Option<Application> {
    let name = tree.attribute(id, "Id")?;
    // Der Name kommt in Schlüssel und Verknüpfungen.
    let is_fine = |name: &str| (1..=64).contains(&name.len()) && name.split('.').all(|part| part.starts_with(|c: char| c.is_ascii_alphabetic()) && part.bytes().all(|c| c.is_ascii_alphanumeric()));
    let look = tree.child(id, "VisualElements");
    let shown = |name| look.and_then(|look| tree.attribute(look, name));
    let entry = tree.attribute(id, "EntryPoint").unwrap_or("");
    let mut new = Application {
        id: is_fine(name).then(|| name.into())?,
        program: path(tree.attribute(id, "Executable"))?,
        entry: entry.into(),
        is_classic: matches!(entry, "Windows.FullTrustApplication" | "Windows.PartialTrustApplication")
            || attribute(tree, id, "RuntimeBehavior").is_some_and(|kind| matches!(kind, "packagedClassicApp" | "win32App")),
        title: shown("DisplayName").unwrap_or("").into(),
        about: shown("Description").unwrap_or("").into(),
        picture: path(shown("Square44x44Logo").or(shown("Square30x30Logo")).or(shown("SmallLogo")))?,
        is_hidden: shown("AppListEntry") == Some("none"),
        protocols: Vec::new(),
        file_types: Vec::new(),
        aliases: Vec::new(),
    };
    for at in tree.child(id, "Extensions").into_iter().flat_map(|all| tree.below(all)) {
        match tree.local(at) {
            "Protocol" => new.protocols.extend(tree.attribute(at, "Name").map(str::to_ascii_lowercase)),
            "FileType" => new.file_types.push(tree.text(at).trim().to_lowercase()),
            "ExecutionAlias" => new.aliases.extend(tree.attribute(at, "Alias").map(String::from)),
            _ => {}
        }
    }
    // Ein Alias ist der Name eines Programms, kein Pfad.
    new.aliases.retain(|name| ordner::names::check(name).is_ok() && name.to_ascii_lowercase().ends_with(".exe"));
    new.file_types.retain(|kind| kind.len() > 1 && kind.starts_with('.') && ordner::names::check(&kind[1..]).is_ok());
    new.protocols.retain(|name| name.starts_with(|c: char| c.is_ascii_lowercase()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.')));
    Some(new)
}
/// Klassen der Windows Runtime in Bibliotheken des Pakets
fn server(tree: &Tree, id: Id) -> Option<Server> {
    let library = path(Some(tree.text(tree.child(id, "Path")?).trim())).filter(|path| !path.is_empty())?;
    let classes = tree.elements(id).filter(|&at| tree.local(at) == "ActivatableClass").map(|at| {
        let threading = match tree.attribute(at, "ThreadingModel")? {
            "both" => Threading::Both,
            "STA" => Threading::Single,
            "MTA" => Threading::Free,
            _ => return None,
        };
        Some((tree.attribute(at, "ActivatableClassId")?.into(), threading))
    }).collect::<Option<Vec<_>>>()?;
    Some(Server { library, classes })
}
impl Manifest {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let (tree, root) = root(bytes, "Package", &SPACES)?;
        let properties = tree.child(root, "Properties")?;
        let list = |of: &str| tree.child(root, of).into_iter().flat_map(|all| tree.elements(all)).collect::<Vec<_>>();
        let version = |id, name| tree.attribute(id, name).map_or(Some(Version::default()), Version::read);
        let (mut targets, mut dependencies) = (Vec::new(), Vec::new());
        for id in list("Dependencies") {
            let name = || tree.attribute(id, "Name").map(String::from);
            match tree.local(id) {
                "TargetDeviceFamily" => targets.push(Target { name: name()?, least: version(id, "MinVersion")?, tested: version(id, "MaxVersionTested")? }),
                "PackageDependency" => dependencies.push(Dependency { name: name()?, publisher: tree.attribute(id, "Publisher").unwrap_or("").into(), least: version(id, "MinVersion")? }),
                _ => {}
            }
        }
        let capabilities = list("Capabilities").into_iter().map(|id| {
            let kind = match tree.local(id) {
                "DeviceCapability" => CapabilityKind::Device,
                "CustomCapability" => CapabilityKind::Custom,
                _ if space(&tree, id) == RESTRICTED => CapabilityKind::Restricted,
                _ => CapabilityKind::Usual,
            };
            Some(Capability { name: tree.attribute(id, "Name")?.into(), kind })
        }).collect::<Option<_>>()?;
        let applications = list("Applications").into_iter().filter(|&id| tree.local(id) == "Application").map(|id| application(&tree, id)).collect::<Option<Vec<_>>>()?;
        if applications.iter().enumerate().any(|(at, one)| applications[..at].iter().any(|other| other.id.eq_ignore_ascii_case(&one.id))) {
            return None;
        }
        let servers = list("Extensions").into_iter().flat_map(|id| tree.elements(id)).filter(|&id| tree.local(id) == "InProcessServer").map(|id| server(&tree, id)).collect::<Option<_>>()?;
        Some(Manifest {
            identity: identity(&tree, root)?,
            title: text(&tree, properties, "DisplayName"),
            company: text(&tree, properties, "PublisherDisplayName"),
            logo: path(Some(&text(&tree, properties, "Logo")))?,
            is_framework: flag(&text(&tree, properties, "Framework")),
            is_resource: flag(&text(&tree, properties, "ResourcePackage")),
            targets, dependencies, capabilities, applications, servers,
        })
    }
    /// Verlangt es dieselben Rechte wie ein klassisches Programm?
    pub fn is_full_trust(&self) -> bool {
        self.capabilities.iter().any(|one| one.kind == CapabilityKind::Restricted && one.name == "runFullTrust")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PartKind {
    Application,
    /// Sprachen oder Bilder in anderen Größen
    Resource,
}
/// Ein Paket in einem Bündel
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: PartKind,
    pub version: Version,
    pub architecture: Architecture,
    pub resource: String,
    pub file: Path,
    /// Wo es in der Datei des Bündels anfängt. `None`: Es liegt nicht darin.
    pub(crate) at: Option<u64>,
    pub size: u64,
    /// Sprachen, für die es gedacht ist
    pub languages: Vec<String>,
}
pub(crate) fn bundle(bytes: &[u8]) -> Option<(Identity, Vec<Part>)> {
    let (tree, root) = root(bytes, "Bundle", &BUNDLES)?;
    let parts = tree.elements(tree.child(root, "Packages")?).filter(|&id| tree.local(id) == "Package").map(|id| {
        let get = |name| tree.attribute(id, name);
        let kind = match get("Type").unwrap_or("resource") {
            "application" => PartKind::Application,
            "resource" => PartKind::Resource,
            _ => return None,
        };
        let languages = tree.child(id, "Resources").into_iter().flat_map(|all| tree.elements(all)).filter_map(|one| tree.attribute(one, "Language")).map(String::from).collect();
        Some(Part { kind, version: Version::read(get("Version")?)?, architecture: Architecture::read(get("Architecture"))?, resource: get("ResourceId").unwrap_or("").into(),
            file: zip::inner(get("FileName")?)?, at: get("Offset").map(str::parse).transpose().ok()?, size: get("Size").map_or(Some(0), |size| size.parse().ok())?, languages })
    }).collect::<Option<_>>()?;
    Some((identity(&tree, root)?, parts))
}

pub(crate) struct Blocks {
    pub kind: Kind,
    pub files: Vec<Listed>,
}
pub(crate) struct Listed {
    pub name: Path,
    pub size: u64,
    pub sums: Vec<u8>,
}
pub(crate) fn blocks(bytes: &[u8]) -> Option<Blocks> {
    let (tree, root) = root(bytes, "BlockMap", &[BLOCK_MAP])?;
    let kind = match tree.attribute(root, "HashMethod")? {
        "http://www.w3.org/2001/04/xmlenc#sha256" => Kind::Sha256,
        "http://www.w3.org/2001/04/xmldsig-more#sha384" => Kind::Sha384,
        "http://www.w3.org/2001/04/xmlenc#sha512" => Kind::Sha512,
        _ => return None,
    };
    let files = tree.elements(root).filter(|&id| tree.local(id) == "File").map(|id| {
        let mut sums = Vec::new();
        for block in tree.elements(id).filter(|&block| tree.local(block) == "Block") {
            let sum = bytes_of(tree.attribute(block, "Hash")?).filter(|sum| sum.len() == length(kind))?;
            sums.extend(sum);
        }
        Some(Listed { name: zip::inner(tree.attribute(id, "Name")?)?, size: tree.attribute(id, "Size")?.parse().ok()?, sums })
    }).collect::<Option<_>>()?;
    Some(Blocks { kind, files })
}
/// Base64 mit Füllzeichen (RFC 4648)
fn bytes_of(text: &str) -> Option<Vec<u8>> {
    let (groups, []) = text.as_bytes().as_chunks::<4>() else { return None };
    let mut out = Vec::with_capacity(3 * groups.len());
    for (at, group) in groups.iter().enumerate() {
        let fill = group.iter().rev().take_while(|&&sign| sign == b'=').count();
        if fill > 2 || fill > 0 && at + 1 != groups.len() {
            return None;
        }
        let mut value = 0u32;
        for &sign in &group[..4 - fill] {
            value = value << 6 | u32::from(match sign {
                b'A'..=b'Z' => sign - b'A',
                b'a'..=b'z' => sign - b'a' + 26,
                b'0'..=b'9' => sign - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            });
        }
        value <<= 6 * fill;
        out.extend(&value.to_be_bytes()[1..4 - fill]);
    }
    Some(out)
}

#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn base64() {
        for (text, wanted) in [("", &b""[..]), ("Zg==", b"f"), ("Zm8=", b"fo"), ("Zm9v", b"foo"), ("Zm9vYmFy", b"foobar"), ("+/+/", &[0xfb, 0xff, 0xbf])] {
            assert_eq!(bytes_of(text).as_deref(), Some(wanted), "{text}");
        }
        for bad in ["Zg", "Zg=", "Z===", "====", "Zg==Zg==", "Zm9 ", "Zm9-"] {
            assert_eq!(bytes_of(bad), None, "{bad}");
        }
    }
    fn manifest(identity: &str, more: &str) -> Option<Manifest> {
        Manifest::read(alloc::format!(r#"<Package xmlns="{}" xmlns:uap="urn:uap" xmlns:rescap="{RESTRICTED}" xmlns:uap10="urn:uap10">
            <Identity {identity}/><Properties><DisplayName> Titel </DisplayName><PublisherDisplayName>Firma</PublisherDisplayName><Logo>Bilder\Logo.png</Logo></Properties>{more}</Package>"#, SPACES[0]).as_bytes())
    }
    const FINE: &str = r#"Name="Firma.Programm" Version="1.0.0.0" Publisher="CN=Firma""#;
    #[test]
    fn everything() {
        let found = manifest(FINE, r#"<Dependencies><TargetDeviceFamily Name="Windows.Universal" MinVersion="10.0.1.0" MaxVersionTested="10.0.2.0"/>
            <PackageDependency Name="Microsoft.VCLibs.140.00" MinVersion="14.0.30704.0" Publisher="CN=Microsoft"/></Dependencies>
            <Capabilities><Capability Name="internetClient"/><uap:Capability Name="musicLibrary"/><rescap:Capability Name="runFullTrust"/><DeviceCapability Name="webcam"/></Capabilities>
            <Applications><Application Id="Eins" Executable="Unter/App.exe" EntryPoint="Programm.App"><uap:VisualElements DisplayName="ms-resource:Titel" Description="Text" AppListEntry="none" Square44x44Logo="Bilder\Klein.png"/>
                <Extensions><uap:Extension Category="windows.protocol"><uap:Protocol Name="Beispiel"/></uap:Extension>
                <uap:Extension Category="windows.fileTypeAssociation"><uap:FileTypeAssociation Name="a"><uap:SupportedFileTypes><uap:FileType>.ABC</uap:FileType><uap:FileType>..\x</uap:FileType></uap:SupportedFileTypes></uap:FileTypeAssociation></uap:Extension>
                <uap:Extension Category="windows.appExecutionAlias"><uap:AppExecutionAlias><uap:ExecutionAlias Alias="eins.exe"/><uap:ExecutionAlias Alias="..\cmd.exe"/></uap:AppExecutionAlias></uap:Extension></Extensions></Application>
                <Application Id="Zwei" Executable="Zwei.exe" uap10:RuntimeBehavior="packagedClassicApp"/></Applications>
            <Extensions><Extension Category="windows.activatableClass.inProcessServer"><InProcessServer><Path>Teile.dll</Path><ActivatableClass ActivatableClassId="Teile.Ding" ThreadingModel="both"/></InProcessServer></Extension></Extensions>"#).unwrap();
        assert_eq!((&*found.title, &*found.company, found.logo), ("Titel", "Firma", ordner::names::units(r"Bilder\Logo.png")));
        assert_eq!(found.targets[0].tested, Version([10, 0, 2, 0]));
        assert_eq!(found.dependencies[0].least, Version([14, 0, 30704, 0]));
        assert_eq!(found.capabilities.iter().map(|one| one.kind).collect::<Vec<_>>(), [CapabilityKind::Usual, CapabilityKind::Usual, CapabilityKind::Restricted, CapabilityKind::Device]);
        let [one, two] = &found.applications[..] else { panic!() };
        assert_eq!(one.program, ordner::names::units(r"Unter\App.exe"));
        assert!(!one.is_classic && one.is_hidden && two.is_classic && one.protocols == ["beispiel"] && one.file_types == [".abc"] && one.aliases == ["eins.exe"]);
        assert_eq!(found.servers, [Server { library: ordner::names::units("Teile.dll"), classes: vec![("Teile.Ding".into(), Threading::Both)] }]);
        assert_eq!(found.identity.full(), "Firma.Programm_1.0.0.0_neutral__".to_owned() + &publisher_id("CN=Firma"));
    }
    #[test]
    fn impossible() {
        assert!(manifest(FINE, "").is_some());
        for bad in [r#"Name="a" Version="1.0.0.0" Publisher="CN=F""#, r#"Name="..\..\x" Version="1.0.0.0" Publisher="CN=F""#, r#"Name="Firma.Programm" Version="1.0" Publisher="CN=F""#,
            r#"Name="Firma.Programm" Version="1.0.0.0""#, r#"Name="Firma.Programm" Version="1.0.0.0" Publisher="CN=F" ProcessorArchitecture="mips""#,
            r#"Name="Firma.Programm" Version="1.0.0.0" Publisher="CN=F" ResourceId="a\b""#] {
            assert_eq!(manifest(bad, ""), None, "{bad}");
        }
        for bad in [r#"<Applications><Application Id="A" Executable="..\cmd.exe"/></Applications>"#, r#"<Applications><Application Id="A" Executable="C:\cmd.exe"/></Applications>"#,
            r#"<Applications><Application Id="A\B" Executable="a.exe"/></Applications>"#, r#"<Applications><Application Id="A" Executable="a.exe"/><Application Id="a" Executable="b.exe"/></Applications>"#,
            r#"<Extensions><Extension><InProcessServer><Path>..\a.dll</Path></InProcessServer></Extension></Extensions>"#] {
            assert_eq!(manifest(FINE, bad), None, "{bad}");
        }
        assert_eq!(Manifest::read(b"<Package/>"), None);
        assert_eq!(Manifest::read(b"kein XML"), None);
    }
}
