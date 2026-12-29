// SPDX-License-Identifier: GPL-2.0-or-later
//! Anzeichen dafür, dass jemand im Netz mithören will. Wer nur still lauscht, ist nicht zu bemerken. Bemerken lässt sich, wenn sich jemand
//! dazwischenstellt: als Router ausgibt, eigene Adressen verteilt oder einen anderen Nameserver unterschiebt.
//!
//! Lieber fehlt einmal ein Hinweis, als dass ständig einer kommt. Deshalb zählt nichts, was in Heimnetzen üblich ist: ein eigener
//! Nameserver, auch einer mit Sperrlisten, zwei Router, die sich eine Adresse teilen, oder ein zweiter Verteiler mit demselben Router.
use crate::wire::{as_v4, is_private, v4, Mac};
use alloc::{string::String, vec::Vec};

/// So lange dürfen beide Antworten auseinanderliegen.
const TOGETHER: u64 = 60_000;
/// So oft fragt der PC selbst nach, jede Sekunde einmal.
const ASKS: u32 = 3;
/// Hat der alte Router bis dahin nicht geantwortet, gibt es nur noch den neuen.
const ALONE: u64 = 5000;
/// Mehr merkt er sich nicht, egal, was jemand schickt.
const MOST_SIGNS: usize = 16;
const MOST_TOLD: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sign {
    /// Zwei Geräte sagen, sie seien der Router.
    TwoRouters { ip: u128, known: Mac, other: Mac },
    /// Statt des bisherigen Routers antwortet unter seiner Adresse ein anderes Gerät.
    OtherRouter { ip: u128, known: Mac, other: Mac },
    /// Ein zweiter verteilt Adressen und nennt einen anderen Router. Ist `router` falsch, unterscheiden sich nur die Nameserver.
    TwoServers { server: u32, other: u32, router: bool },
    /// Das Netz verlangt einen Vermittler für Webseiten.
    Proxy(String),
}
impl Sign {
    /// Ist es im eigenen Netz überhaupt etwas Auffälliges?
    pub fn counts(&self, home: bool) -> bool {
        match self {
            Sign::TwoRouters { .. } | Sign::OtherRouter { .. } => true,
            Sign::TwoServers { router, .. } => *router || !home,
            // Firmen verteilen so ihren eigenen.
            Sign::Proxy(_) => !home,
        }
    }
}

/// Teilen sich mehrere Router eine Adresse, haben sie auch eine gemeinsame Karte: VRRP und CARP, HSRP, GLBP. Daneben melden sie sich mit
/// ihrer eigenen.
fn is_shared(mac: Mac) -> bool {
    matches!(mac, [0, 0, 0x5e, 0, 1 | 2, _] | [0, 0, 0x0c, 0x07, 0xac, _] | [0, 0, 0x0c, 0x9f, 0xf0..=0xff, _] | [0, 7, 0xb4, ..])
}

/// Ein anderes Gerät hat sich als Router gemeldet.
struct Doubt {
    other: Mac,
    since: u64,
    again: u64,
    asked: u32,
    /// So oft hat es sich gemeldet.
    count: u32,
    /// Und der bisherige hat sich seitdem auch gemeldet.
    known: bool,
}
struct Gate {
    ip: u128,
    mac: Mac,
    doubt: Option<Doubt>,
    told: Vec<Mac>,
}
#[derive(Default)]
pub struct Watch {
    /// Einer für IPv4, einer für IPv6
    gates: Vec<Gate>,
    signs: Vec<Sign>,
}
impl Watch {
    pub fn tell(&mut self, sign: Sign) {
        if self.signs.len() < MOST_SIGNS && !self.signs.contains(&sign) {
            self.signs.push(sign);
        }
    }
    /// Was seit dem letzten Mal dazukam
    pub fn take(&mut self) -> Vec<Sign> {
        core::mem::take(&mut self.signs)
    }
    pub fn has_signs(&self) -> bool {
        !self.signs.is_empty()
    }
    /// Jemand sagt, dass der Router `ip` diese Adresse der Karte hat. Aufrufen nur für den Router, der gerade gilt.
    pub fn claim(&mut self, now: u64, ip: u128, mac: Mac) {
        if mac[0] & 1 != 0 || mac == [0; 6] {
            return;
        }
        let Some(gate) = self.gates.iter_mut().find(|gate| gate.ip == ip) else {
            // Je Art nur einer, der alte gilt nicht mehr.
            self.gates.retain(|gate| as_v4(gate.ip).is_some() != as_v4(ip).is_some());
            return self.gates.push(Gate { ip, mac, doubt: None, told: Vec::new() });
        };
        if mac == gate.mac {
            if let Some(doubt) = &mut gate.doubt {
                doubt.known = true;
            }
        } else if is_shared(mac) || is_shared(gate.mac) || gate.told.contains(&mac) {
            return;
        } else {
            match &mut gate.doubt {
                Some(doubt) if doubt.other == mac => doubt.count += 1,
                Some(_) => return,
                None => gate.doubt = Some(Doubt { other: mac, since: now, again: now, asked: 0, count: 1, known: false }),
            }
        }
        // Einmal kann ein Versehen sein, etwa von einem Gerät, das gerade eine neue Adresse bekommt.
        if let Some(doubt) = gate.doubt.take_if(|doubt| doubt.known && doubt.count >= 2) {
            if gate.told.len() < MOST_TOLD {
                gate.told.push(doubt.other);
            }
            let sign = Sign::TwoRouters { ip, known: gate.mac, other: doubt.other };
            self.tell(sign);
        }
    }
    /// Erledigt Fälliges. Nach diesen Routern soll der PC jetzt fragen.
    pub fn run(&mut self, now: u64) -> Vec<u128> {
        let (mut asks, mut signs) = (Vec::new(), Vec::new());
        for gate in &mut self.gates {
            let Some(doubt) = &mut gate.doubt else { continue };
            if now >= doubt.since + ALONE && !doubt.known && doubt.count >= 2 {
                signs.push(Sign::OtherRouter { ip: gate.ip, known: gate.mac, other: doubt.other });
                (gate.mac, gate.doubt) = (doubt.other, None);
            } else if now >= doubt.since + TOGETHER {
                gate.doubt = None;
            } else if doubt.asked < ASKS && now >= doubt.again {
                (doubt.asked, doubt.again) = (doubt.asked + 1, now + 1000);
                asks.push(gate.ip);
            }
        }
        signs.into_iter().for_each(|sign| self.tell(sign));
        asks
    }
    pub fn deadline(&self) -> u64 {
        self.gates.iter().filter_map(|gate| gate.doubt.as_ref()).map(|doubt| match doubt {
            _ if doubt.asked < ASKS => doubt.again,
            _ if !doubt.known && doubt.count >= 2 => doubt.since + ALONE,
            _ => doubt.since + TOGETHER,
        }).min().unwrap_or(u64::MAX)
    }
}

