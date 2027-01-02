# Kernel: Security

This page explains to developers how the kernel separates programs from each other and from itself. What that means for you as a user is described in [Security and Privacy](Security-and-Privacy.md).

NyuOS is young and has not been audited externally. If you have found a vulnerability, please write to security@nyuos.de and not in public.

## Tokens: who are you?

Every process has a token. It says who the process runs for and what it may do. The code is in `os/kernel/src/security.rs`, the format is the publicly documented one of Windows.

| Part | Meaning |
|---|---|
| User and groups | Who you are and what you belong to |
| Privileges | Individual special rights. They can be given up, but never gained |
| Integrity level | How far the program is trusted |
| Restrictions | Every access must additionally also be allowed by these alone |
| Container | The sandbox, if it runs in one |

## Access control lists

Objects such as files, processes and named events carry a list of who may do what. The kernel walks it in order. If a deny entry comes first, it wins. An empty list lets nobody in. If there is no list at all, everyone may get in, except containers. If the kernel does not know an entry, it rejects the whole list. Otherwise it could miss a deny.

## Integrity levels

| Level | Who has it |
|---|---|
| Low | Programs in a sandbox |
| Medium | Normal programs, also for administrators |
| High | Programs you have given administrator rights |
| System | The system itself |

A program may not modify anything above it, not even for the same user. A process can lower its level but not raise it.

When a program wants administrator rights, the kernel draws the prompt itself, see `os/kernel/src/rights.rs`. While it is visible, no program receives input. Answers only count shortly after it has been drawn, so that nobody allows something blindly. Without an answer, the result is no after a while.

## AppContainer

An AppContainer is the strictest sandbox. The program may only do what the access control list explicitly allows the container, and never more than the user.

- It cannot get out, not even into another container.
- It has its own namespace for object names.
- It may only use the network with the matching capability. It never reaches other programs on the same machine over the network.

NyuOS also uses this for its own parts that read foreign data: the file preview, the malware protection, the program that fetches the key for the time, and the one that asks about revoked certificates.

## Mitigation policies

Programs can forbid things to themselves or their children. On Windows these are called mitigation policies. Browsers use this for their tabs. Policies are only ever added, none can be taken back. The code is in `os/kernel/src/rules.rs`.

| Policy | Effect |
|---|---|
| No new code | Executable memory is only created by loading files |
| Strict handles | A bad handle raises an exception, not just an error code |
| No window calls | The whole window part is blocked |
| Only system libraries | Foreign ones cannot be loaded |
| No low integrity libraries | Whatever a program in a container could have written cannot be loaded |
| No speculative store bypass | The program runs with SSBD if the CPU supports it |
| No children | It may not start processes |

That data is not executable always applies. No policy is needed for that.

## Malware protection

The malware protection has two parts. The kernel decides when to scan and stops programs. A separate service, `virenschutz.exe`, examines the files.

Parsing files from the internet is risky. So the service sits in a container without network. It gets the content but no file names. If another program tampers with it, the kernel no longer trusts it and restarts it.

- The service is asked before code is loaded and after a file is written. The result is valid until the content changes.
- Without a result, nothing foreign starts. As long as the service makes progress, the kernel waits, also for large files. NyuOS's own programs always start.
- Detections are moved to quarantine, encrypted. Programs running from them are terminated. Detections among system files are only reported.
- `os/kernel/src/shield/behavior.rs` watches behavior. If a program encrypts files in bulk or contacts many devices, it is suspended and you are asked. The same applies when an unknown program without a window keeps the CPU busy for a long time.
- You can turn on protected folders. Then only the system and programs you have allowed write there.
- All of this can only be relaxed in the settings and with administrator rights.

Signatures for known malware are still missing. So the malware protection mainly detects behavior.

## Signatures and certificates

The kernel checks signatures on programs itself, see `os/kernel/src/signature.rs` and the crate `os/zert`. Whether an issuer has revoked a certificate has to be asked on the network. `widerruf.exe` does that in a container.

- It gets the path from the certificate to the root certificate from the kernel and only asks for known root certificates. Otherwise a program could use it to send something past the firewall.
- `os/kernel/src/revocation.rs` keeps the answers in RAM. Only a few may ask at the same time.
- Anything unclear is always "unknown", never "good".
- Two lists say whom NyuOS believes: one for connections, the other for programs, packages and timestamps. The second one states for each issuer what it vouches for.
- Programs ask with `NyuCheckRevoked`. It is more convenient with `revoked` in `os/windows/secure`.

The Microsoft Trusted Root Program decides which issuers NyuOS believes for programs. It provides two lists: issuers with their rules (`authroot.stl`) and blocked certificates (`disallowedcert.stl`).

