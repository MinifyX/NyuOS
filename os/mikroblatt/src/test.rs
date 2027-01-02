// SPDX-License-Identifier: GPL-2.0-or-later
use crate::state::{preset, Act, Field, Job, Own, Recording, State};
use alloc::{format, string::ToString, vec::Vec};
use grafik::{Scale, Surface, TextCache};
use klang::mic::{Band, Settings};
use klangwerk::voice::PRESETS;

/// With `EDITOR_BILDER` pictures are written to look at, with `DUNKEL` dark ones.
fn show(image: &Surface, name: &str) {
    if let Ok(folder) = std::env::var("EDITOR_BILDER") {
        let bounds = image.bounds();
        let mut out = format!("P6\n{} {}\n255\n", bounds.width(), bounds.height()).into_bytes();
        (0..bounds.height()).for_each(|y| image.read(y).iter().for_each(|&pixel| out.extend([pixel >> 16, pixel >> 8, pixel].map(|part| part as u8))));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
    }
}
struct Screen {
    image: Surface,
    cache: TextCache,
    size: (i32, i32),
}
impl Screen {
    fn new(state: &mut State, size: (i32, i32), percent: i32) -> Screen {
        if std::env::var("DUNKEL").is_ok() {
            grafik::set_shade(grafik::shade::DARK);
        }
        let scale = Scale::small(percent);
        state.base.scale = scale;
        Screen { image: Surface::new(scale.to(size.0), scale.to(size.1), 0).unwrap(), cache: TextCache::new(), size }
    }
    fn draw(&mut self, state: &mut State) {
        state.draw(&mut self.image, &mut self.cache);
        for (area, act) in &state.base.hits {
            let inside = area.left >= 0 && area.right <= self.size.0 && area.top >= 0 && area.bottom <= self.size.1;
            assert!(inside || matches!(act, Act::Preset(_) | Act::Save | Act::Field(Field::Name)), "{act:?} sticks out: {area:?}");
        }
    }
}
fn place(state: &State, act: Act) -> (i32, i32) {
    let area = state.base.area_of(act).unwrap_or_else(|| panic!("{act:?} cannot be seen"));
    (state.base.scale.to((area.left + area.right) / 2), state.base.scale.to((area.top + area.bottom) / 2))
}
fn click(state: &mut State, screen: &mut Screen, act: Act) {
    screen.draw(state);
    let at = place(state, act);
    state.hover(at.0, at.1);
    state.press(at.0, at.1, false);
    state.release(at.0, at.1);
    screen.draw(state);
}
fn start() -> State {
    let mut state = State::default();
    state.calm = true;
    state.begin(Some("Eingebautes Mikrofon".into()), Settings { on: true, ..Settings::NEW }, Vec::new());
    state
}
fn take(state: &mut State) -> Vec<Job> {
    core::mem::take(&mut state.jobs)
}
/// Something like a sentence: a hum with overtones that comes and goes. Nobody's voice.
fn sentence() -> Vec<i16> {
    (0..150_000).map(|at| {
        let time = f64::from(at) / 48_000.0;
        let loud = (time * 9.0).sin().abs() * (0.4 + 0.6 * (time * 2.3).sin().abs());
        let sum: f64 = (1..60).map(|over| (core::f64::consts::TAU * 125.0 * f64::from(over) * time + f64::from(over * over)).sin() / f64::from(over).powf(1.3)).sum();
        (sum * loud * 5_000.0) as i16
    }).collect()
}

