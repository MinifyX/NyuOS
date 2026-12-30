/* Virtuelle Adresse, muss zu KERNEL_BASE in boot/src/main.rs passen. Das Startprogramm
   verschiebt den Kernel um einen zufälligen Betrag nach oben. */
ENTRY(_start)
PHDRS
{
    text PT_LOAD FLAGS(5);   /* lesen, ausführen */
    rodata PT_LOAD FLAGS(4); /* nur lesen */
    data PT_LOAD FLAGS(6);   /* lesen, schreiben */
    stack PT_LOAD FLAGS(6);
    dynamic PT_DYNAMIC FLAGS(4);
}
SECTIONS
{
    . = 0xffffffff80000000;
    kernel_start = .;
    /* Nur entry_text und entry_data sind auch sichtbar, während ein Programm läuft
       (Schutz vor Meltdown, siehe memory/space.rs). */
    .entry.text : ALIGN(4096) { entry_text_start = .; *(.entry.text) . = ALIGN(4096); entry_text_end = .; } :text
    /* Das Füllen von Umrissen besteht aus zwei Hälften. Jede passt in eine Seite und beginnt deshalb mit einer. In den Tests rechnet
       QEMU die CPU nach, und dort sind Schleifen über eine Seitengrenze ein Vielfaches langsamer. Sonst hinge es von jeder Änderung davor
       ab, ob die Zeit reicht. */
    .text : ALIGN(4096) { fill_start = .; *(.text.*4Path7fill_by*) fill_end = .; . = ALIGN(4096); cross_start = .; *(.text.*4Path9crossings*) cross_end = .; *(.text .text.*) } :text
    ASSERT(fill_end > fill_start && fill_end - fill_start <= 4096, "Path::fill_by liegt nicht in einer Seite")
    ASSERT(cross_end > cross_start && cross_end - cross_start <= 4096, "Path::crossings liegt nicht in einer Seite")
    .rodata : ALIGN(4096) { *(.rodata .rodata.*) *(.got .got.*) *(.data.rel.ro .data.rel.ro.*) } :rodata
    .rela.dyn : { *(.rela.dyn) } :rodata
    .dynsym : { *(.dynsym) } :rodata
    .dynstr : { *(.dynstr) } :rodata
    .hash : { *(.hash) } :rodata
    .gnu.hash : { *(.gnu.hash) } :rodata
    .dynamic : { *(.dynamic) } :rodata :dynamic
    .entry.data : ALIGN(4096) { entry_data_start = .; *(.entry.data) . = ALIGN(4096); entry_data_end = .; } :data
    .data : ALIGN(4096) { *(.data .data.*) } :data
    .bss : ALIGN(4096) { *(.bss .bss.*) *(COMMON) } :data
    . = ALIGN(4096);
    stack_guard = .;         /* bleibt leer: Überlauf löst sofort einen Fehler aus */
    . += 4096;
    .stack (NOLOAD) : ALIGN(4096) { stack_bottom = .; . += 65536; stack_top = .; } :stack
    /DISCARD/ : { *(.eh_frame*) *(.comment) }
}
