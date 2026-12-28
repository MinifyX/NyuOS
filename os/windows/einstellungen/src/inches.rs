// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie groß die Bildschirme in echt sind, und was daraus für die Darstellung folgt, siehe `grafik::inches`. Gemerkt wird alles je
//! Bildschirm und nicht je Anschluss: Wer das Kabel umsteckt, muss nichts neu einstellen.
use crate::{store, wallpaper};
use alloc::{format, string::String, vec::Vec};
use grafik::{inches::*, Scale};
use nt::{system::SYSTEM_SCREEN, window::{MODE_SCALE, MOST_SCREENS, SCREEN_WORDS}};

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);
const KEY: &str = r"Software\NyuOS\Bildschirme";
/// „Überall gleich groß“: 1 = an, 2 = aus, fehlt = wenn es passt
const SAME: &str = "Gleich gross";
/// 1 = „Überall gleich groß“ hat den ersten über die empfohlene Größe angehoben, der Benutzer hat das nicht gewählt.
const LIFTED: &str = "Angehoben";

/// Ein angeschlossener Bildschirm, in der Reihenfolge von `NyuQueryScreens`
#[derive(Clone, PartialEq)]
pub struct Monitor {
    pub output: usize,
    pub scale: Scale,
    /// Name, unter dem er sich merken lässt
    key: String,
    /// Diagonale in Zehntelzoll, wie er sie meldet und wie der Benutzer sie eingetragen hat
    pub told: Option<i32>,
    pub own: Option<i32>,
    pub size: (i32, i32),
}
impl Monitor {
    pub fn shown(&self) -> Shown {
        Shown { size: self.size, inches: self.own.or(self.told) }
    }
    /// Eigene Größe, wenn nicht alle gleich sein sollen, 0 = wie auf dem ersten
    fn percent(&self) -> u32 {
        store::number(KEY, &format!("{} Prozent", self.key)).filter(|percent| (100..=300).contains(percent)).unwrap_or(0)
    }
}

