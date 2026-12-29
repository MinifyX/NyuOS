# Kernel: Memory

Every program believes it has the memory to itself. In reality the kernel hands it out in pieces of 4 KiB, the pages. This page shows how this is built from the bottom up. The code is in `os/kernel/src/memory`.

| Module | Job |
|---|---|
| `frames` | Allocates physical memory |
| `paging` | Page tables: which address points where and what is allowed there |
| `heap` | Small pieces for the kernel itself |
| `space` | The address space of a program |
| `section` | Memory shared by several parties, including files in memory |
| `image` | Large libraries that are only loaded bit by bit |
| `kept` | System libraries that stay in memory |
| `stacks` | Stacks for threads, each with a guard area |
| `tlb` | Tells the other cores that a mapping has changed |
| `user` | The only way to the memory of a program |

## Physical memory: frames

A frame is a page in physical memory. `frames` manages them with a buddy allocator. A large block is split in half until it fits. On free, neighbors merge again. Blocks range from 4 KiB to 2 MiB.

- Every page is zeroed before anyone gets it. So no program sees leftovers of another.
- The bookkeeping is kept apart from the memory. A double free is noticed immediately and the kernel halts.
- A part is reserved for the kernel. So programs cannot take all the memory away from it. For them there is `allocate_user`, which never touches this reserve.

## Page tables and W^X

W^X means: memory is writable or executable, but never both. Whoever injects data then cannot simply run it. This applies in the kernel and in programs.

Some programs compile code at runtime, for example browsers with JavaScript. They often ask for memory that allows everything. They only seem to get it. If the program writes, the kernel removes execute. If it executes something, the kernel removes write. Both at once does not exist on any processor core.

If a program file has sections that want to be both, the same applies there. Packed programs need this.

## How the addresses are divided

The lower half belongs to the program, the upper half to the kernel. The upper half holds, separate from each other:

- the kernel itself, at a different place on every boot
- a mapping of all physical memory, also shifted randomly. It has a gap where the kernel is
- the devices
- the kernel stacks, each with a guard area next to it. If a stack overflows, there is a fault immediately instead of silent damage

On processors with the Meltdown vulnerability, every program has a second page table. Of the kernel, it only contains the small piece that a syscall needs to get in.

## Kernel heap

The heap gives the kernel small and medium pieces. Up to 1 KiB they come from pages with slots of equal size. Larger ones are whole page blocks up to 2 MiB.

Which slots are free is recorded in a bitmap at the start of the page. Free slots contain no pointers. So writing past a slot cannot redirect the allocator. The heap detects double and invalid frees.

## Address space of a program

`space` keeps track of all regions of a program. As in Windows, there are three states:

| State | Meaning |
|---|---|
| free | There is nothing here |
| reserved | The space is taken but does not cost memory yet |
| committed | There is physical memory behind it |

Regions start on multiples of 64 KiB, because Windows programs rely on that. Where they are is random per process. 32-bit programs get addresses that fit into 32 bits.

## Sections: shared memory and files

A section is a piece of memory that several programs can map at the same time. It can start empty or show the content of a file. On Windows you know this as `CreateFileMapping`.

- The pages belong to the section, not to the program. They stay as long as someone uses them.
- Parts of a file are only loaded when someone accesses them.
- When memory gets low, they can be evicted and are later read back from the file.
- Changes reach the file at the latest when the program closes the view.
- Such a view is never executable.

The kernel also loads large libraries only as far as they are needed. It keeps the bundled ones in memory so that programs start faster. When space gets low, it gives them up again.

## Multiple cores

Every processor core caches mappings in its own cache, the TLB. When the kernel removes a page, all cores have to forget it there. Only then may the memory be handed out again. The type `Removed` makes sure that this order is not swapped by accident.

## Access to program memory

Pointers from programs are never trustworthy. The kernel only touches them through `memory::user`. How that works is described in [System calls](Kernel-System-Calls.md).

## If you change something here

Keep the lock order. It is written at the top of each file. For sections, for example, it is: address space first, then section, then file. The other way round, two threads can wait for each other forever.
