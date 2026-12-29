# Kernel: Processes

A process is a running program with its own memory. One or more threads work in it, that is, flows of execution that can run at the same time. This page explains how the kernel starts them, switches between them and connects them.

## Processes

The code is in `os/kernel/src/process.rs`. A process consists of an address space, its handles, a token with its rights, its mitigation policies and often a job.

This happens on start:

1. The malware protection looks at the file.
2. `pe.rs` checks and loads the `.exe`. The content is treated as hostile, every value is checked.
3. The kernel creates the structures that Windows programs expect. Mainly these are PEB and TEB, the descriptions of process and thread.
4. The first thread starts in `ntdll`. It loads all other libraries and then calls the program.

If a program crashes, only that program ends. Before that it gets the chance to handle the fault itself, as on Windows.

## Threads and scheduler

The scheduler decides which thread runs on which processor core. The code is in `os/kernel/src/scheduler.rs`.

- There are 32 priorities. Up to 15 they are normal, from 16 on they are real-time. The highest wins.
- If several are equally important, they take turns every 10 milliseconds.
- All cores share the queues. A free core takes the next thread that may run there.
- If a thread with normal priority is passed over for a long time, it still gets a short turn.
- A thread that waited for an event gets a short priority boost. This makes programs react faster to input.
- The timer does not tick at a fixed rate. It is only set when something is due. This saves power.

A thread is only terminated or suspended at one point: just before it returns from the kernel to the program. So it never holds a kernel lock at that moment.

## Locks in the kernel

| Lock | When to take it |
|---|---|
| `sync::SpinLock` | For very short sections and in interrupts. The core does nothing else meanwhile |
| `scheduler::Mutex` | For everything longer. Whoever has to wait sleeps |

If an unimportant thread holds a `Mutex` that an important one is waiting for, it borrows the priority of the waiter. Otherwise the important one could hang for a very long time.

## Objects and handles

Everything a program gets from the kernel is an object: a file, a thread, an event, a socket. The program only sees a number for it, the handle. The code is in `os/kernel/src/object.rs`.

- Every handle records what you may do with it. This is checked again on every call.
- A duplicate may never do more than the original.
- Handles are only valid in their own process. Children inherit them if both sides say so.
- Most objects disappear with the last handle. A running process of course keeps running.
- Some objects have names so that two programs find the same one. Programs in a sandbox have their own namespace for this.

## Jobs

A job groups processes and sets limits on them. Browsers use this for their sandbox. Children automatically end up in the same job. You only get out if the job allows that for new processes. Jobs can be nested, then the limits of all levels apply.

| Works | Does not work yet |
|---|---|
| Number of processes | CPU time |
| Memory per process and in total | Working set, that is, memory currently in use |
| Priority class, fixed | Processor affinity |
| Access to windows and clipboard | |
| Terminate everything when the job is closed | |

The kernel rejects what does not work yet with an error. It does not pretend that it succeeded.

## Pipes

A pipe is a channel between two programs. What one writes into it, the other reads. Each direction has a buffer of fixed size. If it is full, the writer waits. Named pipes can have many connections at the same time. The code is in `os/kernel/src/pipe.rs`.

Requests can continue in the background, on Windows this is called overlapped. The result arrives in a fixed order: first the data in memory, then the event, then the message to the port. So whoever is woken always finds the result already there.

## Waiting

Threads wait for events, semaphores, mutants (that is what NT calls mutexes), timers or for a process to end. You can also wait for several things at once, either for any one of them or for all. A waiting thread uses no CPU time.

## Time

| Clock | What it is for |
|---|---|
| `time::now()` | Only moves forward, in nanoseconds. For deadlines and measurements |
| `SystemTime` | Date and time in UTC, in Windows format |

Always use `now()` for wait times. The system time can jump when someone sets the clock or it synchronizes with the internet.
