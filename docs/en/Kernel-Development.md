# Kernel: Development

This is how you work on the kernel: building, testing, finding bugs, and which rules apply. The basics on tools and commands are in [Build and Test](Build-and-Test.md).

## Building

You need Rust, Python 3 and QEMU. You do not build the kernel on its own. `run.py` in the `os` folder compiles it, puts it into the boot loader and starts both:

```sh
python run.py
```

A few settings differ from what you are used to:

- The kernel runs without an operating system underneath. So there is only `core` and `alloc`, no `std`.
- Arithmetic overflows also halt the release kernel. Better a crash than a wrong length.
- `os/kernel/linker.ld` determines what goes where in memory.

| Cargo feature | What it is for |
|---|---|
| `selftest` | Checks and intentional crashes. Only for `run.py --test` |
| `measure` | Timing measurements. Only for `messen.py` |

## Self tests

The kernel tests run in a real virtual machine:

```sh
python run.py --test normal smap zufall
```

`run.py` tells the kernel which test to run and compares the output with the expected texts.

| Kind | Example | How it passes |
|---|---|---|
| Normal run | `programme`, `datentraeger`, `netz` | Everything reports OK |
| Intentional crash | `nullzeiger`, `heapdoppelt`, `smap` | The kernel halts with the right message |
| Old CPU | `altecpu` | All workarounds are on and it still runs |
| Randomness | `zufall` | The kernel survives random syscalls, leaks no memory, and almost every call also succeeds a few times |

These tests fit common changes:

| You change | Test |
|---|---|
| Memory, heap | `normal`, `programme`, `zufall` |
| System calls | `programme`, `zufall`, `altecpu` |
| File system | `datentraeger`, `programme` |
| Scheduler, locks | `kerne` and tests with the suffix `-kerne` |
| Network | `netz`, `netz-82574`, `netz-82576` |
| Rights, sandbox | `programme`, `dienste` |
| Malware protection | `schutz` |

### Adding a test

- **In the module:** Many modules have a function `test()` behind `#[cfg(feature = "selftest")]`. For pure logic this is the best place.
- **Crash:** A new arm in `os/kernel/src/selftest.rs`, plus an entry in `TESTS` in `os/run.py` with the message that must appear.
- **Attack from a program:** `os/programs/src/bin/angriff.rs`.
- **Without the kernel:** If the logic is in its own package like `netz`, a normal Rust test is enough.

## Debugging

If the kernel crashes, "KERNEL-FEHLER" (kernel error) appears on the screen and in the serial output. On a normal start it ends up in your terminal, in tests in `serial.log` in the folder of the test under `build`.

1. **Read the reason.** For a violated assertion, the location in the source code is right there. For a CPU exception you see location, address and registers.
2. **Subtract the base.** The kernel is at a different place every time. So for a CPU exception, "Kernel ab" (kernel base) follows the location. Location minus this number is the offset from the start of the kernel. Add the start address from `linker.ld` and you have the address in the ELF file.
3. **Make it smaller.** With `println!` you write to the serial output. With `probe.py` you replay the same steps again and again.
4. **Pin it down.** Write a test that fails without your fix.

| What you see | Common cause |
|---|---|
| Everything hangs, no message | Two locks in the wrong order, or a `SpinLock` is held too long |
| Page fault right next to a stack | Recursion too deep or large arrays on the stack |
| Heap reports a double free | A raw pointer has two owners |
| Only with multiple cores | Use a test with the suffix `-kerne` |
| Only with 32-bit | Check the conversion in `native_32.rs` |

## Rules for unsafe

With `unsafe` you tell the compiler that you take care of safety yourself. A kernel cannot do without it, but it should stay rare.

- Look for an existing helper first. For program memory that is always `memory::user`.
- Keep the block small and wrap it in a safe function.
- Functions that are `unsafe` themselves have a `# Safety` section. It states what the caller must guarantee.
- Nothing that comes from outside may determine a pointer, a length or an index without being checked.

## Everything from outside is hostile

Programs, files, packets and devices can deliver anything. The same applies everywhere:

- Copy once, then check, then only use the copy.
- Use `checked_add` and similar functions when a number comes from outside.
- Return a status. An `unwrap` or `assert!` is only for bugs in the kernel itself. If a program can trigger it, that is a vulnerability.
- Everything needs an upper limit: lengths, counts, wait times, depth.
- Check with `check_memory` before a program makes the kernel allocate something large.

## Which test cases belong to it

New code needs more than the case that works:

1. empty, one, exactly at the limit, one above it
2. a pointer to nowhere, into the kernel, past the end of a region
3. a bad handle, one of the wrong type, one without the required right
4. the same call from two threads at once
5. the program is terminated in the middle
6. for files, a power failure in the middle

## Small things

- Every file starts with the license line and a short paragraph on what it is for.
- Comments explain why something is the way it is, in German. Names in the code are English.
- If your code holds several locks, write the order at the top of the file.
- New things that only the user interface needs no longer belong in the kernel.

NyuOS does not accept outside pull requests yet. How you can help anyway is described in [Contributing](Contributing.md).