- The first one only counts for programs and timestamps. Encrypted connections still use Mozilla's list. The block list counts everywhere. If it cannot be read, no certificate is valid at all.
- NyuOS ships with a copy and fetches the new one once a day. `aussteller.exe` does that in a container.
- The kernel itself checks that a list really comes from Microsoft and is newer, see `os/kernel/src/authorities.rs` and `os/zert/src/lists.rs`. It never accepts an older one.
- You can turn it off as on Windows: `DisableRootAutoUpdate` = 1 under `HKLM\Software\Policies\Microsoft\SystemCertificates\AuthRoot`.
- Running programs only read new lists after the program restarts, the kernel does so at once.

## Packages

Only the kernel installs packages (MSIX), see `os/kernel/src/packages.rs`. A program can ask for it with `NyuChangePackage`.

- `paketdienst.exe` reads the archive, not the kernel. It has no network access and runs nothing from the package.
- The kernel shows a card with the maker and the rights. After a yes it only installs a package with exactly this signature. Swapping the file in the meantime achieves nothing.
- Only the system writes to `C:\Programme\WindowsApps`, not even an administrator can.
- Signatures from the Microsoft Store count. Their certificates carry a list of allowed purposes of its own (1.3.6.1.4.1.311.21.10). `zert` reads it strictly: a certificate may only do what both lists allow, and a damaged or repeated list makes it invalid.
- Such certificates only name the maker by a number. The card then shows the name from the manifest, and next to it that Microsoft confirms it.
- Names for the console are in `C:\Programme\WindowsApps\Namen`. That folder comes last in `Path`, so a package cannot replace a command of the system.

## Forbidding programs new code

A program can forbid itself to generate code (`ProcessDynamicCodePolicy`). If it allows exceptions, a thread can exempt itself with `ThreadDynamicCodePolicy`, otherwise none can.

There is no service for `.msi`. `msiexec.exe` installs by itself (`os/windows/msi`, the rules are in `os/msi`), with the rights of whoever starts it.

- If those are not enough, it starts itself again through the card for administrator rights. Everything the second process should do is on its command line, and so on the card.
- The checksum of the package is there too. The work is done with a copy in `C:\Windows\Installer`, where only administrators can write. If it does not match the checksum, the installation ends.
- The checksum does not cover archives next to the package. If the package is in a folder others can write to, they can swap these archives.
- A package's windows run without these rights. What someone chooses in them is then spelled out on the card.
- Libraries from the package run in a process of their own, with the same rights as the installation. If a window calls them, they only have the user's rights. NyuOS refuses scripts.
- Paths with `..`, device names and network folders are forbidden as targets. No package replaces or deletes files of NyuOS.
- Without administrator rights you can only install for yourself. The entries for that are in `HKEY_CURRENT_USER`.

## CPU protections

`os/kernel/src/cpu.rs` decides at boot which of these are active. Workarounds for CPU bugs are only added if the CPU needs them, because they cost speed.

| Protection | Against what |
|---|---|
| KASLR | The kernel is at a different place on every boot. An attacker has to find out the address first |
| W^X | Data cannot be executed, code cannot be modified |
| SMEP | The kernel never executes code from a program |
| SMAP | The kernel only accesses program memory where it explicitly wants to |
| UMIP | Programs cannot read the addresses of some kernel tables |
| Separate page tables | Meltdown |
| IBRS, IBPB, STIBP | Spectre, variant 2 |
| `lfence` after checks | Spectre, variant 1 |
| SSBD while a confined program is running | Spectre, variant 4 |
| IBPB and a filled return stack buffer on every entry | Retbleed and SRSO on AMD Zen 1 to 4 |
| `verw` before returning | Leftovers in CPU buffers (MDS) |
| A switch on AMD Zen 2 | Leftovers in wide registers (Zenbleed). Downfall on Intel needs new firmware, the log says so if it is missing |

SMEP, SMAP and UMIP are only there if the CPU supports them. The protection against Retbleed and SRSO ran on a real AMD machine (family 19h) for the first time on 1 January 2027: NyuOS starts with it and reaches the desktop. How well it stops attacks there and how much speed it costs has not been measured yet. The kernel messages at startup say whether it is on. If the CPU lacks newer microcode for it, they say so too, and a BIOS update helps. If two threads on the same core can spy on each other, the kernel leaves the second one off entirely.

## Randomness

`random.rs` generates randomness with ChaCha20. The seed comes from the CPU, the firmware and the timestamp counter. The key changes after every block. Even someone who reads the memory later cannot recompute earlier values.

## What you have to watch out for

- Ask for the token of the caller, never just for its process. A thread can act on behalf of someone else.
- New named objects need an access control list.
- New files that belong only to the kernel must be blocked for programs in `os/kernel/src/fat/tree.rs`.
- The kernel draws prompts to the user. There needs to be a limit on how many there may be. Otherwise someone eventually clicks yes out of annoyance.
