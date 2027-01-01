# Kernel: Files

NyuOS currently stores files on FAT32. This is an old, simple file system that almost every device can read. FAT32 has no access rights, locks or share modes. The kernel takes care of these in addition. The code is in `os/kernel/src/fat.rs` and `os/kernel/src/fat/`.

| Module | Job |
|---|---|
| `partition` | Finds the drives on a disk |
| `fat` | Reads and writes FAT32 itself |
| `tree` | Open files and folders, access rights, drive letters |
| `name` | Long and short file names |
| `file` | An opened file with its read position |
| `locks` | Locks on parts of a file |
| `watch` | Tells programs what changes in a folder |

## From disk to drive

A disk is usually divided into partitions. `partition` reads both common kinds, GPT and the older MBR. With GPT the table exists twice. If the first one is broken, the kernel takes the second. It skips partitions that overlap or reach past the end.

Only partitions for ordinary data become drives. The boot partition and hidden partitions get no letter. A disk may also consist of a single drive without any partitions. C is always the system drive, further ones get letters from D on.

## FAT32

What is on the disk is treated as untrusted. Every number is checked, and every chain has an upper limit. A broken USB stick must not hang the kernel.

Limits that come from FAT32 itself:

- A file is smaller than 4 GiB.
- Names have at most 255 characters.
- There are no access rights and no links.

### When the power fails

Writes happen in a fixed order. The kernel first creates new things completely and then links them in. It first unlinks old things and then frees them. If the power fails in between, at most some space is lost. While renaming, two names briefly point to the same content. So the kernel first notes in a free sector before the file tables what it is renaming, and takes the old name away the next time the volume is mounted.

This applies to the structure of the file system. What a program has only half written stays half written.

Settings that belong to the kernel are written with `fat::replace`. The new content is created next to the old one and only swapped in at the end. Use it too if you add your own settings.

A test cuts the power after every single sector and checks what is left.

Planned: Btrfs instead of FAT32, plus reading and writing NTFS.

## Open files

For every open file there is exactly one node in the kernel, `Node`, no matter how many programs have it open. Size, share modes, locks and the result of the malware protection are attached to it.

- **Share modes:** Whoever opens a file says what others may do meanwhile. If that does not fit, `SHARING_VIOLATION` is returned, as on Windows.
- **Locks:** A program can lock parts of a file, shared or exclusive. Databases such as SQLite need this. The locks end when the file is closed.
- **Concurrency:** Many may read at the same time, only one may write at a time.

## Access rights

Every file can have an access control list, as on NTFS. Because FAT32 has no room for it, the kernel keeps its own files about this. It writes to two of them in turn. So after a power failure there is always a valid one left. If a file has no entry of its own, the entry of the nearest folder above applies.

| Place | Who may do what |
|---|---|
| `C:\`, `C:\Windows`, `C:\Programme` | Belongs to the system. Users may read and execute, administrators everything |
| `C:\Benutzer\Name` | Belongs to this user. Apart from them, only administrators and the system get in |
| `C:\ProgramData` | Everyone may create something. Only whoever created it can change it, all users may read it |
| Further drives | Every logged-in user may store and change files, programs in a sandbox may not |

Kernel files are off limits for all programs, including administrators. This covers, for example, accounts, firewall rules and events.

If you plug a drive into another system, these rights do not apply there. Nothing is encrypted.

## Network drives

NyuOS reaches folders on other computers over SMB 2.1 to 3.1.1. Programs open them like any other file, as `\\server\share\file` or through a drive letter. The old, insecure SMB 1 does not exist here.

| Part | Located in |
|---|---|
| The protocol, without network and without kernel | `os/smb` |
| Connections, open files and drive letters | `os/kernel/src/shares.rs` |
| Connecting, disconnecting and remembered drives for programs | `os/windows/mpr` |
| The "Netzwerk" page and the "Verbinden" window | `net.rs` and `connect.rs` in `os/windows/dateien/src` |

- **Nobody is signed in automatically.** A path alone is not enough. Only when a program makes the connection with a name and password does anything go out. Otherwise a picture with a path to a stranger's computer could already give the sign-in away.
- **Connections belong to the user.** Other users do not see them, programs in a container cannot reach them.
- **Every answer is signed or encrypted.** If that does not match, the connection ends.
- **A silent server does not hold anything up for long.** The first access waits ten seconds at most. After that, all others fail at once for 15 seconds.
- **Remembered drives** are in the registry under `HKEY_CURRENT_USER\Network`, with the password encrypted. They are back after signing in. The connection is only made on first access, and only in the same network as before.

Starting programs directly from a share, reporting changes there and distributed shares (DFS) do not work yet. The tests are called `freigaben`, `freigaben-still` (the server falls silent mid-use) and `verbinden` (the window, operated by keyboard), their file server is in `os/gegensmb.py`.

## Recycle bin

Every user has their own area in `$Recycle.Bin` on every drive, laid out as on Windows. Programs and libraries put things in there, the kernel only sets the matching rights.

## Registry

The registry is where Windows programs store their settings. In NyuOS it is not a format of its own. A key is a folder, a value is a file in it whose name starts with `=`.

| Part | Located in |
|---|---|
| For everyone, `HKEY_LOCAL_MACHINE` | `C:\Windows\Registry` |
| Per user, `HKEY_CURRENT_USER` | `C:\Benutzer\Name\Registry` |

The kernel translates the names and checks the rights, see `os/kernel/src/registry.rs`. The Windows libraries read and write the values with the rights of the program. There are no registry symbolic links yet.

## If you change something here

- The lock order is written at the top of `tree.rs`.
- With every write, think about what is left if the power fails exactly at that point.
- `os/kernel/src/fat/test.rs` compares the file system with a simple model. Add whatever new things you build there.
