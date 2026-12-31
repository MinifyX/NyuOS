# Security and privacy

This page explains what NyuOS protects for you and where the protection still has gaps. How it works inside is described in [Security in the kernel](Kernel-Security.md).

NyuOS is young and has not been reviewed by anyone outside. Don't rely on it with important data yet.

## Accounts

- Every user has their own folders under `C:\Benutzer`.
- The first account is an administrator and has no password at first. Set one if others can get to the computer.
- Your password is not stored in plain text anywhere. Only a value is stored from which it is very hard to guess.
- From the fifth wrong attempt on you have to wait, longer each time, up to five minutes.
- A PIN is available in addition if your account has a password. Six characters or more are recommended, four also work after a hint. NyuOS does not accept simple ones like 1234 or 123456. It only works on this computer and only after you have signed in once with the password since switching on. So that the last digit unlocks by itself, NyuOS remembers how long the PIN is, and anyone can tell from the ring. The switch "PIN ohne Eingabetaste" (PIN without Enter) turns that off.
- Programs can have small secrets encrypted with your password. If someone else resets your password, these secrets are lost.

Planned: Signing in with finger, face and security key.

## When a program wants more rights

Programs run with normal rights, even for administrators. If one wants more, the desktop goes dark and a card asks you. No program can see this card or click it for you.

The card says which program is asking, what it intends to do and who signed it. With "Niemand hat dieses Programm unterschrieben" (Nobody signed this program) you should look closely. If NyuOS does not know the program, you have to type "Ja" (Yes). If your account is not an administrator, one has to enter their password.

If you don't answer for two minutes, that counts as no. After the third no, the program may not ask again for ten minutes.

## Your browser stays your browser

You choose what opens links in the settings under "Standardprogramme" (Default programs). It can only be changed there. No other program can enter itself, not even with administrator rights.

Some programs open links in a way that is meant to always bring up Edge. NyuOS still opens them in the browser you chose. If a program starts Edge directly, Edge opens.

The same goes for files: once you have chosen a program for `.pdf` or `.html`, it stays that way, even if a newly installed one enters itself for them. You can change it in the settings, in the properties of a file, or with "Öffnen mit" (Open with) and the "Immer" (Always) box ticked. As long as you have not chosen anything, a program may enter itself as a suggestion.

## Firewall

- If a program wants to access the internet for the first time, NyuOS asks you. Only NyuOS's own programs such as `curl` and `ssh` may go out without asking.
- If it wants to accept connections from outside, it asks again separately. Without your yes nobody can reach it.
- Private, public and company networks have their own rules. NyuOS treats an unknown network like a public one.
- A permission applies to exactly this program file. If the file changes, NyuOS asks again.

You find allowed programs and the connection history in the settings under "Netzwerk" (Network). You can delete or turn off the history. You can also disconnect there.

If you want more detail, the Admin Center has rules by port, protocol and address under "Firewall". See [Using NyuOS](Using-NyuOS.md) for how that works.

## Microphone

- If a program wants to listen for the first time, NyuOS asks you. Without your yes it only hears silence.
- Your answer applies to your account and exactly this program file. You can change it in the settings under "Ton" (Sound) and "Mikrofon" (Microphone).
- While a program is listening, there is a microphone next to the clock. The kernel draws it, so no program can hide it.

## Screenshots

- Only the built-in "Bildschirmfoto" can get a picture of the whole screen, and only when you press a key or click in it.
- Windows that protect themselves, such as password managers, are black or missing in it. Nobody can capture the lock screen or the question for administrator rights.
- What you black out is really gone after saving and copying. Pixelated text can sometimes be worked out again, so use "Schwärzen" (Black out) for secrets.

## On the go in someone else's network

- **Unrecognized:** In networks you don't know, your PC uses a random address and doesn't tell its name. That way nobody there recognizes it tomorrow. In private networks the real address always applies, so shares and fixed addresses keep working.
- **A network won't let you in?** Some only allow known devices. Switch to "Immer echt" (Always real) there.
- **Is someone listening?** NyuOS reports signs of it, for example when a second device pretends to be the router. Someone who only listens quietly leaves no traces. If nothing stood out, it says "Niemand hört mit" (Nobody is listening in), with this note below.

You find both in the settings under "Netzwerk" (Network).

## Malware protection

The malware protection works in two ways.

**Checking files:** Programs are checked when they start. With a large file this takes a moment. If the check fails, the program does not start. What belongs to NyuOS always starts. **Something important is still missing here:** NyuOS has no detection lists for real malware yet. It only detects the usual test file.

**Watching behavior:** This already works now. NyuOS stops a program if it suddenly encrypts many of your files, tries to spread to many devices on the network or keeps the processor busy for a long time without a window. You then choose between "Beenden" (End) and "Weiterlaufen lassen" (Let it run).

There are also two things you set up yourself:

- **Protected folders:** Only programs you allow, and those of NyuOS, may change anything in them. Even administrator rights do not help another program there.
- **Exceptions:** Folders or files that are not checked. Only enter what you really know.

Everything is in the settings under "Datenschutz & Sicherheit" (Privacy and security). Files that are found go into quarantine, encrypted, where they cannot do any harm.

## Clipboard

The history with Start + V only lives in memory and is gone after signing out. Entries normally disappear after five minutes. Programs cannot read the history. Only the program whose window is in front gets what was copied last. You can turn off the history in the settings.

## No tracking

NyuOS does not watch you and does not send any usage data. You do not need an online account.

NyuOS only fetches three things from the network on its own:

- **The time.** It asks securely first, so that nobody can change the answer on the way.
- **Lists of revoked certificates**, when a program or a website identifies itself with one. That way a stolen identity gets noticed. Only if there is no list, NyuOS asks the issuer about exactly this certificate.
- **Microsoft's lists of trusted and blocked issuers.** They are signed by Microsoft, and NyuOS checks that. The request says nothing about you.

The calculator fetches exchange rates from the European Central Bank, once a day at most and only when you convert currencies. Your amount stays on the PC.

Programs you start of course talk to their own servers. That is what the firewall is for.

Planned: Crash reports. They stay off until you turn them on.

## Found a security hole?

Please write to [security@nyuos.de](mailto:security@nyuos.de) and not in public. More in [Contributing](Contributing.md).
