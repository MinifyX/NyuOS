# Windows programs

This page describes how an unmodified `.exe` runs on NyuOS and how you add a missing function.

## The idea

A Windows program normally does not call the kernel directly. It uses libraries such as `kernel32.dll` or `user32.dll`. These are files with functions that many programs share. NyuOS brings its own versions of them, written in Rust. To the program, the functions have the same names and behave the same way.

So no processor is emulated and nothing is translated. The code of the program runs directly.

## From double-click to window

1. **Check:** The kernel has the malware protection look at the file.
2. **Load:** `os/kernel/src/pe.rs` reads the file. PE is the format of `.exe` and `.dll`. The kernel only loads the program itself and `ntdll.dll`. It treats the file as if it were malicious and checks every value.
3. **Find libraries:** `ntdll` loads the rest inside the program's process, see `os/windows/ntdll/src/loader.rs`. This way a broken library can only harm this program.
4. **Link:** `ntdll` fills in the address for every requested function. If one is missing, the program does not start.
5. **Start:** The program runs.

Memory is never writable and executable at the same time. If a program asks for both, every page (a piece of 4 KB) only ever gets one of them, and the kernel switches when needed.

## System calls

With a system call a program asks the kernel for something. Names and parameters are like on Windows NT, for example `NtCreateFile`. The numbers behind them are our own. On Windows they also change between versions, which is why programs go through `ntdll`.

The list is in `os/nt/src/lib.rs` in the macro `syscalls!`. The calls in `ntdll` and the numbers for the kernel are generated from it. More in [System calls](Kernel-System-Calls.md).

## 32 bit

Old programs compute with 32 bits. For them all libraries exist a second time, from the same source code.

- Inside, the functions compute with 64 bits. The macro `#[bridge::export]` from `os/windows/bridge` builds a thin wrapper around them for 32 bit.
- The 32-bit `ntdll` briefly switches to 64 bit for a system call. So the kernel does not need a second list.
- `C:\Windows\System32` appears to these programs as `SysWOW64`, as on Windows.

## Who does what

| Library | Purpose |
|---|---|
| `ntdll` | System calls, loading, heap, locks, exceptions |
| `kernel32` | Files, processes, threads, thin on top of `ntdll` |
| `user32`, `gdi32` | Windows, buttons, menus, drawing |
| `comctl32`, `comdlg32` | Lists, bars, open and save dialogs |
| `shell32`, `shlwapi` | Opening files, icons, folders |
| `advapi32` | Registry, permissions, services |
| `ole32`, `oleaut32` | COM, which programs use to use each other's components |
| `msvcrt`, `msvcp140` | Runtime for C and C++, also for older versions |
| `ws2_32`, `winhttp`, `wininet` | Network |
| `crypt32`, `bcrypt`, `secur32` | Certificates and encryption |
| `vulkan-1` | Finds a Vulkan driver and passes the calls on. Without a driver it reports that there is no device |
| `sysmisc` | Many small libraries in one, the loader maps the names |

`user32` takes care of buttons and text fields itself. The kernel only knows whole windows.

## Windows inside other programs' windows

WebView2 shows a browser page in the middle of a program. The browser runs in processes of its own, only its window hangs in the program (`SetParent`).

- For its owner it stays an outer window with a picture of its own. The kernel places it above the host, keeps it in position and clips it there (`desktop/embed.rs`). `user32/src/embedded.rs` tells the kernel where the room is.
- Only the owner of the host window may do this, and only with windows from a process it started itself or from the same program. That process must not have more rights than the host.
- A hosted window may contain others, up to eight levels deep. Browsers need this for the window of their drawing process.

Without a graphics card, browsers draw their page on the processor and hand the finished picture to DXGI, Direct3D 11 and DirectComposition. `sysmisc/src/surfaces.rs` does exactly that: create pictures, copy them and swap them in a window. Only callers that explicitly do without a graphics card (WARP) and ask for no feature level get this device. Everyone else still hears that there is no graphics card.

If a program brings its own `d3d11.dll`, `d3d12.dll` or `dxgi.dll` in its folder, NyuOS loads that one instead of its own, like Windows. DXVK works this way, for example. It needs a Vulkan driver for that, and NyuOS does not ship one yet. As on Windows, drivers are listed in the registry under `SOFTWARE\Khronos\Vulkan\Drivers`.

## Text services

Browsers connect the keyboard through the text services of Windows (`msctf.dll`, Text Services Framework). They create a document there for each kind of input field and say which one has the focus. NyuOS implements the side that programs use: manager, documents, contexts, compartments and sinks. It behaves like Windows without an input method installed.

Input methods themselves, for example for Japanese, do not exist yet. Anything only they need honestly reports "not implemented".

## Finding a missing function

Put the program into `os/eigene`, start `python run.py` and run it in the console. `ntdll` writes what is missing:

```text
beispiel.exe: SetBeispielW fehlt in kernel32.dll
beispiel.exe: Bibliothek beispiel.dll fehlt
```

For functions the whole list is shown, not just the first one. Instead of a name it may also say "Nummer 17" (Number 17), because some programs call functions by a number.

Some programs ask for a function only later with `GetProcAddress`. There is no message for that. The program gets null back and decides for itself how to continue.

It is faster and needs no manual work with `probe.py`, see [Build and test](Build-and-Test.md).

## Adding a missing function

1. **Read up:** What the function should do is in Microsoft's public documentation. What stays open there, you clarify with a small test program of your own on real Windows. Allowed sources are listed in [Contributing](Contributing.md).
2. **Find the place:** Search `os/windows/<bibliothek>/src` for related functions. Often there is already a helper.
3. **Write:** The function gets `#[bridge::export]` and is then there for 64 and 32 bit.

   ```rust
   #[bridge::export]
   pub unsafe extern "system" fn SetBeispielW(name: *const u16, value: u32) -> i32 {
       if name.is_null() {
           return fail(ERROR_INVALID_PARAMETER);
       }
       // ...
       1
   }
   ```

   `u64` stands for everything that is as wide as a pointer. If a value really has to be 64 bits even on 32 bit, you use `Full` from `os/nt`. The rules are at the top of `os/windows/bridge/src/lib.rs`.
4. **Enter the number:** If the function is known by a fixed number, it goes into `os/windows/numbers.rs`.
5. **Test:** Add a check in `os/windows/pruefung`. This program uses the libraries like a third-party one. Some of its parts also run on real Windows, the expected output next to them in a `.txt` comes from there.

### When something cannot be implemented

Don't pretend it worked. Some programs only need the name in order to start. For `kernel32` such functions are in `os/windows/kernel32/src/missing.rs` and honestly report an error, usually `ERROR_NOT_SUPPORTED`. The program can then take another path on its own.

### When the kernel has to learn something new

Then you need a new system call. Check first whether an existing one is enough. How to do it is described in [Developing the kernel](Kernel-Development.md).