#[test]
fn looks_as_approved() {
    let mut state = start();
    let mut screen = Screen::new(&mut state, (1360, 864), 100);
    screen.draw(&mut state);
    show(&screen.image, "leer");
    state.recorded(sentence());
    state.act(Act::Preset(1));
    state.playing = Some(0.42);
    screen.draw(&mut state);
    show(&screen.image, "einfach");
    state.act(Act::Preset(3));
    click(&mut state, &mut screen, Act::Point(3));
    state.own.push(Own { name: "Podcast".into(), bands: preset(2) });
    state.changed = true;
    state.hint = "Gefunden: dröhnt, wenig Höhen".into();
    screen.draw(&mut state);
    show(&screen.image, "fein");
    state.act(Act::Power);
    screen.draw(&mut state);
    show(&screen.image, "aus");
    let mut none = State::default();
    none.begin(None, Settings::NEW, Vec::new());
    Screen::new(&mut none, (1360, 864), 100).draw(&mut none);
}
/// Everything has room on small screens, and on fine ones as well.
#[test]
fn fits_everywhere() {
    for (size, percent) in [((1000, 640), 100), ((1000, 640), 150), ((1240, 700), 125), ((1900, 1000), 200)] {
        for fine in [false, true] {
            let mut state = start();
            state.recorded(sentence());
            (state.fine, state.changed, state.hint) = (fine, true, crate::state::SENTENCE.into());
            let mut screen = Screen::new(&mut state, size, percent);
            screen.draw(&mut state);
            show(&screen.image, &format!("{}-{percent}-{fine}", size.0));
            // Nothing that can be clicked lies on something else. The points may meet.
            let hits: Vec<_> = state.base.hits.iter().filter(|hit| !matches!(hit.1, Act::Point(_))).cloned().collect();
            for (at, one) in hits.iter().enumerate() {
                for two in &hits[at + 1..] {
                    assert!(one.0.meet(&two.0).is_empty(), "{one:?} {two:?}");
                }
            }
        }
    }
}
#[test]
fn a_preset_is_heard_at_once() {
    let mut state = start();
    let mut screen = Screen::new(&mut state, (1360, 864), 100);
    assert_eq!((state.chosen, state.changed), (Some(0), false));
    click(&mut state, &mut screen, Act::Preset(3));
    assert_eq!((state.set.bands, state.chosen), (preset(3), Some(3)));
    assert_eq!(take(&mut state), [Job::Tune]);
    click(&mut state, &mut screen, Act::Reset);
    assert_eq!((state.set.bands, state.chosen), (preset(0), Some(0)));
    // Nothing else is touched by it.
    assert_eq!(Settings { bands: Settings::NEW.bands, ..state.set }, Settings { on: true, ..Settings::NEW });
}
#[test]
fn the_curve_glides_and_arrives() {
    let mut state = start();
    state.calm = false;
    state.set_time(1_000);
    state.act(Act::Preset(1));
    assert_eq!(state.shown(), preset(0));
    state.set_time(1_100);
    let early = state.shown()[1].gain;
    assert!(early > 20 && early < 50, "{early}");
    assert_eq!(state.next(), 15);
    state.set_time(1_650);
    assert_eq!(state.shown(), preset(1));
}
#[test]
fn points_and_sliders_are_dragged() {
    let mut state = start();
    let mut screen = Screen::new(&mut state, (1360, 864), 100);
    screen.draw(&mut state);
    let from = place(&state, Act::Point(2));
    state.hover(from.0, from.1);
    state.press(from.0, from.1, false);
    // Only pressing does not move it.
    assert!(!state.changed && state.fine && state.point == 2);
    state.hover(from.0 + 100, from.1 - 60);
    state.release(from.0 + 100, from.1 - 60);
    let band = state.set.bands[3];
    assert!(band.hertz > 1_400 && band.hertz < 1_800 && band.gain > 50 && band.gain < 70, "{band:?}");
    assert!(state.changed && take(&mut state) == [Job::Tune]);
    // Far outside it stops at the edge.
    screen.draw(&mut state);
    let from = place(&state, Act::Point(2));
    state.hover(from.0, from.1);
    state.press(from.0, from.1, false);
    state.hover(5_000, -5_000);
    state.release(5_000, -5_000);
    assert_eq!((state.set.bands[3].hertz, state.set.bands[3].gain), (15_500, Band::MOST_GAIN));
    state.act(Act::Simple);
    screen.draw(&mut state);
    let area = state.base.area_of(Act::Slide(0)).unwrap();
    for (x, gain) in [(area.left + 12, -120), ((area.left + area.right) / 2, 0), (area.right - 12, 120), (area.right + 900, 120)] {
        state.hover(area.left + 5, area.top + 16);
        state.press(area.left + 5, area.top + 16, false);
        state.hover(x, area.top + 16);
        state.release(x, area.top + 16);
        assert_eq!(state.set.bands[1].gain, gain);
    }
}
#[test]
fn values_are_written() {
    let mut state = start();
    let mut screen = Screen::new(&mut state, (1360, 864), 100);
    (state.fine, state.point) = (true, 2);
    for (field, text, expected) in [(Field::Hertz, "2,5 kHz", (2_500, 0, 100)), (Field::Gain, "-3,5", (2_500, -35, 100)), (Field::Width, "2", (2_500, -35, 50)), (Field::Gain, "99", (2_500, 120, 50)), (Field::Hertz, "1", (50, 120, 50)),
        (Field::Gain, "abc", (50, 120, 50))] {
        click(&mut state, &mut screen, Act::Field(field));
        state.paste(text);
        assert_eq!(state.entry.as_ref().unwrap().1.text, text);
        state.key(0x0d, false, false);
        let band = state.set.bands[3];
        assert_eq!((band.hertz, band.gain, band.narrow), expected, "{text}");
    }
    // Escape leaves everything as it was.
    click(&mut state, &mut screen, Act::Field(Field::Gain));
    state.paste("1");
    state.key(0x1b, false, false);
    assert_eq!(state.set.bands[3].gain, 120);
    // A shelf has no width.
    state.point = 0;
    screen.draw(&mut state);
    assert!(state.base.area_of(Act::Field(Field::Width)).is_none() && state.value(Field::Width) == "–");
    // Opening a field and leaving it changes nothing.
    let before = state.set;
    for field in [Field::Hertz, Field::Gain] {
        click(&mut state, &mut screen, Act::Field(field));
        state.key(0x0d, false, false);
    }
    assert_eq!(state.set, before);
}
#[test]
fn the_wheel_changes_the_width() {
    let mut state = start();
    let mut screen = Screen::new(&mut state, (1360, 864), 100);
    (state.fine, state.point) = (true, 2);
    screen.draw(&mut state);
    let middle = ((state.graph.left + state.graph.right) / 2, (state.graph.top + state.graph.bottom) / 2);
    state.wheel(120, middle.0, middle.1);
    assert!(state.set.bands[3].narrow > 100);
    (0..40).for_each(|_| state.wheel(-120, middle.0, middle.1));
    assert_eq!(state.set.bands[3].narrow, Band::NARROW[0]);
    (0..60).for_each(|_| state.wheel(120, middle.0, middle.1));
    assert_eq!(state.set.bands[3].narrow, Band::NARROW[1]);
}
#[test]
fn own_presets_are_kept_named_and_removed() {
    let mut state = start();
    let mut screen = Screen::new(&mut state, (1360, 864), 100);
    state.act(Act::Preset(1));
    state.point = 3;
    state.key(0x09, false, false);
    state.focus = Some(Act::Slide(1));
    state.key(0x26, false, false);
    assert!(state.changed);
    take(&mut state);
    click(&mut state, &mut screen, Act::Save);
    assert_eq!((state.own.len(), state.own[0].name.as_str(), state.chosen, state.changed), (1, "Eigener 1", Some(PRESETS.len()), false));
    assert_eq!(take(&mut state), [Job::Keep]);
    "Podcast|1".chars().for_each(|c| state.letter(c));
    screen.draw(&mut state);
    show(&screen.image, "name");
    state.key(0x0d, false, false);
    assert_eq!(take(&mut state), [Job::Keep]);
    assert_eq!(state.own[0].name, "Podcast1");
    // An empty name does not count.
    state.act(Act::Rename(PRESETS.len()));
    state.key(0x08, false, false);
    state.key(0x0d, false, false);
    assert_eq!(state.own[0].name, "Podcast1");
    let bands = state.set.bands;
    state.imported(Own { name: " \n|".into(), bands: preset(2) });
    assert_eq!((state.own[1].name.as_str(), state.chosen, state.set.bands), ("Eigener", Some(PRESETS.len() + 1), preset(2)));
    screen.draw(&mut state);
    let at = place(&state, Act::Preset(PRESETS.len()));
    state.context(at.0, at.1);
    assert!(state.base.menu.is_some());
    screen.draw(&mut state);
    show(&screen.image, "menue");
    state.base.menu = None;
    state.act(Act::Remove(PRESETS.len()));
    assert_eq!((state.own.len(), state.chosen), (1, Some(PRESETS.len())));
    state.act(Act::Remove(PRESETS.len()));
    assert!(state.own.is_empty() && state.chosen.is_none() && state.set.bands == preset(2) && state.set.bands != bands);
    // Those of NyuOS stay.
    state.act(Act::Remove(0));
    assert_eq!(state.name_of(0), "Natürlich");
    // Written down and read again, and nothing else is taken for one.
    let own = Own { name: "Für Gespräche".into(), bands: preset(3) };
    assert_eq!(Own::read(&own.write()), Some(own));
    assert!(["", "Name", "Name|1|2|3", "|||||"].iter().all(|text| Own::read(text).is_none()));
    // What applied before is found again.
    let mut again = State::default();
    again.begin(Some("M".into()), Settings { on: true, bands, ..Settings::NEW }, [Own { name: "A".into(), bands }].to_vec());
    assert_eq!((again.chosen, again.changed), (Some(PRESETS.len()), false));
}
#[test]
fn a_sample_is_recorded_played_and_judged() {
    let mut state = start();
    let mut screen = Screen::new(&mut state, (1360, 864), 100);
    screen.draw(&mut state);
    assert!(state.base.area_of(Act::Play).is_none());
    // Without a sample "Vorschlagen" first asks for one.
    click(&mut state, &mut screen, Act::Suggest);
    assert_eq!((take(&mut state), state.recording), ([Job::Record].to_vec(), Recording::Waits));
    state.recording = Recording::Runs;
    click(&mut state, &mut screen, Act::Record);
    assert_eq!(take(&mut state), [Job::Finish]);
    state.recorded(sentence());
    assert!(state.recording == Recording::No && state.changed && state.chosen.is_none() && !state.hint.is_empty());
    let jobs = take(&mut state);
    assert!(jobs.contains(&Job::Play) && jobs.contains(&Job::Tune), "{jobs:?}");
    // Both versions are equally loud: "Nachher" is turned down where the curve raises.
    state.act(Act::Preset(1));
    let after = state.balance();
    state.act(Act::Before);
    assert!(after < 1.0 && state.balance() == 1.0, "{after}");
    state.hears(&sentence()[30_000..34_096]);
    assert!(state.live.is_some());
    state.playing = Some(0.5);
    take(&mut state);
    click(&mut state, &mut screen, Act::Play);
    assert_eq!(take(&mut state), [Job::Stop]);
    state.stopped();
    assert!(state.live.is_none());
    // From silence there is nothing to propose, and it is said.
    state.recorded([0; 100_000].to_vec());
    assert!(state.sample.is_empty() && state.picture.is_none() && state.hint.contains("nichts zu hören"));
}
#[test]
fn off_and_without_a_microphone_nothing_can_be_set() {
    let mut state = start();
    let mut screen = Screen::new(&mut state, (1360, 864), 100);
    click(&mut state, &mut screen, Act::Power);
    assert_eq!((state.set.on, take(&mut state)), (false, [Job::Tune].to_vec()));
    for act in [Act::Preset(2), Act::Point(1), Act::Slide(1), Act::Reset] {
        click(&mut state, &mut screen, act);
    }
    assert!(state.jobs.is_empty() && state.set.bands == preset(0) && !state.changed);
    click(&mut state, &mut screen, Act::Power);
    assert!(state.set.on);
    let mut none = State::default();
    none.begin(None, Settings::NEW, Vec::new());
    for act in [Act::Power, Act::Record, Act::Suggest, Act::Preset(1)] {
        none.act(act);
    }
    assert!(none.jobs.is_empty());
    none.act(Act::Back);
    assert_eq!(none.jobs, [Job::Back]);
}
#[test]
fn the_keyboard_reaches_everything() {
    let mut state = start();
    state.recorded(sentence());
    let mut screen = Screen::new(&mut state, (1360, 864), 100);
    let mut seen = Vec::new();
    for _ in 0..40 {
        screen.draw(&mut state);
        state.key(0x09, false, false);
        seen.extend(state.focus);
    }
    for act in [Act::Back, Act::Suggest, Act::Power, Act::Preset(5), Act::Point(4), Act::Reset, Act::Play, Act::Before, Act::Record, Act::Field(Field::Gain)] {
        assert!(seen.contains(&act), "{act:?} {seen:?}");
    }
    screen.draw(&mut state);
    show(&screen.image, "tastatur");
    state.finish(false);
    state.focus = Some(Act::Power);
    state.key(0x20, false, false);
    assert!(!state.set.on);
    assert_eq!(state.name_of(0).to_string(), "Natürlich");
}
