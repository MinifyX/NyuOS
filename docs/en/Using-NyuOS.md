# Using NyuOS

If you know Windows, you will find your way around quickly. This page shows where things are.

## First start

NyuOS shows you six short pages. A good choice is already made everywhere, so you can simply click "Weiter" (Next).

1. **Hello:** keyboard and time zone. If you don't know which keyboard you have, "Erkennen" (Detect) helps. You find your place by typing the name of a city.
2. **Account:** your name, a password if you want one, and a PIN to go with it.
3. **Name of the PC:** this is how you find it on the network. Click a suggestion and just keep typing.
4. **Look:** light, dimmed, dark or by time of day, plus wallpaper and color. You see it right away.
5. **Protection:** virus protection and the list of recently used files.
6. **Done:** everything at a glance once more.

You can change all of it later in the settings. If you turn off the PC halfway through, the setup comes back at the next start.

## Signing in

After booting you see a clock. Press a key or click, and the sign-in appears. If your account has no password, the button is enough.

From the fifth wrong attempt on you have to wait a short time, longer each time after that, at most five minutes. An account is never locked completely.

You set up new accounts, password and picture in the settings under "Konto" (Account).

Instead of the password you can also use a PIN. If it is made of digits, the last one unlocks right away without pressing Enter. A ring fills up with every digit. You can turn off the number at its tip in the settings under "Anmelden" (Sign-in), where you also set the PIN. With it you unlock and confirm requests for administrator rights. After switching on, NyuOS needs the password once, then the PIN works too.

The ring around your picture fills with every digit, and the last one unlocks by itself. The button in the field opens a number pad you can click. If you prefer to confirm with Enter or want the ring to show how many digits you have typed, you change that under "Anmelden".

## Desktop