/// Bekannte öffentliche Nameserver. Wer einen davon einträgt, hat sich das ausgesucht.
const USUAL_NAMES: &[u32] = &[0x0101_0101, 0x0100_0001, 0x0101_0102, 0x0100_0002, 0x0101_0103, 0x0100_0003, // Cloudflare
    0x0808_0808, 0x0808_0404, // Google
    0x0909_0909, 0x9570_7070, 0x0909_090a, 0x9570_700a, 0x0909_090b, 0x9570_700b, // Quad9
    0xd043_dede, 0xd043_dcdc, 0xd043_de7b, 0xd043_dc7b, // OpenDNS
    0x5e8c_0e0e, 0x5e8c_0f0f, 0x5e8c_0e0f, 0x5e8c_0f10, // AdGuard
    0xc16e_5100, 0xb9fd_0500, 0xc16e_5109, 0xb9fd_0509, 0xc16e_5101, 0xb9fd_0501]; // DNS0.EU
/// Welcher Nameserver neu und auffällig ist. `live`: Das Netz war dazwischen nie weg.
///
/// Im privaten Netz ist jeder eigene in Ordnung, ob verschlüsselt oder nicht. Auffällig ist dort nur ein fremder im Internet, den vorher
/// niemand nannte: So sieht es aus, wenn jemand den Router umgestellt hat.
pub fn strange_name(before: [u32; 2], now: [u32; 2], home: bool, live: bool) -> Option<u32> {
    if before == [0; 2] || !home && !live {
        return None;
    }
    // Dazu zählen auch die Adressen, die ein Anbieter mehreren Kunden gibt. So etwas nutzen private Netze zwischen den eigenen Geräten.
    let own = |name: u32| is_private(v4(name)) || name >> 22 == 0x6440_0000 >> 22;
    now.into_iter().find(|&name| {
        let near = before.iter().any(|&old| old != 0 && old >> 16 == name >> 16);
        name != 0 && !near && !USUAL_NAMES.contains(&name) && !(home && own(name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const IP: u128 = v4(0xc000_0201);
    const ONE: Mac = [2, 0, 0, 0, 0, 1];
    const TWO: Mac = [2, 0, 0, 0, 0, 2];

    /// Läuft bis `until`. `answers` sagt, wer auf eine Frage antwortet.
    fn go(watch: &mut Watch, from: u64, until: u64, answers: &[Mac]) -> (Vec<Sign>, u32) {
        let (mut now, mut asked) = (from, 0);
        while now <= until {
            for ip in watch.run(now) {
                asked += 1;
                answers.iter().for_each(|&mac| watch.claim(now, ip, mac));
            }
            let next = watch.deadline();
            assert!(next > now, "dreht sich im Kreis: {now}");
            now = next;
        }
        (watch.take(), asked)
    }

    #[test]
    fn two_routers() {
        let mut watch = Watch::default();
        watch.claim(0, IP, ONE);
        watch.claim(5, IP, ONE);
        assert_eq!((watch.deadline(), go(&mut watch, 5, 100_000, &[])), (u64::MAX, (Vec::new(), 0)));
        // Jemand meldet sich ungefragt immer wieder, auf Fragen antwortet nur der echte.
        watch.claim(10, IP, TWO);
        assert!(go(&mut watch, 10, 2500, &[ONE]).0.is_empty());
        watch.claim(10_000, IP, TWO);
        let two = Sign::TwoRouters { ip: IP, known: ONE, other: TWO };
        assert_eq!(watch.take(), [two.clone()]);
        // Dasselbe steht nicht ständig da.
        (0..100).for_each(|i| watch.claim(20_000 + i, IP, TWO));
        assert_eq!(go(&mut watch, 20_100, 200_000, &[ONE, TWO]), (Vec::new(), 0));
        // Antworten beide, geht es sofort.
        let mut watch = Watch::default();
        watch.claim(0, IP, ONE);
        watch.claim(1, IP, TWO);
        assert_eq!(go(&mut watch, 1, 1, &[TWO, ONE]), (vec![two], 1));
    }
    #[test]
    fn other_router() {
        let mut watch = Watch::default();
        watch.claim(0, IP, ONE);
        // Ein einzelnes Versehen ist kein Zeichen, egal, ob der Router gerade antwortet.
        for answers in [&[ONE][..], &[]] {
            watch.claim(1, IP, TWO);
            assert_eq!(go(&mut watch, 1, 100_000, answers), (Vec::new(), 3));
        }
        watch.claim(200_000, IP, TWO);
        assert_eq!(go(&mut watch, 200_000, 300_000, &[TWO]), (vec![Sign::OtherRouter { ip: IP, known: ONE, other: TWO }], 3));
        // Danach ist der neue der bekannte.
        watch.claim(300_001, IP, TWO);
        assert_eq!(watch.deadline(), u64::MAX);
    }
    /// Zwei Router, die füreinander einspringen, melden sich mit der gemeinsamen und der eigenen Karte.
    #[test]
    fn shared_address() {
        for shared in [[0, 0, 0x5e, 0, 1, 7], [0, 0, 0x5e, 0, 2, 7], [0, 0, 0x0c, 0x07, 0xac, 1], [0, 0, 0x0c, 0x9f, 0xf0, 1], [0, 7, 0xb4, 0, 1, 1]] {
            for pair in [[shared, ONE], [ONE, shared]] {
                let mut watch = Watch::default();
                (0..20).for_each(|i| watch.claim(i, IP, pair[i as usize % 2]));
                assert_eq!(go(&mut watch, 20, 100_000, &pair), (Vec::new(), 0));
            }
        }
        // Jede Art von Adresse hat ihren eigenen Router, und eine Gruppe ist keiner.
        let mut watch = Watch::default();
        for mac in [ONE, [3, 0, 0, 0, 0, 1], [0; 6], [0xff; 6]] {
            watch.claim(0, IP, mac);
        }
        watch.claim(0, 0xfe80 << 112 | 1, TWO);
        watch.claim(0, v4(0xc000_0301), TWO);
        assert!(go(&mut watch, 0, 100_000, &[]) == (Vec::new(), 0) && watch.gates.len() == 2);
    }
    #[test]
    fn name_servers() {
        let (router, pihole, provider, sibling, foreign) = (0xc0a8_b201, 0xc0a8_b235, 0xd9ed_9711, 0xd9ed_94fe, 0xb9e8_1505);
        for own in [[pihole, 0], [pihole, router], [0x0a00_0005, 0], [0xac10_0102, 0], [0x6464_6464, 0], [0x0909_0909, 0x9570_7070], [0x0101_0101, 0], [0, 0], [router, 0]] {
            for live in [false, true] {
                assert_eq!(strange_name([router, 0], own, true, live), None, "Fehlalarm bei {own:x?}");
            }
        }
        assert_eq!(strange_name([provider, 0], [sibling, 0], true, false), None);
        assert_eq!(strange_name([router, 0], [foreign, 0], true, false), Some(foreign));
        assert_eq!(strange_name([router, 0], [router, foreign], true, true), Some(foreign));
        // Beim ersten Mal gibt es nichts zu vergleichen.
        assert_eq!(strange_name([0, 0], [foreign, 0], true, true), None);
        // Fremde Netze stellen ständig um. Dort zählt es nur mitten in der Verbindung, und dann auch bei einem aus dem Netz selbst.
        assert_eq!(strange_name([router, 0], [foreign, 0], false, false), None);
        assert_eq!(strange_name([router, 0], [0x0a00_0005, 0], false, true), Some(0x0a00_0005));
        assert_eq!(strange_name([router, 0], [0x0808_0808, 0], false, true), None);
    }
    #[test]
    fn at_home() {
        let servers = |router| Sign::TwoServers { server: 1, other: 2, router };
        for (sign, home) in [(Sign::TwoRouters { ip: IP, known: ONE, other: TWO }, true), (servers(true), true), (servers(false), false), (Sign::Proxy("http://a/wpad.dat".into()), false)] {
            assert!(sign.counts(home) || !home);
            assert_eq!(sign.counts(true), home);
            assert!(sign.counts(false));
        }
        let mut watch = Watch::default();
        (0..100).for_each(|i| watch.tell(Sign::TwoServers { server: 1, other: i, router: true }));
        watch.tell(Sign::TwoServers { server: 1, other: 0, router: true });
        assert_eq!(watch.take().len(), MOST_SIGNS);
    }
}
