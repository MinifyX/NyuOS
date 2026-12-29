# Kernel: System calls

A program may not open a file or send a packet by itself. It asks the kernel to do it. Such a request is called a syscall. Here you see the whole path and how to add a new call.

## The path of a call

```text
Program             CreateEventW
kernel32            converts to the NT form
ntdll               NtCreateEvent: number into eax, then syscall
---- kernel boundary ----
syscall_entry       switch stack, save registers
dispatch            check number and mitigation policies
Call::run           the actual call
before_return       catch up on terminate or suspend
---- back into the program ----
ntdll               status is in eax
```

1. In `ntdll` every call has a tiny piece of code. It loads a number and executes the `syscall` instruction. The bytes are laid out as on Windows, because the sandbox of Chrome and Firefox compares them.
2. `syscall_entry` in `os/kernel/src/interrupts.rs` switches to the kernel stack and clears the registers. Where the CPU needs it, protection against Spectre and Meltdown is added.
3. `dispatch` in `os/kernel/src/syscall.rs` checks whether the number exists and whether the mitigation policies of the process allow it.
4. `Call::run` is a large `match` with one arm per call.
5. What comes back is always a `Status`. It is a number with the same meaning as on Windows. `Status::SUCCESS` means it worked.

## One description for both sides

Kernel and `ntdll` have to agree. So everything is written down only once, in the package `os/nt`:

| File | Content |
|---|---|
| `os/nt/src/lib.rs` | List of all calls with number (`syscalls!`), status codes, access rights |
| `os/nt/src/calls.rs` | Parameters and types of every call (`calls!`) |
| other files | Structures and constants per area, for example `net.rs` or `window.rs` |

The entry stubs of `ntdll` and the constants in the kernel are generated from these lists automatically.

Names with `Nt` also exist on Windows. Names with `Nyu` are our own. The numbers are always our own. On Windows too they change from version to version and are none of a program's business.

## Never trust pointers

A program can give the kernel any number as a pointer. It can also change the memory behind it while the kernel is still working. So three rules apply, they are also written at the top of `syscall.rs`:

1. Copy parameters exactly once, then check them, then only use the copy.
2. Pointers go through `memory::user` only.
3. Access rights are stored on the handle and are checked again on every call.

`memory::user` checks that the whole range lies inside the program. If the pointer points nowhere, the program gets `ACCESS_VIOLATION` and the kernel keeps running. Only types that implement `Plain` can be copied. They have no padding between their fields, through which old memory content would otherwise leak out.

Never access an address from the program yourself, not even "just for a quick read".

## What a call looks like

The simplest case writes the time to a place in the program:

```rust
NtQuerySystemTime => {
    write(self.argument(1)?, SystemTime::now().0)?;
    DONE
}
```

The question mark aborts with the matching status if something does not work. These are the helpers you need most often:

| Helper | Job |
|---|---|
| `argument(n)`, `arguments()` | Fetch parameters, no matter whether from register or stack |
| `get(…)`, `get_event(…)`, `get_process(…)` | Object for a handle, with access check |
| `give(…)` | Create a new handle and write it to the program |
| `check_memory()` | Before creating things that cost kernel memory |

## 32-bit programs

The kernel only knows 64-bit calls. A 32-bit program loads a 32-bit `ntdll`. It converts short pointers and structures, switches the CPU to 64-bit for a moment and then makes the same call. On Windows this principle is called WOW64.

The conversion is in `os/windows/ntdll/src/native_32.rs`, the mode switch in `os/windows/base/src/narrow.rs`. There is no second entry into the kernel for this. The kernel also does not rely on the conversion and checks everything itself as always.

## Adding a new call

First think about whether it really has to be one. What a program can do on its own belongs in a library.

1. Add it at the bottom of `syscalls!` in `os/nt/src/lib.rs`, with the next free number.
2. Write the parameters into `calls!` in `os/nt/src/calls.rs`.
3. Add the arm to `Call::run` in `os/kernel/src/syscall.rs`.
4. Does it deal with windows? Then it belongs in `is_window_call` in `os/kernel/src/rules.rs`. Otherwise programs without window rights can use it.
5. Does it contain structures with pointers? Then `native_32.rs` needs a conversion.
6. Call it from the matching Windows library.
7. Add test cases in `os/programs/src/bin/angriff.rs`: bad pointers, bad handles, missing rights, lengths that are too large.

The test `zufall` calls new syscalls with random values on its own. It requires that every call also succeeds at least three times. If it never finds suitable values, help it in `angriff.rs`. Exceptions are listed in `os/kernel/src/selftest/programs.rs` and need a good reason.