- **Taskbar or dock:** The bar with your programs is at the bottom. In the settings under "Aussehen" (Appearance) you can turn it into a dock or move it to another edge.
- **Pin to the taskbar:** Right-click a program in the taskbar or the start menu and choose "An die Leiste anheften" (Pin to the taskbar). It then stays there even when it is closed, and a click opens it. Drag to change the order, "Von der Leiste lösen" (Unpin from the taskbar) removes it again. If a program itself wants to be there, NyuOS asks you. If you say no, it may not ask again.
- **Light, dimmed, dark:** Choose it at the top of "Aussehen" (Appearance) in the settings. "Nach Uhrzeit" (by time of day) gets darker slowly and steadily from 4 pm to 10 pm. There are no steps, only the text switches once from dark to light. The line with the dot shows where the day is right now. The morning is just as gentle: it gets lighter from 3 am and is fully light at 7 am. Move "hell" (light) and the whole morning moves along. Drag the four times to where they suit you on the page "Nach Uhrzeit". With "Nach Sonnenstand" (by the sun) they follow the sun: it gets darker around sunset and lighter again around sunrise. The place is the city of your time zone, and it stays on this PC. While you type or use full screen, the text switch waits until you take a break. Browsers and websites follow, other programs stay light. "Fremde Programme dämpfen" (dim other programs) makes them darken along with the evening.
- **Your color:** In the settings under "Aussehen" (Appearance) and "Einfärben" (Tint) choose "Eine Farbe" (One color). It applies to icons, buttons and the programs that come with NyuOS. With "Aus dem Hintergrundbild" (From the wallpaper) NyuOS takes the strongest color of your picture and changes it with the picture. Pick a color yourself and it stays that way.
- **Opening a program:** The icon bounces in the bar until the window is there. If it takes longer or fails, that is shown above it.
- **A program closes by itself:** If a program ends with an error and you did not close it, NyuOS tells you. The notification shows its name and the error number, and a click opens the log.
- **A program wants you:** If a program in the background needs your attention, its icon bounces once. The line below it stays orange until you look at it.
- **Search:** The Start key and Space, or the magnifier in the bar, open it in the middle of the screen. It finds programs, settings and files, and it calculates: `149 € - 19 %` gives you the result right away, Enter copies it. It also converts units, for example `5 km in mi` or `20 °C in °F`. `Rechner beenden` closes all windows of a program, just like the X does. Familiar names work too: "Task Manager" finds the Systemmonitor (system monitor), "Paint" finds Malen (paint) and "Finder" finds Dateien (files). It only searches the internet when you pick that line. A typo is fine: "rehcner" still finds "Rechner" (Calculator) if nothing else matches.
- **Commands in search:** Type what you want, in German: "sperren" (lock), "neustart" (restart), "dunkel" (dark), "wach halten" (stay awake), "ton" (sound), "papierkorb leeren" (empty the recycle bin) or the name of an open window. Anything that turns the PC off or signs you out asks once more in the same line. `>` in front runs a command in the console. "kw" shows the calendar week, "ip" your address in the network, "guid" makes a new one, and `sha256 text`, `md5 text` or `base64 text` convert right away. Enter copies the answer.
- **Start menu:** Here you find pinned, new and recently used programs, and below them all programs by category. To search, just start typing and the menu turns into the search. Delete the text and the menu is back. Right-clicking a program shows "Anheften" (Pin), "Als Administrator öffnen" (Open as administrator) and "In andere Kategorie verschieben" (Move to another category).
- **Control center:** The icon next to the clock. It has network, power, volume, "Nicht stören" (Do not disturb), "Dunkel" (Dark) and the accessibility options, with settings, lock and power off at the bottom. Right-clicking never switches anything, it takes you to the matching settings. With the pen you move tiles, take some out and add others. "Wie ab Werk" (Factory default) puts everything back. In the "Timer" tile you start a timer and pause it without opening the clock. "Durchatmen" (Breathe) can be added with the pen: for one minute a circle grows and shrinks, and you breathe along.
- **Volume:** The slider is in the control center, and the keys on the keyboard work too. The arrow next to it opens the mixer: every program with sound has its own slider there, and clicking its icon mutes it. NyuOS remembers everything per user.
- **Stay awake:** The tile with the cup in the control center, "Wach halten". Clicking the circle keeps the screen on, clicking next to it lets you pick 30 minutes, 2 or 8 hours or until you turn it off. While it is on, the cup is next to the clock. The PC then only locks when you lock it yourself, and after a restart it is off.
- **Channels:** "Kanäle nutzen" (Use channels) in the mixer groups programs into game, chat, music and system, each channel with its own slider. NyuOS presorts known programs. You move a program to another channel by dragging it or with the Enter key on its icon.
- **Sound:** With channels, NyuOS makes everyone in a conversation equally loud and softens sharp S sounds. In games it raises quiet sounds and catches loud bangs. You can turn each of these off in the settings under "Ton" (Sound). Music and system stay unchanged.
- **System sounds:** In the settings under "Ton" (Sound) and "Klänge" (Sounds) you find every event, from the startup sound to a device being plugged in. The round button plays it. You can turn it off, make it quieter or use one of your own. Your changes go into a scheme of your own, and "NyuOS" brings back the defaults.
- **Microphone:** While a program is listening, there is a microphone next to the clock. The control center shows which one it is, and one click there mutes the microphone for everyone. You change which programs may use it in the settings under "Ton" (Sound) and "Mikrofon" (Microphone).
- **Your own sound:** "Eigene Datei …" (Own file) opens "Klang bearbeiten" (Edit sound). Drag a recording in, WAV or FLAC, up to three minutes, or make one right there with "Aufnehmen" (Record). NyuOS finds the sound in it, trims it, removes the noise and makes it as loud as the others. If something is off, drag the handles or the sliders. "Vorher" (Before) plays the original to compare. Your file stays as it is, the finished sound is in `%APPDATA%\NyuOS\Klänge`.
- **"Im Hintergrund" (In the background):** Some programs keep running when their window is closed. Then an arrow appears next to the clock. Clicking it or pressing Start + B shows them by name, and the line at the bottom says what the selected one is doing. A click opens the program, a right-click opens its menu. With the three dots you move a program into the taskbar itself. At the top right you switch between tiles and a list.
- **Notifications:** New ones appear at the top center in the "Pille" (pill). If you turn it off in the settings under "Mitteilungen" (Notifications), they appear as cards at the bottom right. Clicking the clock opens the list with the calendar. There you can right-click to mute a program for one hour or forever.
- **Timers and alarms:** Type "Pizza 12 Minuten" or "wake me at 7" into the search and press Enter. Or open "Uhr" (Clock), which also has a stopwatch and world time. A timer keeps running when the window is closed. The time left is next to the clock in the bar and large on the lock screen, where you can pause it too. You can save the laps of the stopwatch as an Excel table or CSV.
- **Focus:** In "Uhr" you work in rounds of 25, 50 or 90 minutes with breaks in between. While a round is running, "Nicht stören" (Do not disturb) is on, and in the break it is off again. "Ruhiges Bild" (Calm screen) darkens everything except your window. "Ablenkung zu" (No distractions) moves YouTube, Instagram and the like aside during a round. You can tick off up to four tasks there and see how long you worked on the last seven days.
- **Times:** On the page "Zeiten" (Times) in "Uhr" you turn on time tracking. NyuOS then counts which program was in front and which were only open, per day, week and month. Five minutes without input count as a break, a running film keeps counting. Clicking a program assigns it to a project. Under "Was zählt?" (What counts?) you leave programs out or count only certain ones, private browser windows never count. "Weitergeben" (Share) saves everything as an Excel table, CSV, PDF or JSON. The times stay on this PC, and "Alles löschen" (Delete all) removes them completely.
- **Wellbeing:** The program "Wohlbefinden" helps when you get stuck scrolling. Everything is off by default. "Erinnern" (Remind) shows a card when you scroll for ten minutes in a row or your time for a page is up. "Streng" (Strict) brings your other program to the front after ten seconds, pauses a video and puts the window at the edge as a small picture. Nothing is ever closed, and "Ich brauche es kurz" (I need it briefly) gives you two more minutes. For a video NyuOS asks once whether it is for work. Time is counted per page across all browsers, private windows never count.
- **Focus times and breaks:** In "Wohlbefinden" you set times in which "Nicht stören" (Do not disturb) turns on by itself, and which programs may still notify you. Under "Gut zu dir" (Good to you) NyuOS reminds you to rest your eyes, stand up and drink. After "Feierabend" (end of work) it stays quiet and the colors get warmer.
- **Name of the PC:** You change it in the settings under "Über dieses System" (About this system). It applies right away, without a restart. You need administrator rights for it.
- **Wallpaper:** Right-click the desktop, then "Hintergrundbild ändern" (Change wallpaper). When it gets dark, the light ring slowly turns into its night version. For any other picture choose a second one under "Im Dunkeln" (In the dark), and NyuOS fades from one to the other over the evening. Without a second one your picture just gets darker.
- **Wallpaper that follows the sun:** "Brouwersdam, Zeeland" and "L'Escala, Costa Brava" show the same place from morning to night. NyuOS goes by sunrise and sunset where you are and fades slowly from one to the next. Your own work too: put a folder with five pictures into "Wallpaper" in your user folder and name them `morgen` (morning), `tag` (day), `abend` (evening), `daemmerung` (dusk) and `nacht` (night), all as `.jpg` or all as `.png`. The pictures of both places are by [Lorin Vinzenz](https://minifyx.de), which is also shown in Settings under "Hintergrundbild" (wallpaper).
- **Sharing a wallpaper:** In the editor for desktop and lock screen, "Exportieren …" (Export) saves the screen you see as one file ending in `.nyuwall`: picture, effects, everything painted, and the clock for the lock screen. NyuOS removes place and camera from your photo first. "Importieren …" (Import) or a double click brings such a file into the editor, and it only counts once you click "Fertig" (Done). If the picture is not yours, ask before you pass it on.
- **Moving picture:** Under "Pinsel" (Brush) in the editor for desktop and lock screen you paint effects onto the picture. The "Zauberstab" (Magic wand) shows what belongs together as you move over it, such as sky or water, and a click puts the effect there. The "Pinsel" paints freely. With the "Füller" (Pen) you set points: a click makes a corner, dragging makes a curve, Enter ends the line. "Wellen" (Waves) and "Wind" move the picture itself, "Prisma" (Prism) draws rainbow stripes, "Schein" (Glow) shines.

Shut down, restart, lock and sign out are in the start menu. If programs are still open, NyuOS asks first.

Drag a window to the left or right edge and it takes half of the screen. In the corners it takes a quarter, at the top everything and at the bottom a third, depending on whether you let go on the left, in the middle or on the right. An area shows beforehand where it will land. Drag it away again and it has its old size. Esc while dragging cancels, and the window goes back to where it was. You can turn this off under "Bedienungshilfen" (Accessibility).

You also find four mouse helpers there. All of them are off at first, and they do nothing in games or in full screen:
- **Find the pointer ("Zeiger finden"):** Press Ctrl twice and everything except a circle around the pointer goes dark. A click or a key ends it.
- **Bigger when shaken ("Größer beim Schütteln"):** Move the mouse quickly back and forth and the pointer gets big for a moment.
- **Show clicks ("Klicks zeigen"):** Every click sends out a ring, good for presentations.
- **Hide while typing ("Beim Tippen ausblenden"):** The pointer is gone until you move the mouse.

Rest the mouse on the maximize button for a moment and a card with ready-made layouts opens. A click on a field puts the window there. Start + Z opens it for the window in front.

While you hold the Start key, you can grab a window anywhere: dragging with the left button moves it, dragging with the right button resizes it at the nearest corner. Anything that fills the whole screen, such as a game, stays as it is.

A window you minimize flies into its icon in the bar and comes back from there. When you maximize it or snap it to an edge, it glides to its new place. If you prefer it calmer, turn on less motion under "Bedienungshilfen" (accessibility).

## Keyboard shortcuts

"Start" is the Start key. On most keyboards it is the key with the Windows logo, on Apple keyboards it is ⌘.

| Keys | What happens |
|---|---|
| Start | Start menu |
| Start + A | Control center |
| Volume up, down, mute | Volume for everything, also on the lock screen |
| Start + N | Notifications and calendar |
| Start + B | What runs in the background |
| Start + V | Clipboard history |
| Print, Start + Shift + S | Screenshot of an area |
| Start + Print, Alt + Print | Capture the whole screen or the window in front |
| Start + Shift + N | Write down a quick note |
| Start + Shift + C | Copy a color from the screen |
| Start + E | "Dateien" (Files) |
| Start + Space or Start + S | Search |
| Start + R | "Ausführen" (Run) |
| Start + X | Administration, also by right-clicking the start button |
| Start + I | Settings |
| Start + U | Accessibility |
| Start + Shift + Space | Switch keyboard layout |
| Start + L | Lock |
| Start + D | Hide all windows or bring them back |
| Start + M | Minimize all windows to the bar |
| Start + 1 to 9 | Program at that position in the bar |
| Start + Left or Right | Window to half of the screen |
| Start + Up | Maximize window, a half becomes the top quarter |
| Start + Down | Maximized window back to normal, a half becomes the bottom quarter, normal window into the bar |
| Start + Z | Card with ready-made layouts for the window in front |
| Hold Start and drag | Grab a window anywhere, left button moves, right button resizes |
| Start + Ctrl + T | Window stays in front of all others, again releases it |
| Start + Shift + Left or Right | Window to the next screen |
| Alt + Tab | To the previous window |
| Alt + F4 | Close window |
| Ctrl + Shift + Esc | System monitor |

All shortcuts are shown on a picture of your keyboard in the settings under "Tastatur" (Keyboard), "Tastenkürzel" (Keyboard shortcuts). There you can swap them, turn them off and assign a program to free keys. If you hold Ctrl, Alt, Shift or the Start key, you see what is on the keys then. Next to the layers you choose where the shortcuts apply: everywhere, in the console, in "Dateien" (Files), in the system monitor or in the settings.

If you come from the Mac, switch "Tastatur" (Keyboard), "Vorlage" (Preset) to macOS. Then ⌘C copies, ⌘ with Space searches, ⌘Q quits a program and ⌃⌘Q locks. Windows programs receive a normal Ctrl+C for ⌘C. Without an Apple keyboard, ⌘ is on Alt next to the space bar or on the Windows key, as you like. Before switching you see what will change, and your own shortcuts are kept.

## Run

With Start + R you type a program, a folder or an address. Right below you see what will open. Enter opens it, Ctrl + Shift + Enter opens it as administrator.

Many names from Windows work here too: `taskmgr` opens the system monitor, `control` the settings, `ncpa.cpl` the network adapters and `services.msc` the services. It also knows `%appdata%` and similar folders. If you make a typo, it suggests something.

While the field is empty, it shows what you opened last. With Del you remove a line.

If you copied something from the browser, NyuOS warns you first. Real websites never ask you to paste something here. Network folders (`\\server\folder`) open in "Dateien" (Files).

## Command line

The program is called "Konsole" (Console) and has tabs. Drag a tab to move it. Drag it out of the window and it gets a window of its own, and whatever runs in it keeps running. "Dateien" (Files) and the editor can do that too. It understands the usual commands of the Windows command prompt and a few of its own.

Messages from NyuOS itself are not shown there, they go to the log. When a program fails, clicking the notification opens the log in its own tab. It usually also says what was missing.

| Command | What it does |
|---|---|
| `hilfe` | Lists the commands |
| `cd ORDNER`, `dir` | Change and show folders |
| `programme` | Shows what you can start |
| `NAME` | Starts a program or opens a file |
| `aufgaben`, `beenden NUMMER` | Show and end running programs |
| `pakete`, `pakete entfernen NAME` | Show and remove installed packages (MSIX) |
| `net use`, `net view` | Connect folders on a NAS or another PC, see below |
| `rechte DATEI` | Shows who may do what with the file |
| `admin BEFEHL` | Runs something with administrator rights, after asking |
| `zeit`, `speicher` | Time and free memory |
| `sperren`, `abmelden`, `neustart`, `ausschalten` | Like in the start menu |
| `ssh nutzer@example.com` | Control another computer |
| `scp`, `curl` | Transfer and download files |

With `|` you pass the output to the next program, for example `dir | find "txt"`. With `>` it goes into a file, with `>>` to the end of it. `<` reads from a file, `2>` takes only the error messages.

If you mistype a command, the console asks "Meintest du …?" (Did you mean …?). Enter on the empty line takes the suggestion, the Tab key puts it in the line so you can fix it. Commands that delete, overwrite or stop something are only named, you have to type those again yourself.

Keys in the console:

| Keys | What happens |
|---|---|
| Tab | Complete names, backwards with Shift |
| Ctrl + C | Copy if something is selected, otherwise cancel |
| Ctrl + V | Paste |
| Ctrl + Shift + T | New tab |
| Ctrl + Shift + W | Close tab |
| Ctrl + Tab | Next tab |
| Ctrl + mouse wheel | Font size |

You select text with the mouse, a double-click takes the whole word. Esc or a click removes the selection. If you switched to the macOS preset, ⌘C copies, and Ctrl + C always cancels.

## Installing packages

Some programs come as a package, with the ending `.msix`, `.appx`, `.msixbundle` or `.appxbundle`. A double-click is enough. NyuOS checks the package and shows you who made it and what it may do afterwards. It only goes onto the PC once you choose "Installieren".

- NyuOS does not install packages without a valid signature.
- Encrypted packages from the Microsoft Store do not work.
- NyuOS cannot start apps that only want limited rights yet. It says so and does not install them.
- An installed program is in the start menu. Right-click it and choose "Entfernen …" (remove) to get rid of it, NyuOS asks first.
- To remove one, type `pakete entfernen` and its name in the console. `pakete` shows the names.
- If a package brings its own names for the console, you can start its programs there with them, from any folder. If a name is already taken, the package installed first keeps it.

Older programs often come as `.msi`, the package of the Windows Installer. A double-click is enough there too.

- NyuOS shows a card with the name of the package. Only after your yes does it install for everyone. NyuOS cannot check yet who made an `.msi`, so you type the yes.
- If the package brings its own windows, they come first. There you choose things like the folder and what gets installed. Only after that does the card ask.
- If something goes wrong, NyuOS undoes everything, except what the package's own programs did.
- You can repair and remove the program in the console, with `msiexec /f` or `msiexec /x` followed by the file. `msiexec /?` shows more.

## Folders on the network

Folders on a NAS or another PC are in "Dateien" (Files), on the left under "Netzwerk" (Network).

1. Click "Netzwerk", then "Verbinden" (Connect).
2. Enter the name or IP address, plus your user name and password on that device.
3. Tick the shares you need. You can change the drive letter.

- The "Netzwerk" page shows connected drives and the devices you have used before. There you see their shares, sign in and sign out.
- NyuOS does not search the network for devices by itself, so you type the address the first time.
- If a device does not answer, NyuOS stops after a few seconds. You can cancel at any time.
- With "Anmeldung merken" (remember sign-in) your password is stored encrypted in your account.

It also works in the console:

| Command | What it does |
|---|---|
| `net use Z: \\nas\data /user:NAME` | Connects the share "data" as drive Z:. It asks for the password, which stays hidden while you type |
| `net use` | Shows what is connected |
| `net view \\nas` | Shows what the computer shares, once you are signed in there |
| `net use Z: /delete` | Disconnects the drive and forgets it |

- The drive is back after you sign in. With `/persistent:no` it only lasts until then.
- NyuOS stores your password encrypted and only connects in the network where you set up the drive.
- It works with SMB 2.1 to 3.1.1. The transfer is always signed, and from SMB 3 on encrypted if the server supports it.

## Copying and moving

When something takes a bit longer, "Dateien" (Files) shows a strip with a bar and the remaining time at the bottom. On the desktop it is a small card.

- NyuOS first counts how much there is. Then it calculates with the time per file and per byte, because many small files take longer than one large file.
- While the estimate is still uncertain, you see a range such as "Noch 2 bis 5 Minuten" (2 to 5 minutes left).
- When a rainbow runs across the bar, something has really been finished since the last time. When nothing arrives anymore, it says so.
- The icon with the curve opens the history: speed, files per second and when it will be done.

NyuOS remembers how fast each drive was. That stays on your PC, and file names are not included.

## Included programs

- **"Dateien" (Files):** The home page shows drives with free space, recently used items and your favorites. Alt + Home takes you back there. On the left are pinned folders and the recycle bin. It packs ZIP and 7z, also unpacks RAR, TAR, GZ, BZ2, XZ, ZST, CAB and ISO, asks for the password if there is one, and undoes the last step. If NyuOS should not remember any files, turn off "Zuletzt benutzt" (recently used) with a right-click on the home page, or in the settings under "Datenschutz & Sicherheit". Press Space to see a file up close without opening a program, the arrow keys take you to the next one. Alt + P shows the preview to the right of the list. It works with images, PDF, text, Markdown, Word, Excel, PowerPoint, OpenDocument and CSV. The preview never changes the file, and macros do not run. Of long PDF files it shows the first pages. Videos are still missing.
- **Tags:** A file sits in one folder but can have as many tags as you like. You add them in "Dateien" (Files) with a right-click, with Ctrl + G, or by dragging the file onto a tag on the left. Clicking a tag shows everything that has it, no matter in which folder. In the search box and in the big search you can type `#rechnung router`, and `-#archiv` leaves something out. Renaming, moving and copying in "Dateien" keeps the tags. If another program moves the file, they are lost. If you do not need them, hide them on the left through the menu with the three dots.
- **Your own templates under "Neu" (New):** Right-click an empty spot in "Dateien" (Files), then "Neu". Next to a folder and a text file you find your own templates there: files, whole folders and shortcuts. "Vorlagen verwalten …" (Manage templates) opens the settings, where you add, sort and rename them and choose where they are stored. Names can contain placeholders: "Rechnung {Datum}" becomes "Rechnung 2026-12-31". There are placeholders for date, time, folder and user. You can change the new name right away.
- **"Fotos" (Photos):** Shows your pictures by time and in albums. When you edit, the original stays as it is. Buttons and selections use your accent color, just like in "Uhr", "Wohlbefinden" and "Klang bearbeiten".
- **"Editor":** Opens text and Markdown, each file in its own tab. You can move tabs and drag them out into a window of their own, unsaved text included. What you have not saved is back after closing. When searching, you build patterns from blocks such as "Zahl" (number) or "Datum" (date), and before replacing you see every place before and after. For Markdown there is a preview next to the text. "notepad" opens it too.
- **"Rechner" (Calculator):** A click on the name at the top switches between standard, scientific, programmer, graph, conversion, dates and salary, and so do Alt+1 to Alt+7. Ctrl+H shows the history, a click there brings a number back. You can paste whole calculations, and the small window stays in front of all others. "Datum" (Dates) counts what lies between two days, from 9999 BC to 9999 AD and with a time of day if you like, for example "15.3.44 v. Chr." or "30.12.2026 14:30". It can show years, months, weeks, days, hours, minutes or seconds. Up to 4 October 1582 the Julian calendar applies, and daylight saving time is not counted. "Gehalt" (Salary) works out roughly what is left of a gross salary in Germany. "calc" opens it too.
- **"Bildschirmfoto" (Screenshot):** Print or Start+Shift+S freezes the screen, then you drag an area or pick a window, a screen or everything at the top. Start+Print takes the whole screen right away, Alt+Print the window in front. With the Mac template it is ⇧⌘3 to 5. The picture is then in the clipboard and under "Bilder\Screenshots". A click on the card at the bottom right opens it for editing: arrow, frame, marker, pen, text, numbers, ruler, pick a color, black out, pixelate, blur and crop. Copying and saving burn everything into the picture, so blacked-out parts are really gone. "Anheften" (Pin) keeps a picture floating in front of all windows.
- **Color picker:** Start+Shift+C freezes the screen and shows a magnifier with the color code at the pointer. A click copies it, the arrow keys move pixel by pixel, with Shift ten at once. At the top you choose HEX, RGB or HSL and can take one of the last eight colors again.
- **Image size:** Right-click one or more images in "Dateien" (Files), then "Größe ändern …" (Resize). "Klein", "Mittel" and "Groß" (small, medium, large) are ready to use, "Eigene" (custom) takes pixels, percent or centimeters and can fit, fill or stretch. Below you see the new dimensions and how big the file will be. "Vergrößern" (enlarge) makes images two, three or four times as large and shows before and after with a slider: "Scharf" (sharp) for photos and graphics, "Pixelbild" (pixel art) for old games. By default you get a copy next to the original. If you turn that off, the original ends up in the recycle bin. It reads JPEG, PNG, WebP, TIFF, BMP and GIF and writes JPEG or PNG. From animated GIFs it only takes the first frame.
- **"Malen" (Paint):** The tools are on the left, colors and thickness at the top. A second click on "Pinsel" (Brush) shows nine brushes and your own: the plus makes a new one from the selected brush, then you set opacity, grain and smoothing. The three signs at the top right are symmetry, filters and layers, a click on the large color opens the color wheel. Hold still for a moment at the end of a shape and it becomes clean. Under "Bild" (Picture) you can flip, rotate, crop, change the size and pin another picture as a reference. Ctrl and the mouse wheel zoom, very close you see a grid. Keys: S pen, B brush, E eraser, G fill, I pick a color, T text, V move layer, C crop, plus and minus for the thickness. Layers are only kept in an ORA file
- **"Player":** Plays MP3, FLAC, WAV, Ogg and Opus. The library on the left shows everything in your "Musik" (Music) folder by title, album and artist, and the small menu at the top left adds more folders. At the bottom right are sound profile, picture for the music, lyrics, playback and queue, each opens as a column on the right. Eight pictures move to the music, with the cover, a picture of your own or the NyuOS sign in the middle. "Sanft" (Gentle) is on by default and prevents flashing. Under "Ablauf" (Playback) you set speed, repeat and a sleep timer. Keys: space pauses, arrows seek and change the volume, N and P change the song, V the picture, Q shows the queue, B sets a bookmark, F is full screen. Videos will come later.
- **Spark:** A free board for everything that comes to mind. A double-click puts down a note, and at the bottom in the middle there are also tasks, a pen, pictures, files and colored areas. You can drag files in and paste pictures. The dot at the right of a note draws a line to another one, and if you drag it to an empty spot, a new note appears there. The mouse wheel zooms, dragging moves the board, a click on the percentage shows everything. After a task, "@morgen" (tomorrow), "@freitag" (Friday) or "@24.12." says when it is due. "Heute" (Today) collects them from all boards. If you do not know where to start, spin the wheel of fortune there. Start+Shift+N opens a small field from anywhere: write, press Enter, done. It then waits in the inbox until you put it on a board. Keys: V select, N note, T tasks, P pen, B picture or file, R area, Delete removes, Ctrl+Z undoes, Ctrl+F searches all boards. Voice notes, widgets and an AI will come later.
- **"Automationen" (Automations):** Here you build workflows that run on their own. Start with one of the three templates, "Downloads sortieren" (Sort downloads), "USB-Stick sichern" (Back up USB stick) or "Webseite beobachten" (Watch a website), or with "Neu" (New). On the left is the trigger: a time, signing in, a new file, a drive you plug in, a program or a quiet moment. The plus at a block adds the next step, for example moving, copying or renaming files, opening something, running a command, fetching a website, showing a notification or putting a note into "Ideen". "Wenn … sonst" (If … else) splits the way, "Für jede Datei" (For each file) goes through a whole folder. A click puts values from earlier steps into a text. "Probelauf" (Test run) is on at first: you see what would happen and nothing changes. After a run, a click on a line shows what went through it. When you switch an automation on, it says what it wants to be allowed to do, and it only runs once you say yes. If you change it so that it may do more, it asks again. After that it also runs when the window is closed. "Verlauf" (History) shows every run, and from there you start whatever failed once more. If one keeps triggering itself, it stops and tells you. It does not catch up on files that arrive while the PC is off. Keyboard shortcuts, mail, Home Assistant and an AI will come later.
- **System monitor:** Running apps, processes, services, network, autostart and a history. Here you end programs or pause them.
- **"Speicherplatz" (Disk usage):** Shows what takes up space on the drive, by folder, by type and by size. "Aufräumen" (Clean up) deletes old temporary files and the old recycle bin, and if you want also the browser caches and old setups. **This deletes permanently**, so check the selection first.
- **Admin center:** Overview, services, task scheduler, automations, events, device manager, users, firewall, variables, hosts file and registry. You may look at everything, changes ask first.
- **Task scheduler in the admin center:** Starts programs on its own, "taskschd.msc" opens it too. "Neue Aufgabe" (New task) only asks for the program, you set the rest on the right: every day, on certain weekdays, once a month, just once, at sign-in or when nothing is going on. Under "Nur, wenn" (Only if) a task waits for power, for a network or until you haven't touched the PC for ten minutes. "Jetzt starten" (Start now) runs it right away, "Letzte Läufe" (Recent runs) shows how it went. Tasks set up by programs are in the list as well. If a row has a lock, it belongs to the whole PC or to someone else and you need administrator rights. "…" saves a task as a file, "Einlesen …" (Import) brings it back in, tasks from Windows too. If a task belongs to an automation, "In Automationen öffnen" (Open in Automations) takes you there. In the console all of this works with `schtasks`.
- **Automations in the admin center:** All of them on this PC at a glance, with account, last run and result. On the right you see what went wrong and what they may do. You switch them on and off here and build them in the program "Automationen" (Automations). "Als Administrator öffnen" (Open as administrator) shows the ones of other accounts. Only the owner can allow what an automation may do.
- **Environment variables in the admin center:** "Variablen" (Variables) lists your own and the ones for the whole PC, which only an administrator can change. The search path `Path` is a list: add, remove or move folders, and if one is missing it says so. "Rückgängig" (Undo) takes back the last change. Programs opened from the start menu get them right away, programs that are already open need a restart. Programs with administrator rights only get the ones for the whole PC. In the console, use `setx NAME VALUE`, and add `/m` for the whole PC.
- **Hosts file in the admin center:** Which name leads to which address, as a list with a note and a switch. A wrong address or a duplicate name shows up while you type. Comments and the order of the file stay, the previous version is kept next to it as `hosts.sicher`. Only an administrator can change it, and it applies right away.
- **Registry in the admin center:** Double-clicking a `.reg` file first shows what it would change: the text on the left, every entry with its old and new value on the right. Deletions are red, and autostart, services and security get a note. Untick what you do not want. Before anything is written, NyuOS saves the previous state, and "Rückgängig" (Undo) restores it. The backups stay on this page for later. Entries for the whole PC can only be changed by an administrator. In the console there are `reg import` and `reg export`, and installers can use `regedit /s` to write silently, with no more rights than they already have.
- **Firewall in the admin center:** Your own rules for programs, ports and addresses, "wf.msc" opens them too. "Neue Regel" (New rule) has ready-made templates. A new rule starts switched off: set it up in peace, then turn it on. A sentence at the top always says what it does. It can also apply for just an hour or until the next restart. Blocking always wins over allowing. "Blockiert" (Blocked) shows live what isn't getting through, the plus turns it into a rule. "Prüfen" (Check) works out whether a request would get through and which rule decides. With "Sichern …" (Save) you put your rules in a file or read them back in, those start switched off.
- **Settings:** Appearance, display, sound, keyboard, account, storage, network, date and time, power, accessibility, default programs, privacy and security.

**Where am I typing?** Two small drops in your accent color, or in pink and blue if you haven't picked one, point at the text cursor from above and below, in the apps that come with NyuOS and in Firefox. If they bother you, turn them off under "Bedienungshilfen" (accessibility), "Schreibstelle zeigen" (show where you type).
- **Choosing a program:** For a default program, an AI agent or an allowed program you pick from a list with names and icons. If it is missing there, use "Datei auswählen …" (Choose file) at the bottom.

Under "Netzwerk" (Network), "Adapter" (Adapters) you can enter your own IPv4 address if needed. If the gateway does not answer, the old values apply again after 15 seconds.

The device manager (`devmgmt.msc`) shows at the top what has no driver or is turned off. You can turn off the network card, USB keyboard and USB mouse there, but not the only keyboard.

A new resolution is first applied on a trial basis. If you don't confirm it within 15 seconds, the old one comes back.

## When space runs low

If a drive has little free space, NyuOS tells you: first with "Wird knapp" (Running low), later with "Fast voll" (Almost full). You turn off the message per drive, directly in the notification or in the settings under "Speicher" (Storage).

If you want, NyuOS cleans up on its own, every week or when space runs low. This is off by default. It never touches your own files, setups or open files on its own.
