# Design

What NyuOS looks like and how it feels. This page is the short version. All the rules are in [DESIGN.md](https://github.com/MinifyX/NyuOS-Design/blob/main/DESIGN.md) in the repo [NyuOS-Design](https://github.com/MinifyX/NyuOS-Design), in German.

## The design pack

The repo has everything you need to make something that looks like NyuOS. You can also [download it as a ZIP](https://github.com/MinifyX/NyuOS-Design/archive/refs/heads/main.zip).

| Where | What |
| --- | --- |
| `DESIGN.md` | The rules |
| `farben.css` | Colors and sizes as CSS variables |
| `logo/` | Symbol, wordmark, app icon and favicon as SVG and PNG |
| `schriften/` | UwU Sans and UwU Console |
| `zeiger/` | Mouse pointers for Windows and macOS |
| `hintergruende/` | Wallpapers for 16:9, ultrawide and MacBook |
| `bewegung/ring.js` | The logo that reacts to clicks |
| `entwuerfe/` | Current drafts to look at and click through |

Look at everything and try it out: [nyuos.de/en/design](https://nyuos.de/en/design/).

Just want wallpapers, mouse pointers or sounds? They are ready to use under [Downloads](https://nyuos.de/en/downloads/).

## The idea

The system is calm and gray, the programs bring the color. Only small spots are colorful, most of all the logo. The rainbow stands for the variety of systems that come together here, and for Pride.

On images we share, nothing sits behind the logo, the name or `nyuos.de`. Text, cards and footer stay at least 5% of the image width apart.

System programs are named after what they do: "Files", "Settings", "Console".

## Colors

| Name | Value | Used for |
| --- | --- | --- |
| canvas | `#f5f5f7` | Background inside windows |
| surface | `#ffffff` | Title bars, lists, cards |
| ink | `#1b1a1f` | Text |
| muted | `#6b6a72` | Secondary text |
| border | `#d9d9df` | Borders of windows, buttons, menus |
| control | `#86858e` | Borders of everything that takes input |
| accent | `#5f5d66` | Main action and selection, with white text on it |
| danger | `#d92d44` | Errors and deleting, only on white |

- **Rainbow:** `#ff4d8d`, `#ff9a3c`, `#ffd93b`, `#3ddc84`, `#38b6ff` and `#9b5cff`, always in this order. It never carries a meaning on its own.
- **Your own color:** In the settings you can tint everything in one color. This is off by default.
- **Glow:** Color never glows just anywhere. In NyuOS's own programs the soft glow always comes from the icon next to the title and has its color. Cards and lists cover it and stay plain, and without an icon there is no glow.
- **Lock:** Where you may not change something, there is a lock instead of a switch, with a sentence saying why. Nothing looks usable that isn't.
- **Dimmed and dark:** Dimmed turns white into a calm light gray. Dark has dark surfaces and light text, and the filled button turns light. Colored icons keep their color. Dark icons get a thin light edge in the taskbar and the start menu. By time of day everything gets steadily darker over hours, in 200 tiny steps through a violet dusk. Only the text switches once, where dark and light text are equally readable. Switching by hand cross-fades in 420 ms. Every color has its value for each level in `grafik/src/shade.rs`, and a test checks the contrast in all of them.

## Motion

Motion answers something a person did, or shows that the system is waiting.

- Nothing that has a destination moves at a constant speed. It starts fast and arrives gently, with the curve `cubic-bezier(0.16, 1, 0.3, 1)`.
- A check mark is written in 380 ms as if with a pen, first the short stroke, then the long one. It disappears right away.
- A progress bar shows the share of time, not of bytes, and never goes back while copying. One sentence below says how long it will take, as a range when in doubt.
- The rainbow runs through the bar once in 1.1 s, at most every 3 s and only when something really got done.
- A window glides into its place when it snaps. Before that, an area in your own color shows where it will land, and the maximize button offers six ready-made layouts.
- Motion never holds you up. Typing and clicking work right away, even in the middle of it.
- With "Weniger Bewegung" (reduce motion) in the settings it goes away.

## Usable for everyone

- Text has a contrast of at least 4.5:1, borders of inputs at least 3:1.
- Everything also works with the keyboard, and the focus is always visible. Two drops in the user's color or in pink and blue, one above and one below the text cursor, show where you are typing.
- Color never says anything on its own.

The benchmark is WCAG 2.2 AA. NyuOS doesn't meet all of it yet, for example there is no screen reader.

## Language

Short and direct. Buttons are named after what they do.

- Going back always leads to the page you saw before, at the same spot. Even when a button took you to a completely different section. In front of the title you see where it leads.
- A choice tells what it does without an explanation: "Erkennbar" (recognizable) and "Unerkannt" (unrecognized), not "real" and "random".
- Choices next to each other have at most 12 characters each. So they never wrap and always keep their size.
- An error says what is wrong and what you can do about it. The error code is under "Mehr anzeigen" (show more) and can be copied.

## What comes next

The text editor, the calculator, the screenshot tool, the paint program, the music player and Spark are done. You can [try their designs as a page](https://github.com/MinifyX/NyuOS-Design/blob/main/entwuerfe/2026-12-30/neue-apps-ausprobieren.html) (in German): download it and open it in your browser.

## Rights

| What | License |
| --- | --- |
| Code, rules and CSS | GPL-2.0-or-later |
| Pictures, pointers and wallpapers | GPL-2.0-or-later or CC BY-SA 4.0, your choice |
| Fonts | SIL Open Font License 1.1 |

This does not include trademark rights for the NyuOS name and logo. If you release your own version, it needs its own name and its own logo.