pub fn monitors() -> Vec<Monitor> {
    let mut list = [[0; SCREEN_WORDS]; MOST_SCREENS];
    unsafe { NyuQueryScreens(&mut list) };
    let all = crate::about::ask(SYSTEM_SCREEN);
    let mut monitors: Vec<Monitor> = Vec::new();
    for one in list.iter().filter(|one| one[2] > one[0]) {
        let output = one[11] as usize;
        let edid = all.get(output * 128..(output + 1) * 128).unwrap_or(&[]);
        let mut key = name(edid).unwrap_or_else(|| format!("Anschluss {}", output + 1));
        // Zwei gleiche ohne Seriennummer unterscheidet nur der Anschluss.
        if monitors.iter().any(|other| other.key == key) {
            key += &format!("-{}", output + 1);
        }
        let own = store::number(KEY, &format!("{key} Zoll")).map(|value| value as i32).filter(|value| (LEAST..=MOST).contains(value));
        monitors.push(Monitor { output, scale: Scale::new(one[10]), key, told: told(edid), own, size: (one[8], one[9]) });
    }
    monitors
}
fn shown(monitors: &[Monitor]) -> Vec<Shown> {
    monitors.iter().map(Monitor::shown).collect()
}
/// Soll überall alles gleich groß sein?
pub fn is_same(monitors: &[Monitor]) -> bool {
    monitors.len() > 1 && match store::number(KEY, SAME) {
        Some(value) => value == 1,
        None => is_near(&shown(monitors)),
    }
}
/// Richtet er sich gerade nach dem ersten?
pub fn follows(monitors: &[Monitor], at: usize) -> bool {
    at > 0 && is_same(monitors) && percents(100, &shown(monitors)).get(at).is_some_and(Option::is_some)
}
/// Womit der erste mindestens zeichnen muss, damit die anderen mitkommen
fn floor(monitors: &[Monitor]) -> i32 {
    if is_same(monitors) { least(&shown(monitors)) } else { 100 }
}
/// Stufen, die auf diesen Bildschirm passen. Für den ersten kommt die kleinste dazu, mit der noch alle gleich sein können.
pub fn steps(monitors: &[Monitor], at: usize) -> Vec<i32> {
    let Some(one) = monitors.get(at) else { return Vec::new() };
    let floor = if at == 0 { floor(monitors) } else { 100 };
    let mut steps: Vec<i32> = Scale::STEPS.into_iter().filter(|&percent| percent > floor).collect();
    steps.insert(0, floor);
    steps.retain(|&percent| Scale::new(percent).fits(one.size));
    if steps.is_empty() {
        steps.push(one.scale.percent());
    }
    steps
}
/// Stellt jeden Bildschirm auf seine Größe. Das gehört nach jeder Änderung an Auflösung, Größe oder Diagonale.
pub fn apply() -> Result<(), &'static str> {
    arrange(true)
}
/// Dasselbe nach der Anmeldung und wenn ein Bildschirm kam oder ging. Ohne eigene Wahl bleibt der erste, wie er ist.
pub fn restore() -> Result<(), &'static str> {
    arrange(false)
}
fn arrange(always: bool) -> Result<(), &'static str> {
    let monitors = monitors();
    let Some(first) = monitors.first() else { return Ok(()) };
    let set = |percent: i32, output: usize| match unsafe { NyuSetMode(percent as u32, output as u32, MODE_SCALE) } {
        nt::Status::SUCCESS => Ok(()),
        nt::Status::NO_MEMORY => Err("Dafür reicht der Speicher nicht."),
        _ => Err("Die Größe lässt sich gerade nicht ändern."),
    };
    let is_same = is_same(&monitors);
    let own = wallpaper::own_scale().is_some();
    let was_lifted = store::number(KEY, LIFTED) == Some(1);
    let wanted = if always || own || is_same || was_lifted {
        let (scale, floor) = (wallpaper::wanted_scale(), floor(&monitors));
        set(scale.max(floor), first.output)?;
        match !own && floor > scale {
            lifted if lifted == was_lifted => {}
            true => _ = store::set_number(KEY, LIFTED, 1),
            false => store::remove(KEY, LIFTED),
        }
        scale.max(floor)
    } else {
        first.scale.percent()
    };
    // Mehr, als auf den ersten passt, gibt ihm der Kernel nicht. Die anderen richten sich nach dem, was gilt.
    let now = Scale::new(wanted).limited(first.size).percent();
    let same = percents(now, &shown(&monitors));
    monitors.iter().zip(same).skip(1).try_for_each(|(one, same)| {
        set(same.filter(|_| is_same).map_or(one.percent() as i32, |percent| percent.clamp(100, 300)), one.output)
    })
}
const FORGOTTEN: &str = "Das gilt jetzt, ließ sich aber nicht merken. Nach einem Neustart ist es wieder wie vorher.";
pub fn set_same(on: bool) -> Result<(), &'static str> {
    let kept = store::set_number(KEY, SAME, if on { 1 } else { 2 });
    apply()?;
    if kept { Ok(()) } else { Err(FORGOTTEN) }
}
/// Trägt eine Diagonale ein. Die gemeldete braucht keinen Eintrag, `None` nimmt auch wieder die.
pub fn set_inches(one: &Monitor, inches: Option<i32>) -> Result<(), &'static str> {
    let name = format!("{} Zoll", one.key);
    let kept = match inches.filter(|_| inches != one.told) {
        Some(inches) => store::set_number(KEY, &name, inches as u32),
        None => {
            store::remove(KEY, &name);
            true
        }
    };
    if !kept {
        return Err("Die Bildschirmgröße ließ sich nicht merken.");
    }
    apply()
}
/// Eigene Größe eines weiteren Bildschirms
pub fn set_percent(one: &Monitor, percent: i32) -> Result<(), &'static str> {
    let kept = store::set_number(KEY, &format!("{} Prozent", one.key), percent as u32);
    apply()?;
    if kept { Ok(()) } else { Err(FORGOTTEN) }
}
/// „27“ oder „15,6“
pub fn text(tenths: i32) -> String {
    if tenths % 10 == 0 { format!("{}", tenths / 10) } else { format!("{},{}", tenths / 10, tenths % 10) }
}
/// Was jemand dafür tippt. Komma und Punkt gelten beide, dahinter darf „Zoll“ oder ein Zollzeichen stehen.
pub fn read(text: &str) -> Option<i32> {
    let text = text.trim().trim_end_matches("Zoll").trim_end_matches(['"', '″', '”']).trim();
    let (whole, rest) = text.split_once([',', '.']).unwrap_or((text, "0"));
    let digits = |text: &str| (!text.is_empty() && text.len() < 5 && text.bytes().all(|byte| byte.is_ascii_digit())).then_some(());
    digits(whole).and(digits(rest))?;
    // Hundertstel werden gerundet.
    let rest = format!("{rest}0");
    let hundredths: i32 = rest[..2].parse().ok()?;
    Some(whole.parse::<i32>().ok()? * 10 + (hundredths + 5) / 10).filter(|value| (LEAST..=MOST).contains(value))
}
