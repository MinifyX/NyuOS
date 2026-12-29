# Contributing

## What works right now

- **Ideas and bugs:** Write to [ideas@nyuos.de](mailto:ideas@nyuos.de). For bugs it helps to know what you did, what happened and what the console reported.
- **Security holes:** Write to [security@nyuos.de](mailto:security@nyuos.de), please not in public.
- **Pull requests:** NyuOS and NyuPhotos do not accept any without talking first. NyuKit is never changed directly, it comes from NyuOS. Mini is currently building alone and on the side, with no promise how fast it will go.
- **Take over a part:** Mini is open to that. Write to [nyuos@nyuos.de](mailto:nyuos@nyuos.de).
- **Build something of your own from it:** You may do that already. If you pass on your version, its source code must be open. Don't call it NyuOS and use your own logo.

Almost all of the code comes from the AI Claude. Mini decides what gets built and how it looks.

## Rules for sources

NyuOS behaves like Windows, but it is not a copy of it. To keep this legally clean, there are fixed rules. They also apply to every contribution later on.

**Allowed**

- Public documentation, for example Microsoft's.
- Small test programs of your own that show on real Windows how a function behaves.
- Free code with a suitable license, if origin and license are stated with it.

**Not allowed**

- Leaked source code of Windows. Not even to look something up.
- Taking Windows libraries apart or copying from them.
- Shipping files from Microsoft or Apple.

**The kernel is stricter:** It works without third-party crates. Code that is taken over must be compatible with GPL 2, for example MIT or BSD. Code only under Apache 2.0 or only under GPL 3 is not possible there. Larger parts outside the kernel may come from Wine. They then live in their own folder, with source and version.

## Keys stay out

Passwords and keys do not belong in Git. A guard checks this before every commit and every push. Set it up once per computer, in the main folder of the repo:

```sh
python schutz/schutz.py einrichten
```

| Command | What it does |
|---|---|
| `python schutz/schutz.py alles` | Checks the whole repo |
| `python schutz/probe.py` | Checks whether the guard itself works |

- After that the guard applies to the repos of NyuOS and its apps. Hooks (scripts that Git starts on its own) in `.git/hooks` keep running. If a repo sets its own `core.hooksPath`, the guard does not apply there.
- After pushing, GitHub checks once more with `.github/workflows/schutz.yml`.
- Your own terms that should never be published go into `~/.nyu-schutz/privat.txt`, a file only on your computer.

**The guard raises an alarm?** Take that part out of the commit. Don't bypass it with `--no-verify`. If it is a false alarm, add a narrow exception to `.gitleaks.toml`.

**A key is already pushed?** Revoke it immediately and make a new one. Deleting alone does not help, because someone may already have copied it.

## Changing these pages

The pages are Markdown files in the folder `docs`, in English in `docs/en`. If you change one, please change the other too: if they don't have the same sections, the wiki won't build. [wiki.nyuos.de](https://wiki.nyuos.de/) and the wiki on GitHub are only copies of them. `web/wiki/bauen.py` and `docs/wiki.py` transfer them. What someone changes directly in the wiki on GitHub gets lost.

## License

NyuOS is under `GPL-2.0-or-later`, the text is in `LICENSE`. You may use, change and share it. If you pass on a changed version, its source code must be open too, under the same license.

**The exception:** Programs that run on NyuOS may have any license. This applies as long as they only use interfaces that also exist on Windows or another system. So a normal Windows program is not affected.

The exception does not apply to:

- Changes to NyuOS and code copied from it
- Drivers in the kernel
- Programs that use interfaces only NyuOS has, for example NyuKit

The English text in `LICENSE-AUSNAHME.md` is binding.

Fonts, third-party test programs and Unicode's keyboard data (`os/nt/LICENSE-Unicode.txt`) keep their own licenses. NyuPhotos is under `GPL-3.0-or-later`.
