// SPDX-License-Identifier: GPL-2.0-or-later
//! Systemaufrufe mit den Namen, Parametern und Ergebnissen von NT.
//!
//! Regeln für jeden Aufruf: Parameter genau einmal kopieren, dann prüfen, dann nur die
//! Kopie benutzen. Zeiger gehen ausschließlich über `memory::user`. Rechte stehen am
//! Handle und werden bei jedem Aufruf neu geprüft.
#![allow(non_upper_case_globals)] // Namen der Aufrufe wie bei NT
use crate::{hearing, registers, accounts, alarm, adapter, agents, atoms, revocation, rules, clipboard, clock, console, cpu, devices, delivery::{self, Delivery}, desktop, events, fat, firewall, history, shield, interrupts::Frame, layouts, input, inspect, job::{self, Job}, memory::{frames, tlb, paging::Rights, section::Section, space::{Look, Reach, Space, State, GRANULARITY},
    user::{self, read, write, Fetch}, PAGE}, network::{self, requests::Order}, packages, object::{self, Completion, Mutant, Object, Slot}, pe, registry, pipe, pseudo::Pseudo, process::{self, check_memory,
    Plan, Process, Thread}, random, rights, scheduler::{self, Event, FOREVER, REALTIME}, security::{self, Sid, Token}, services, shares, sound, station::{self, Chosen, Desk}, time::{self, SystemTime}, timer::Timer};
use alloc::{string::String, sync::Arc, vec, vec::Vec};
use grafik::Rect;
use core::{fmt::Write, sync::atomic::Ordering::Relaxed};
use nt::{access::*, afd::*, agent::*, hearing::{HEAR_LIST, HEAR_SOUND}, job::*, net::*, notify::*, number::*, pipe::*, shield::*, sound::*, system::*, *};

mod share;

/// Längster Pfad in Zeichen
const MAX_PATH: usize = 1024;
/// Puffer, wenn sich nicht direkt zwischen Datei und Programm kopieren lässt
const PIECE: usize = 64 * 1024;
fn piece() -> Result<Vec<u8>, Status> {
    let mut piece = Vec::new();
    piece.try_reserve_exact(PIECE).map_err(|_| Status::NO_MEMORY)?;
    Ok(piece)
}
/// Größte Umgebung eines Programms in Bytes
const MAX_ENVIRONMENT: u64 = 512 * 1024;
/// Als Stelle beim Lesen: dort weiter, wo es zuletzt aufgehört hat.
const CURRENT_POSITION: i64 = -2;
/// Als Stelle beim Schreiben: am Ende anhängen.
const END_POSITION: i64 = -1;

type Outcome = Result<Status, Status>;
const DONE: Outcome = Ok(Status::SUCCESS);

struct Call<'a> {
    frame: &'a Frame,
    thread: Arc<Thread>,
}

/// Erfolgreiche und abgelehnte Aufrufe, damit die Tests sehen, ob sie wirklich etwas tun.
#[cfg(feature = "selftest")]
pub static COUNT: [[core::sync::atomic::AtomicU64; 2]; SYSCALLS as usize + 1] =
    [const { [const { core::sync::atomic::AtomicU64::new(0) }; 2] }; SYSCALLS as usize + 1];

pub fn dispatch(frame: &mut Frame) {
    unsafe { core::arch::asm!("sti", options(nostack)) };
    let number = frame.rax as u32;
    let status = if number < SYSCALLS {
        cpu::barrier();
        let call = Call { frame, thread: process::current() };
        let status = match call.thread.process.rules.allows(number) {
            true => call.run(number).unwrap_or_else(|error| error),
            false => Status::INVALID_SYSTEM_SERVICE,
        };
        if status == Status::INVALID_HANDLE && call.thread.process.rules.has(rules::HANDLES) && call.names_nothing(number) {
            drop(call);
            frame.rax = status.0.into();
            // Kein `syscall` mehr: Der Weg zurück muss alle Register setzen. Die Ausnahme zeigt hinter den Aufruf.
            frame.vector = 0;
            if !process::report(status, frame, 0, Status::SUCCESS) {
                process::end_with(status, frame.rip, None);
            }
            return;
        }
        status
    } else {
        Status::INVALID_SYSTEM_SERVICE
    };
    #[cfg(feature = "selftest")]
    {
        let failed = status.0 >= 0x8000_0000 || status == Status::TIMEOUT;
        COUNT[number.min(SYSCALLS) as usize][usize::from(failed)].fetch_add(1, Relaxed);
    }
    frame.rax = status.0.into();
}

/// So groß ist TOKEN_PRIVILEGES mindestens, auch wenn nichts darin steht.
const SMALLEST_PRIVILEGES: u32 = 16;

impl Call<'_> {
    /// Parameter 1 bis 4 stehen in Registern, der Rest auf dem Stapel des Programms.
    fn argument(&self, index: u64) -> Result<u64, Status> {
        match index {
            1 => Ok(self.frame.r10),
            2 => Ok(self.frame.rdx),
            3 => Ok(self.frame.r8),
            4 => Ok(self.frame.r9),
            _ => read(self.frame.rsp.wrapping_add(8 * index)),
        }
    }
    fn arguments<const N: usize>(&self) -> Result<[u64; N], Status> {
        let mut values = [0; N];
        for (i, value) in values.iter_mut().enumerate() {
            *value = self.argument(i as u64 + 1)?;
        }
        Ok(values)
    }

    fn process(&self) -> &Arc<Process> {
        &self.thread.process
    }

    /// Objekt hinter einem Handle und was damit erlaubt ist.
    fn object(&self, handle: u64) -> Result<(Object, u32), Status> {
        match handle {
            CURRENT_PROCESS => Ok((Object::Process(self.process().clone()), PROCESS_ALL)),
            CURRENT_THREAD => Ok((Object::Thread(self.thread.clone()), THREAD_ALL)),
            _ => self.process().handles.lock().get(handle),
        }
    }

    fn get<T>(&self, handle: u64, access: u32, pick: impl Fn(Object) -> Option<T>) -> Result<T, Status> {
        self.get_granted(handle, access, pick).map(|(object, _)| object)
    }
    /// Dazu die Rechte des Handles. Beides zusammen: Beim zweiten Nachsehen stünde unter der Nummer vielleicht schon etwas anderes.
    fn get_granted<T>(&self, handle: u64, access: u32, pick: impl Fn(Object) -> Option<T>) -> Result<(T, u32), Status> {
        let (object, granted) = self.object(handle)?;
        let object = pick(object).ok_or(Status::OBJECT_TYPE_MISMATCH)?;
        if access & !granted != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        Ok((object, granted))
    }
    fn get_process(&self, handle: u64, access: u32) -> Result<Arc<Process>, Status> {
        self.get_process_granted(handle, access).map(|(process, _)| process)
    }
    fn get_process_granted(&self, handle: u64, access: u32) -> Result<(Arc<Process>, u32), Status> {
        self.get_granted(handle, access, |o| if let Object::Process(p) = o { Some(p) } else { None })
    }
    fn get_thread(&self, handle: u64, access: u32) -> Result<Arc<Thread>, Status> {
        self.get(handle, access, |o| if let Object::Thread(t) = o { Some(t) } else { None })
    }
    /// Register gibt es nur von Threads im selben Prozess. Fremde umzuleiten braucht bei uns niemand.
    fn get_own_thread(&self, handle: u64, access: u32) -> Result<Arc<Thread>, Status> {
        self.get_thread(handle, access).and_then(|thread| if Arc::ptr_eq(&thread.process, self.process()) { Ok(thread) } else { Err(Status::ACCESS_DENIED) })
    }
    fn get_sound(&self, handle: u64, access: u32) -> Result<Arc<sound::Stream>, Status> {
        self.get(handle, access, |o| if let Object::Sound(stream) = o { Some(stream) } else { None })
    }
    fn get_ear(&self, handle: u64) -> Result<Arc<sound::ear::Ear>, Status> {
        self.get(handle, FILE_READ_DATA, |o| if let Object::Ear(ear) = o { Some(ear) } else { None })
    }
    fn get_pseudo(&self, handle: u64) -> Result<Arc<Pseudo>, Status> {
        self.get(handle, 0, |o| if let Object::Pseudo(pseudo) = o { Some(pseudo) } else { None })
    }
    fn get_event(&self, handle: u64, access: u32) -> Result<Arc<Event>, Status> {
        self.get(handle, access, |o| if let Object::Event(e) = o { Some(e) } else { None })
    }

    /// Legt ein Handle an und schreibt es nach `target`. Klappt das Schreiben nicht,
    /// bleibt auch kein Handle übrig.
    fn give(&self, process: &Process, target: u64, object: Object, access: u32) -> Outcome {
        self.give_as(process, target, object, access, false)
    }
    /// `inherit`: Gestartete Programme können es übernehmen.
    fn give_as(&self, process: &Process, target: u64, object: Object, access: u32, inherit: bool) -> Outcome {
        let handle = process.handles.lock().insert(object, access, inherit)?;
        if let Err(status) = write(target, handle) {
            let object = process.handles.lock().remove(handle);
            drop(object);
            return Err(status);
        }
        DONE
    }

    /// Stand vorn in diesem Aufruf ein Handle, das es nicht gibt? Nichts und „ich selbst“ zählen nicht.
    fn names_nothing(&self, number: u32) -> bool {
        // Hier steht vorn die Nummer eines Fensters. Nach einem fremden, das es nicht mehr gibt, darf jeder fragen.
        if matches!(number, NtUserDestroyWindow..=NtUserSetCapture | NyuSetWindowIcon | NyuSetWindowOpacity | NyuDragWindow | NyuBackdrop
            | NyuSetCarried | NyuCaret | NyuMarkWindow | NyuSendData | NyuAskWindow | NyuQueryWindowOwner | NyuEmbedWindow | NyuQueryEmbedded | NyuGiveKeys) {
            return false;
        }
        let Ok([first, second]) = self.arguments::<2>() else { return false };
        let is_wrong = |handle: u64| handle != 0 && handle < -6i64 as u64
            && self.process().handles.lock().get(handle).is_err();
        is_wrong(first) || number == NtDuplicateObject && is_wrong(second)
    }

    fn run(&self, number: u32) -> Outcome {
        match number {
            NtClose => self.close(),
            NtTerminateProcess => {
                let [handle, status] = self.arguments()?;
                if handle == 0 {
                    self.thread.terminate_others(Status(status as u32));
                    return DONE;
                }
                self.get_process(handle, PROCESS_TERMINATE)?.terminate(Status(status as u32));
                DONE
            }
            NtTerminateThread => {
                let [handle, status] = self.arguments()?;
                self.get_thread(handle, THREAD_TERMINATE)?.terminate(Status(status as u32));
                DONE
            }
            NtCreateThreadEx => self.create_thread(),
            NtWriteFile => self.write_file(),
            NtAllocateVirtualMemory => self.allocate(),
            NtAllocateVirtualMemoryEx => {
                let [handle, base, size, kind, protection, wishes, count] = self.arguments()?;
                let reach = read_reach(wishes, count as u32, true)?;
                self.allocate_in(handle, base, size, kind as u32, protection as u32, reach)
            }
            NtFreeVirtualMemory => self.free(),
            NtProtectVirtualMemory => self.protect(),
            NtCreateEvent => self.create_event(),
            NtSetEvent | NtResetEvent => {
                let [handle, previous] = self.arguments()?;
                let event = self.get_event(handle, EVENT_MODIFY_STATE)?;
                let old = if number == NtSetEvent { event.signal() } else { event.reset() };
                if previous != 0 {
                    write(previous, u32::from(old))?;
                }
                DONE
            }
            NtWaitForSingleObject => {
                let [handle, _alertable, timeout] = self.arguments()?;
                let deadline = if timeout == 0 { FOREVER } else { deadline(read(timeout)?) };
                let object = self.get(handle, SYNCHRONIZE, Some)?;
                if let Some(mutant) = self.held(&object) {
                    return mutant.again().map(|()| Status::SUCCESS);
                }
                let event = object.event().ok_or(Status::OBJECT_TYPE_MISMATCH)?;
                if let Object::Mutant(_) = &object {
                    Mutant::prepare(&self.thread, 1)?;
                }
                Ok(match event.wait_program(deadline) {
                    true if self.took(&object) => Status::ABANDONED,
                    true => Status::SUCCESS,
                    false => Status::TIMEOUT,
                })
            }
            NtDelayExecution => {
                let [_alertable, interval] = self.arguments()?;
                let deadline = deadline(read(interval)?);
                if deadline <= time::now() {
                    scheduler::give_way();
                } else {
                    Event::new(true).wait_program(deadline);
                }
                DONE
            }
            NtFlushProcessWriteBuffers => {
                // Jeder Kern, der gerade dieses Programm ausführt, unterbricht kurz und ist damit auf dem neuesten Stand.
                tlb::shoot(self.process().roots().kernel, 0, 0);
                DONE
            }
            NtYieldExecution => {
                scheduler::give_way();
                DONE
            }
            NtDuplicateObject => self.duplicate(),
            NtQuerySystemTime => {
                write(self.argument(1)?, SystemTime::now().0)?;
                DONE
            }
            NtQueryInformationProcess => self.query_process(),
            NtSetInformationThread => self.set_thread(),
            NtOpenProcessToken => {
                let [handle, wanted, target] = self.arguments()?;
                self.open_process_token(handle, wanted, 0, target)
            }
            NtOpenProcessTokenEx => {
                let [handle, wanted, attributes, target] = self.arguments()?;
                self.open_process_token(handle, wanted, attributes, target)
            }
            NtQueryInformationToken => self.query_token(),
            NtSetInformationToken => self.set_token(),
            NyuOpenPlace => self.open_place(),
            NyuQueryPlace => self.query_place(),
            NyuSetPlace => self.set_place(),
            NyuClosePlace => self.close_place(),
            NtUserGetObjectInformation => self.query_place_information(),
            NtUserBuildNameList => self.list_places(),
            NtReadVirtualMemory => self.read_other(),
            NtWriteVirtualMemory => self.write_other(),
            NtFilterToken => self.filter_token(),
            NtAdjustPrivilegesToken => self.adjust_privileges(),
            NtCreateLowBoxToken => self.contain_token(),
            NtDuplicateToken => self.duplicate_token(),
            NtOpenThreadToken => {
                let [handle, access, as_self, target] = self.arguments()?;
                self.open_thread_token(handle, access, as_self, 0, target)
            }
            NtOpenThreadTokenEx => {
                let [handle, access, as_self, attributes, target] = self.arguments()?;
                self.open_thread_token(handle, access, as_self, attributes, target)
            }
            NtImpersonateAnonymousToken => {
                let thread = self.get_thread(self.argument(1)?, THREAD_IMPERSONATE)?;
                // Sonst käme heraus, wem jemand Rechte genommen hat.
                if thread.process.token.is_confined() || self.who()?.is_confined() {
                    return Err(Status::ACCESS_DENIED);
                }
                check_memory()?;
                let new = Some(Arc::new(security::Token::anonymous()));
                let old = core::mem::replace(&mut *thread.acting.lock(), new);
                drop(old);
                DONE
            }
            NtQueryAttributesFile => {
                let [attributes, target] = self.arguments()?;
                let ([created, accessed, written, changed], _, _, attributes) = self.look_at(attributes)?;
                write(target, [created, accessed, written, changed, attributes.into()])?;
                DONE
            }
            NtQueryFullAttributesFile => {
                let [attributes, target] = self.arguments()?;
                let ([created, accessed, written, changed], allocated, size, attributes) = self.look_at(attributes)?;
                write(target, [created, accessed, written, changed, allocated, size, attributes.into()])?;
                DONE
            }
            NtAddAtom | NtFindAtom => {
                let [name, length, target] = self.arguments()?;
                let length = u64::from(length as u32);
                if length > 2 * atoms::LONGEST as u64 || length % 2 != 0 {
                    return Err(Status::INVALID_PARAMETER);
                }
                let atom = match u16::try_from(name) {
                    // Statt des Textes gleich die Zahl
                    Ok(number) if (1..0xc000).contains(&number) => number,
                    Ok(_) => return Err(Status::INVALID_PARAMETER),
                    Err(_) => {
                        let text = read_units(name, length)?;
                        let token = self.who()?;
                        if number == NtAddAtom {
                            check_memory()?;
                            atoms::add(&token, &text)?
                        } else {
                            atoms::find(&token, &text)?
                        }
                    }
                };
                if target != 0 {
                    write(target, atom)?;
                }
                DONE
            }
            NtDeleteAtom => {
                atoms::remove(&*self.who()?, self.argument(1)? as u16)?;
                DONE
            }
            NtQueryInformationAtom => {
                const HEAD: u64 = 6;
                let [atom, class, buffer, length, needed] = self.arguments()?;
                if class as u32 != 0 {
                    return Err(Status::INVALID_INFO_CLASS);
                }
                let (uses, stays, mut name) = atoms::get(&*self.who()?, atom as u16)?;
                let bytes = 2 * name.len() as u64;
                if needed != 0 {
                    write(needed, (HEAD + bytes + 2) as u32)?;
                }
                if u64::from(length as u32) < HEAD + bytes + 2 {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                name.push(0);
                write(buffer, [uses, stays.into(), bytes as u16])?;
                for (i, unit) in name.iter().enumerate() {
                    write(buffer + HEAD + 2 * i as u64, *unit)?;
                }
                DONE
            }
            NtCreateFile => {
                let [target, access, attributes, result, _size, file_attributes, share,
                    disposition, options, extended, _length] = self.arguments()?;
                if extended != 0 || disposition as u32 > FILE_OVERWRITE_IF {
                    return Err(Status::INVALID_PARAMETER);
                }
                self.open_file(target, attributes, result, fat::Request { access: access as u32,
                    share: share as u32, disposition: disposition as u32, options: options as u32,
                    attributes: file_attributes as u32, rights: None })
            }
            NtOpenFile => {
                let [target, access, attributes, result, share, options] = self.arguments()?;
                self.open_file(target, attributes, result, fat::Request { access: access as u32,
                    share: share as u32, disposition: FILE_OPEN, options: options as u32,
                    attributes: 0, rights: None })
            }
            NtOpenKey => {
                let [target, access, attributes] = self.arguments()?;
                self.open_key(target, access as u32, attributes, None)
            }
            NtCompareObjects => {
                let [first, second] = self.arguments()?;
                let (first, second) = (self.get(first, 0, Some)?, self.get(second, 0, Some)?);
                if first.is(&second) { DONE } else { Err(Status::NOT_SAME_OBJECT) }
            }
            NtOpenKeyEx => {
                let [target, access, attributes, options] = self.arguments()?;
                // Sicherung und Verknüpfungen, mehr gibt es nicht.
                if options as u32 & !0xc != 0 {
                    return Err(Status::INVALID_PARAMETER_4);
                }
                self.open_key(target, access as u32, attributes, None)
            }
            NtCreateKey => {
                let [target, access, attributes, _title, _class, options, made] = self.arguments()?;
                match options as u32 {
                    options if options & !0xf != 0 => return Err(Status::INVALID_PARAMETER),
                    options if options & 2 != 0 => return Err(Status::NOT_SUPPORTED), // Verknüpfungen
                    _ => {}
                }
                self.open_key(target, access as u32, attributes, Some(made))
            }
            NtReadFile => self.read_file(),
            NtQueryInformationFile => self.query_file(),
            NtSetInformationFile => self.set_file(),
            NtQueryVirtualMemory => self.query_memory(),
            NtQueryPerformanceCounter => {
                let [counter, frequency] = self.arguments()?;
                write(counter, time::now() / 100)?;
                if frequency != 0 {
                    write(frequency, 10_000_000u64)?;
                }
                DONE
            }
            NtWaitForMultipleObjects => self.wait_several(),
            NtCreateSemaphore => {
                let [target, access, attributes, count, limit] = self.arguments()?;
                let (count, limit) = (count as i32, limit as i32);
                if limit <= 0 || !(0..=limit).contains(&count) {
                    return Err(Status::INVALID_PARAMETER);
                }
                let semaphore = Event::semaphore(count as u32, limit as u32);
                self.create_shared(target, access, attributes, Object::Semaphore(Arc::new(semaphore)))
            }
            NtReleaseSemaphore => {
                let [handle, count, previous] = self.arguments()?;
                let semaphore = self.get(handle, SEMAPHORE_MODIFY_STATE, |o| {
                    if let Object::Semaphore(s) = o { Some(s) } else { None }
                })?;
                if count as i32 <= 0 {
                    return Err(Status::INVALID_PARAMETER);
                }
                let old = semaphore.release(count as u32).ok_or(Status::SEMAPHORE_LIMIT_EXCEEDED)?;
                if previous != 0 {
                    write(previous, old)?;
                }
                DONE
            }
            NtCreateTimer => {
                let [target, access, attributes, kind] = self.arguments()?;
                if kind as u32 > 1 {
                    return Err(Status::INVALID_PARAMETER);
                }
                self.create_shared(target, access, attributes, Object::Timer(Arc::new(Timer::new(kind as u32 == 0))))
            }
            NtSetTimer => {
                let [handle, due, routine, _context, _resume, period, previous] = self.arguments()?;
                let (due, period) = (read(due)?, period as i32);
                let timer = self.get(handle, TIMER_MODIFY_STATE, |o| if let Object::Timer(timer) = o { Some(timer) } else { None })?;
                let period = u32::try_from(period).map_err(|_| Status::INVALID_PARAMETER)?;
                if routine != 0 {
                    return Err(Status::NOT_IMPLEMENTED);
                }
                check_memory()?;
                let old = timer.set(due, period);
                if previous != 0 {
                    write(previous, u8::from(old))?;
                }
                DONE
            }
            NtCancelTimer => {
                let [handle, state] = self.arguments()?;
                let timer = self.get(handle, TIMER_MODIFY_STATE, |o| if let Object::Timer(timer) = o { Some(timer) } else { None })?;
                let over = timer.cancel();
                if state != 0 {
                    write(state, u8::from(over))?;
                }
                DONE
            }
            NtOpenThread => {
                let [target, access, attributes, id] = self.arguments()?;
                let inherit = check_unnamed(attributes)? & OBJ_INHERIT != 0;
                let [process, id]: [u64; 2] = read(id)?;
                check_memory()?;
                write(target, 0u64)?;
                let mut found = None;
                scheduler::visit_programs(|thread| if u64::from(thread.id) == id && [0, thread.process.id.into()].contains(&process) {
                    found = Some(thread.clone());
                });
                // Gibt es ihn nicht, klingt das wie bei einem, den er nicht sehen darf.
                let hidden = if self.process().token.container.is_some() { Status::ACCESS_DENIED } else { Status::INVALID_CID };
                let thread = found.ok_or(hidden)?;
                let (_, most) = inspect::find(self.process(), thread.process.id.into())?;
                let most = if most == PROCESS_ALL { THREAD_ALL } else { THREAD_QUERY_LIMITED | SYNCHRONIZE };
                let object = Object::Thread(thread);
                let access = if access as u32 & MAXIMUM_ALLOWED != 0 { most } else { object.access(access as u32)? };
                if access & !most != 0 {
                    return Err(Status::ACCESS_DENIED);
                }
                self.give_as(self.process(), target, object, access, inherit)
            }
            NtResumeThread => {
                let [handle, previous] = self.arguments()?;
                let thread = self.get_thread(handle, THREAD_SUSPEND_RESUME)?;
                if shield::is_halted(thread.process.id) {
                    return Err(Status::ACCESS_DENIED);
                }
                let before = thread.resume();
                if previous != 0 {
                    write(previous, before)?;
                }
                DONE
            }
            NtSuspendThread => {
                let [handle, previous] = self.arguments()?;
                let before = self.get_thread(handle, THREAD_SUSPEND_RESUME)?.pause()?;
                if previous != 0 {
                    write(previous, before)?;
                }
                DONE
            }
            NtCreateMutant => {
                let [target, access, attributes, owned] = self.arguments()?;
                let mutant = Mutant::new((owned as u8 != 0).then_some(&*self.thread))?;
                self.create_shared(target, access, attributes, Object::Mutant(mutant))
            }
            NtCreateJobObject => {
                let [target, access, attributes] = self.arguments()?;
                self.create_shared(target, access, attributes, Object::Job(Arc::new(job::Access(Arc::new(Job::new())))))
            }
            NtAssignProcessToJobObject => {
                let [handle, process] = self.arguments()?;
                let job = self.get_job(handle, JOB_ASSIGN)?;
                let process = self.get_process(process, PROCESS_SET_QUOTA | PROCESS_TERMINATE)?;
                check_memory()?;
                job.enter(&process).map(|()| Status::SUCCESS)
            }
            NtTerminateJobObject => {
                let [handle, status] = self.arguments()?;
                self.get_job(handle, JOB_TERMINATE)?.terminate(Status(status as u32));
                DONE
            }
            NtIsProcessInJob => {
                let [process, handle] = self.arguments()?;
                let process = self.get_process(process, PROCESS_QUERY_LIMITED)?;
                let job = if handle == 0 { None } else { Some(self.get_job(handle, JOB_QUERY)?) };
                Ok(if job::is_in(&process, job.as_ref()) { Status::PROCESS_IN_JOB } else { Status::PROCESS_NOT_IN_JOB })
            }
            NtQueryInformationJobObject => self.query_job(),
            NtSetInformationJobObject => self.set_job(),
            NtReleaseMutant => {
                let [handle, previous] = self.arguments()?;
                let mutant = self.get(handle, 0, |o| if let Object::Mutant(m) = o { Some(m) } else { None })?;
                let left = mutant.release(&self.thread)?;
                if previous != 0 {
                    write(previous, (left as i32).wrapping_neg() as u32)?;
                }
                DONE
            }
            NtCreateDirectoryObject | NtCreateSymbolicLinkObject => self.create_name(number),
            NtQueryDirectoryObject => self.list_names(),
            NtQuerySymbolicLinkObject => self.read_link(),
            NtQueryEvent | NtQuerySemaphore | NtQueryMutant | NtQueryTimer => self.query_state(number),
            NtOpenEvent | NtOpenSemaphore | NtOpenMutant | NtOpenTimer | NtOpenSection | NtOpenJobObject | NtOpenDirectoryObject | NtOpenSymbolicLinkObject => {
                let [target, access, attributes] = self.arguments()?;
                let mut name = [0; MAX_PATH];
                if let Some(library) = if number == NtOpenSection { known_library(attributes, &mut name)? } else { None } {
                    return self.open_known(target, access, library);
                }
                let (name, flags) = self.object_name(attributes, &mut name)?;
                let name = name.ok_or(Status::OBJECT_PATH_SYNTAX_BAD)?;
                let found = match name {
                    // Der gemeinsame Ordner selbst. Darin anlegen darf jeder, es läuft nur nie über ihn.
                    [] if number == NtOpenDirectoryObject => (Object::Folder(Arc::new(object::Folder { path: Vec::new() })), true),
                    [] => return Err(Status::OBJECT_PATH_SYNTAX_BAD),
                    _ => {
                        object::check_folder(name, false, &*self.who()?)?;
                        object::find_named(name, &*self.who()?)?
                    }
                };
                let object = &found.0;
                if !matches!((number, object), (NtOpenEvent, Object::Event(_)) | (NtOpenSemaphore, Object::Semaphore(_))
                    | (NtOpenMutant, Object::Mutant(_)) | (NtOpenTimer, Object::Timer(_)) | (NtOpenSection, Object::Section(_)) | (NtOpenJobObject, Object::Job(_))
                    | (NtOpenDirectoryObject, Object::Folder(_)) | (NtOpenSymbolicLinkObject, Object::Link(_))) {
                    return Err(Status::OBJECT_TYPE_MISMATCH);
                }
                self.create_found(target, access, found, flags)
            }
            NtCreateSection => self.create_section(),
            NtMapViewOfSection => {
                let [section, process, base, zero_bits, _commit, offset, size, inherit, kind, protection] = self.arguments()?;
                // 1 = an Kindprozesse weitergeben, 2 = nicht. Beides heißt hier nicht.
                if zero_bits != 0 || !matches!(inherit as u32, 1 | 2) || kind as u32 & MEM_REPLACE_PLACEHOLDER != 0 {
                    return Err(Status::INVALID_PARAMETER);
                }
                self.map_section([section, process, base, offset, size], kind as u32, protection as u32, None)
            }
            NtMapViewOfSectionEx => {
                let [section, process, base, offset, size, kind, protection, wishes, count] = self.arguments()?;
                let reach = read_reach(wishes, count as u32, false)?;
                self.map_section([section, process, base, offset, size], kind as u32, protection as u32, reach)
            }
            NtQuerySection => {
                let [handle, class, target, length, needed] = self.arguments()?;
                const SIZE: u64 = 24;
                if class as u32 != 0 {
                    return Err(Status::INVALID_INFO_CLASS);
                }
                if length < SIZE {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let section = self.get(handle, SECTION_QUERY, |o| if let Object::Section(s) = o { Some(s) } else { None })?;
                let (kind, size) = match (section.image(), section.is_file()) {
                    (Some(_), _) => (SEC_IMAGE | SEC_FILE, section.size),
                    (None, true) => (SEC_FILE, section.size),
                    (None, false) => (SEC_COMMIT, section.size.next_multiple_of(PAGE)),
                };
                write(target, [0, kind.into(), size])?;
                if needed != 0 {
                    write(needed, SIZE)?;
                }
                DONE
            }
            NtUnmapViewOfSection => {
                let [handle, address] = self.arguments()?;
                let section = self.with_space(handle, |space| space.unmap(address))?;
                drop(section); // erst nach dem Entsperren
                DONE
            }
            NtFlushVirtualMemory => {
                let [handle, base_pointer, size_pointer, result] = self.arguments()?;
                let (base, size): (u64, u64) = (read(base_pointer)?, read(size_pointer)?);
                let start = base & !(PAGE - 1);
                let size = self.with_space(handle, |space| {
                    let size = match size {
                        0 => space.view(start).and_then(|view| space.region_end(view)).map_or(0, |end| end - start),
                        _ => pages(start, base, size)?,
                    };
                    space.save(start, start + size).map(|()| size)
                })?;
                write(base_pointer, start)?;
                write(size_pointer, size)?;
                write(result, [0u64; 2])?;
                DONE
            }
            NtCreateUserProcess => self.create_process(),
            NtSetInformationObject => {
                let [handle, class, buffer, length] = self.arguments()?;
                if class as u32 != OBJECT_HANDLE_FLAG_INFORMATION {
                    return Err(Status::INVALID_INFO_CLASS);
                }
                if length as u32 != 2 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let [inherit, protect]: [u8; 2] = read(buffer)?;
                if protect != 0 {
                    return Err(Status::NOT_SUPPORTED);
                }
                *self.process().handles.lock().inherits(handle)? = inherit != 0;
                DONE
            }
            NtQueryObject => {
                let [handle, class, buffer, length, needed] = self.arguments()?;
                if class as u32 != OBJECT_HANDLE_FLAG_INFORMATION {
                    return self.describe(handle, class as u32, buffer, length as u32, needed);
                }
                if length as u32 != 2 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let inherit = *self.process().handles.lock().inherits(handle)?;
                write(buffer, [u8::from(inherit), 0])?;
                if needed != 0 {
                    write(needed, 2u32)?;
                }
                DONE
            }
            NtQuerySystemInformation => self.query_system(),
            NtAlertThreadByThreadId => {
                // Nur im eigenen Prozess, deshalb ohne weitere Rechte.
                let id = u32::try_from(self.argument(1)?).map_err(|_| Status::INVALID_CID)?;
                let mut found = None;
                scheduler::visit_programs(|thread| {
                    if thread.id == id && Arc::ptr_eq(&thread.process, self.process()) {
                        found = Some(thread.clone());
                    }
                });
                found.ok_or(Status::INVALID_CID)?.alert.signal();
                DONE
            }
            NtWaitForAlertByThreadId => {
                let [_address, timeout] = self.arguments()?;
                let deadline = if timeout == 0 { FOREVER } else { deadline(read(timeout)?) };
                let woken = self.thread.alert.wait_program(deadline);
                Ok(if woken { Status::ALERTED } else { Status::TIMEOUT })
            }
            NtCreateIoCompletion => {
                let [target, access, attributes, _threads] = self.arguments()?;
                let flags = check_unnamed(attributes)?;
                self.create(target, access, Object::Completion(Arc::new(Completion::new())), flags)
            }
            NtSetIoCompletion => {
                let [handle, key, value, status, information] = self.arguments()?;
                let port = self.get_completion(handle)?;
                check_memory()?;
                port.add([key, value, status as u32 as u64, information])?;
                DONE
            }
            NtRemoveIoCompletion => {
                let [handle, key, value, result, timeout] = self.arguments()?;
                let port = self.get_completion(handle)?;
                // Vorab prüfen, ein abgeholter Eintrag wäre sonst verloren.
                write(key, 0u64)?;
                write(value, 0u64)?;
                write(result, [0u64; 2])?;
                let deadline = if timeout == 0 { FOREVER } else { deadline(read(timeout)?) };
                let Some(entry) = port.remove(deadline) else { return Ok(Status::TIMEOUT) };
                write(key, entry[0])?;
                write(value, entry[1])?;
                write(result, [entry[2], entry[3]])?;
                DONE
            }
            NyuRemoveCompletion => {
                let [handle, event, key, value, result, timeout] = self.arguments()?;
                let port = self.get_completion(handle)?;
                let event = self.get_event(event, SYNCHRONIZE)?;
                write(key, 0u64)?;
                write(value, 0u64)?;
                write(result, [0u64; 2])?;
                let deadline = if timeout == 0 { FOREVER } else { deadline(read(timeout)?) };
                match port.remove_or(&event, deadline) {
                    None => Ok(Status::TIMEOUT),
                    Some(None) => Ok(Status::USER_APC),
                    Some(Some(entry)) => {
                        write(key, entry[0])?;
                        write(value, entry[1])?;
                        write(result, [entry[2], entry[3]])?;
                        DONE
                    }
                }
            }
            NtRaiseException => {
                // Nur für Ausnahmen, die niemand behandelt hat. Alles davor macht `ntdll`.
                let [record, context, first_chance, trail] = self.arguments()?;
                if first_chance as u8 != 0 {
                    return Err(Status::NOT_SUPPORTED);
                }
                let [code, _next, _address, count, _kind, target]: [u64; 6] = read(record)?;
                let rip = read(context.wrapping_add(context::RIP as u64))?;
                let status = Status(code as u32);
                let target = (status == Status::ACCESS_VIOLATION && count as u32 >= 2).then_some(target);
                let trail = read::<[u64; 41]>(trail).ok().filter(|trail| trail[0] == TRAIL_MAGIC);
                let text: String = trail.iter().flat_map(|trail| &trail[1..]).flat_map(|part| part.to_le_bytes())
                    .take_while(|&b| b != 0).map(|b| if matches!(b, b' '..=b'~') { b.into() } else { '?' }).collect();
                process::end_with(status, rip, target);
                if !text.is_empty() {
                    console::print_in(self.process().tab(), format_args!("  in {text}\n"));
                }
                DONE
            }
            NtQueryDirectoryFile | NtFsControlFile | NtDeviceIoControlFile => {
                self.process().traffic.add(inspect::OTHER, 0);
                match number {
                    NtQueryDirectoryFile => self.list_directory(),
                    NtFsControlFile => self.control_pipe(),
                    _ => self.control_device(),
                }
            }
            NtCreateNamedPipeFile => self.offer_pipe(),
            NyuCreatePipe => self.create_pipe(),
            NtQueryVolumeInformationFile => self.query_volume(),
            NtLockFile => {
                let [handle, event, routine, _context, result, offset, length, key, at_once, exclusive] = self.arguments()?;
                if event != 0 || routine != 0 {
                    return Err(Status::NOT_SUPPORTED);
                }
                let (start, length): (u64, u64) = (read(offset)?, read(length)?);
                if let Some((file, granted)) = self.get_share(handle)? {
                    if granted & (FILE_READ_DATA | FILE_WRITE_DATA) == 0 {
                        return Err(Status::ACCESS_DENIED);
                    }
                    write(result, [0u64; 2])?;
                    return self.lock_share(&file, start, length, exclusive as u8 != 0, at_once as u8 != 0);
                }
                let file = self.lockable(handle)?;
                write(result, [0u64; 2])?;
                check_memory()?;
                file.lock_part(self.process().id.into(), key as u32, start, length, exclusive as u8 != 0, at_once as u8 == 0)?;
                DONE
            }
            NtUnlockFile => {
                let [handle, result, offset, length, key] = self.arguments()?;
                let (start, length): (u64, u64) = (read(offset)?, read(length)?);
                if let Some((file, _)) = self.get_share(handle)? {
                    write(result, [0u64; 2])?;
                    return file.lock_part(start, length, None).and(DONE);
                }
                let file = self.lockable(handle)?;
                write(result, [0u64; 2])?;
                file.unlock_part(self.process().id.into(), key as u32, start, length)?;
                DONE
            }
            NtSetVolumeInformationFile => self.set_volume(),
            NtFlushBuffersFile => {
                let [handle, result] = self.arguments()?;
                let (object, granted) = self.object(handle)?;
                if granted & (FILE_WRITE_DATA | FILE_APPEND_DATA) == 0 {
                    return Err(Status::ACCESS_DENIED);
                }
                match object {
                    Object::File(file) => file.flush()?,
                    Object::Share(file) => file.flush()?,
                    Object::Pipe(end) => end.flush()?,
                    Object::Console(_) | Object::Null => {}
                    _ => return Err(Status::OBJECT_TYPE_MISMATCH),
                }
                write(result, [0u64; 2])?;
                DONE
            }
            NtQuerySecurityObject => {
                let [handle, parts, buffer, length, needed] = self.arguments()?;
                let rights = match self.get(handle, READ_CONTROL, |object| matches!(object, Object::File(_) | Object::Pipe(_) | Object::Station(_) | Object::Desk(_) | Object::Token(_) | Object::Process(_)).then_some(object))? {
                    Object::Pipe(end) => end.rights()?,
                    Object::File(file) => file.rights()?,
                    Object::Station(station) => station.rights(),
                    Object::Desk(desk) => desk.rights(),
                    Object::Token(token) => security::Descriptor::clone(&token.guard()),
                    Object::Process(process) => security::Descriptor::clone(&process.guard()),
                    _ => return Err(Status::OBJECT_TYPE_MISMATCH),
                }.bytes(parts as u32);
                write(needed, rights.len() as u32)?;
                if (length as u32 as usize) < rights.len() {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                user::write_bytes(buffer, &rights)?;
                DONE
            }
            NtAccessCheck => self.check_access(),
            NtSetSecurityObject => {
                let [handle, parts, descriptor] = self.arguments()?;
                let parts = parts as u32;
                if parts & LABEL_SECURITY_INFORMATION != 0 {
                    let object = self.get(handle, WRITE_OWNER, Some)?;
                    let level = || Ok::<_, Status>((security::read_descriptor(descriptor)?.level(), self.who()?));
                    match object {
                        Object::File(_) => {}
                        Object::Station(station) if parts == LABEL_SECURITY_INFORMATION => {
                            let (level, token) = level()?;
                            return station.set_level(level, &token).and(DONE);
                        }
                        Object::Desk(desk) if parts == LABEL_SECURITY_INFORMATION => {
                            let (level, token) = level()?;
                            return desk.set_level(level, &token).and(DONE);
                        }
                        _ => return Err(Status::NOT_SUPPORTED),
                    }
                }
                let mut access = 0;
                if parts & (OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION) != 0 {
                    access |= WRITE_OWNER;
                }
                if parts & DACL_SECURITY_INFORMATION != 0 {
                    access |= WRITE_DAC;
                }
                let object = self.get(handle, access, |object| matches!(object, Object::File(_) | Object::Token(_) | Object::Process(_)).then_some(object))?;
                check_memory()?;
                let file = match object {
                    Object::File(file) => file,
                    // Den Besitzer zu wechseln ginge noch nicht ehrlich, die Zugriffsliste schon.
                    Object::Token(token) if parts == DACL_SECURITY_INFORMATION => {
                        return token.set_guard(descriptor).and(DONE);
                    }
                    Object::Process(process) if parts == DACL_SECURITY_INFORMATION => {
                        return process.set_guard(descriptor).and(DONE);
                    }
                    _ => return Err(Status::NOT_SUPPORTED),
                };
                file.set_rights(parts, security::read_descriptor(descriptor)?, &*self.who()?)?;
                DONE
            }
            NtQueryInformationThread => {
                let [handle, class, buffer, length, needed] = self.arguments()?;
                if class as u32 == THREAD_REGISTERS {
                    let thread = self.get_own_thread(handle, THREAD_GET_CONTEXT)?;
                    check_memory()?;
                    let state = registers::read(&thread, Arc::ptr_eq(&thread, &self.thread).then_some(self.frame))?;
                    return self.hand_over(&state, buffer, length as u32, needed);
                }
                if class as u32 == THREAD_START {
                    let start = self.get_thread(handle, THREAD_QUERY_INFORMATION)?.begins_at().to_le_bytes();
                    let word = self.word();
                    if u64::from(length as u32) != word {
                        return Err(Status::INFO_LENGTH_MISMATCH);
                    }
                    return self.hand_over(&start[..word as usize], buffer, length as u32, needed);
                }
                if class as u32 == THREAD_DYNAMIC_CODE {
                    if length as u32 != 4 {
                        return Err(Status::INFO_LENGTH_MISMATCH);
                    }
                    let makes = self.get_thread(handle, THREAD_QUERY_INFORMATION)?.makes_code.load(Relaxed);
                    return self.hand_over(&u32::from(makes).to_le_bytes(), buffer, length as u32, needed);
                }
                if !matches!(class as u32, THREAD_BASIC_INFORMATION | THREAD_TIMES | THREAD_CYCLE_TIME) {
                    return Err(Status::INVALID_INFO_CLASS);
                }
                let thread = self.get_thread(handle, THREAD_QUERY_LIMITED)?;
                if class as u32 != THREAD_BASIC_INFORMATION {
                    // Nach dem Ende steht die Zeit am Thread selbst.
                    let used = scheduler::thread_runtime(&thread).unwrap_or_else(|| thread.runtime.load(Relaxed));
                    let times = [thread.started.0, thread.ended.load(Relaxed), 0, used / 100].map(u64::to_le_bytes);
                    let cycles = [time::to_cycles(used), 0].map(u64::to_le_bytes);
                    let answer = if class as u32 == THREAD_TIMES { times.as_flattened() } else { cycles.as_flattened() };
                    if length as usize != answer.len() {
                        return Err(Status::INFO_LENGTH_MISMATCH);
                    }
                    return self.hand_over(answer, buffer, length as u32, needed);
                }
                if length as u32 != 48 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let (now, base) = scheduler::priority_of(&thread).unwrap_or((0, thread.process.priority().1));
                // Am Rand steht wie bei Windows 15 und -15, egal wie weit es wirklich ist.
                let distance = match (i32::from(base) - i32::from(thread.process.priority().1), base) {
                    (_, 15 | 31) => 15,
                    (_, 1 | 16) => -15,
                    (distance, _) => distance,
                };
                write(buffer, [thread.status().0.into(), thread.block, thread.process.id.into(),
                    thread.id.into(), scheduler::affinity(&thread), u64::from(now) | u64::from(distance as u32) << 32])?;
                if needed != 0 {
                    write(needed, 48u32)?;
                }
                DONE
            }
            NtUserCreateWindowEx => {
                let [target, parent, title, frame, style, name] = self.arguments()?;
                let (title, frame) = (read_title(title)?, read_sides(frame)?);
                check_memory()?;
                let (desk, may_open) = self.thread.desk().ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
                if !may_open {
                    return Err(Status::ACCESS_DENIED);
                }
                let owner = desktop::Owner { thread: self.thread.id, process: self.process().id,
                    queue: self.thread.messages.clone(), program: self.process().program.clone(), desk,
                    starter: self.process().parent, level: self.process().token.level() };
                let window = desktop::create(owner, parent as u32, title, frame, style as u32, name)?;
                if let Err(status) = write(target, window) {
                    desktop::destroy(self.thread.id, self.process().id, window)?;
                    return Err(status);
                }
                DONE
            }
            NtUserGetMessage => {
                let [target, timeout] = self.arguments()?;
                // Vorab prüfen, eine abgeholte Nachricht wäre sonst verloren.
                write(target, [0u64; 6])?;
                let deadline = if timeout == 0 { FOREVER } else { deadline(read(timeout)?) };
                let Some(message) = self.thread.messages.next(deadline) else { return Ok(Status::TIMEOUT) };
                write(target, message)?;
                DONE
            }
            NtUserPostThreadMessage => {
                let [id, message, first, second] = self.arguments()?;
                let mut found = None;
                scheduler::visit_programs(|thread| {
                    if u64::from(thread.id) == id && Arc::ptr_eq(&thread.process, self.process()) {
                        found = Some(thread.clone());
                    }
                });
                let thread = found.ok_or(Status::INVALID_CID)?;
                check_memory()?;
                desktop::post_thread(&thread.messages, message, first, second)?;
                DONE
            }
            NtUserGetDesktopInfo => {
                write(self.argument(1)?, desktop::desktop_info(self.process().id)?)?;
                DONE
            }
            NtUserDestroyWindow..=NtUserSetCapture | NyuSetWindowIcon | NyuSetWindowOpacity | NyuDragWindow | NyuBackdrop | NyuSetCarried | NyuCaret | NyuMarkWindow => self.window(number),
            NyuCapture => self.capture(),
            NyuSetScale => {
                self.may_change(NO_PARAMETERS)?;
                desktop::set_scale(self.process().id, self.argument(1)? as u32)?;
                DONE
            }
            NyuSetMode => {
                self.may_change(NO_DISPLAY)?;
                let [width, height, kind] = self.arguments()?;
                desktop::mode::set(self.process().id, width as u32, height as u32, kind as u32)?;
                DONE
            }
            NyuQueryMode => {
                write(self.argument(1)?, desktop::mode::state()?)?;
                DONE
            }
            NyuReadConsole => self.read_console(),
            NyuControlConsole => self.control_console(),
            NyuConsoleKeys => self.console_keys(),
            NyuSetConsoleTitle => {
                let title = read_title(self.argument(1)?)?;
                let tab = self.process().tab().filter(|_| input::is_reading(self.process())).ok_or(Status::ACCESS_DENIED)?;
                desktop::name_tab(tab, title.chars().filter(|&c| clipboard::is_visible(c)).collect());
                DONE
            }
            NyuOpenConsole => {
                self.may_change(NO_PARAMETERS)?;
                let mut buffer = [0u16; 1024];
                let folder = read_text(self.argument(1)?, &mut buffer)?;
                let user = accounts::current();
                if self.process().token.user != user.token().user {
                    return Err(Status::ACCESS_DENIED);
                }
                fat::open_as(folder, Some(&user.token()), &fat::Request { options: FILE_DIRECTORY_FILE, ..fat::Request::reading() })?;
                desktop::open_console(self.process().id, String::from_utf16_lossy(folder))?;
                DONE
            }
            NyuWaitBreak => {
                let [count, wait] = self.arguments()?;
                let (seen, wait) = (read(count)?, wait as u32);
                write(count, seen)?; // erst prüfen, ob es geht, dann warten
                let deadline = if wait == u32::MAX { FOREVER } else { time::now() + u64::from(wait) * time::MILLISECOND };
                write(count, self.process().wait_break(seen, deadline))?;
                DONE
            }
            NyuQueryScreens => {
                write(self.argument(1)?, desktop::screens::list()?)?;
                DONE
            }
            NyuSetTint => {
                self.may_change(NO_PARAMETERS)?;
                desktop::set_tint(self.process().id, self.argument(1)? as u32)?;
                DONE
            }
            NyuSetWallpaper => {
                self.may_change(NO_PARAMETERS)?;
                let [pixels, width, height] = self.arguments()?;
                let (width, height) = (width as u32, height as u32);
                let kind = width & (nt::option::WALLPAPER_EVENING | nt::option::WALLPAPER_PAIR | nt::option::WALLPAPER_SCENE);
                let scene = (kind & nt::option::WALLPAPER_SCENE != 0).then(|| [0, 4].map(|at| height >> (nt::option::WALLPAPER_SCENE_AT + at) & 15));
                let height = if scene.is_some() { height & ((1 << nt::option::WALLPAPER_SCENE_AT) - 1) } else { height };
                desktop::set_wallpaper(self.process().id, ((width ^ kind).into(), height.into()), kind, scene, |y, row| {
                    let at = pixels.wrapping_add((y as u64).wrapping_mul(4 * row.len() as u64));
                    // Jeder Wert ist als Farbe gültig, deshalb darf das Programm direkt hinein.
                    user::read_bytes(at, unsafe { core::slice::from_raw_parts_mut(row.as_mut_ptr().cast(), 4 * row.len()) })
                })?;
                DONE
            }
            NyuCreateSocket..=NyuReadSocketEvents | NyuStartRequest..=NyuWaitRequest => self.socket(number),
            NyuQueryNetwork => {
                write(self.argument(1)?, network::info())?;
                DONE
            }
            NyuQueryFirewall => {
                let [buffer, length, needed] = self.arguments()?;
                let text = firewall::list();
                write(needed, text.len() as u32)?;
                if text.len() > length as u32 as usize {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                user::write_bytes(buffer, text.as_bytes())?;
                DONE
            }
            NyuOrderFirewall => {
                self.may_change(NO_PARAMETERS)?;
                // Wer nicht darf, erfährt auch nicht, was an seinen Werten falsch ist.
                if !firewall::is_admin_center(self.process()) {
                    return Err(Status::ACCESS_DENIED);
                }
                let [order, units, buffer, length, needed] = self.arguments()?;
                let mut text = alloc::vec![0; Some(units as u32 as usize).filter(|&units| units <= 1 << 16).ok_or(Status::INVALID_PARAMETER)?];
                user::read_bytes(order, &mut text)?;
                // Vorher ansehen, sonst wäre die Änderung gemacht und niemand erführe es.
                write(needed, 0u32)?;
                let answer = firewall::order(self.process(), core::str::from_utf8(&text).map_err(|_| Status::INVALID_PARAMETER)?)?;
                write(needed, answer.len() as u32)?;
                if answer.len() > length as u32 as usize {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                user::write_bytes(buffer, answer.as_bytes())?;
                DONE
            }
            NyuChangeFirewall => {
                self.may_change(NO_PARAMETERS)?;
                let [path, units, action] = self.arguments()?;
                let mut buffer = [0; MAX_PATH];
                let place = buffer.get_mut(..units as usize).ok_or(Status::NAME_TOO_LONG)?;
                if !place.is_empty() {
                    user::read_bytes(path, unsafe { core::slice::from_raw_parts_mut(place.as_mut_ptr().cast(), 2 * place.len()) })?;
                }
                if (HISTORY_OFF..=HISTORY_YEAR).contains(&(action as u32)) && units == 0 {
                    history::change(self.process(), action as u32)?;
                    return DONE;
                }
                match action as u32 {
                    NETWORK_OFF | NETWORK_ON if units == 0 => return firewall::set_line(self.process(), action as u32 == NETWORK_ON).and(DONE),
                    NETWORK_KIND if units == 0 => return firewall::ask_kind(self.process()).and(DONE),
                    _ => {}
                }
                let path = String::from_utf16(place).map_err(|_| Status::OBJECT_NAME_INVALID)?;
                if action as u32 == NETWORK_NAME {
                    return crate::computer::rename(self.process(), &path).and(DONE);
                }
                if action as u32 == NETWORK_MAC {
                    return crate::identity::change(self.process(), &path).and(DONE);
                }
                if action as u32 == NETWORK_ADDRESS {
                    return adapter::change(self.process(), &path).and(DONE);
                }
                const NETS: u32 = RULE_PRIVATE | RULE_DOMAIN | RULE_PUBLIC;
                let nets = action as u32 & NETS;
                firewall::change(self.process(), &path, action as u32 & RULE_INCOMING != 0, match action as u32 & !(RULE_INCOMING | NETS) {
                    RULE_DENY if nets == 0 => Some(0),
                    RULE_ALLOW if nets != 0 => Some((nets >> RULE_NETS) as u8),
                    RULE_FORGET if nets == 0 => None,
                    _ => return Err(Status::INVALID_PARAMETER),
                })?;
                DONE
            }
            NyuLastWords => {
                let [text, length, place] = self.arguments()?;
                let mut words = [0; 300];
                let words = &mut words[..length.min(300) as usize];
                user::read_bytes(text, words)?;
                self.process().say_last(&String::from_utf8_lossy(words), place);
                DONE
            }
            NyuChangeLayout => {
                self.may_change(NO_PARAMETERS)?;
                let [action, board, layout] = self.arguments()?;
                layouts::change(self.process(), action as u32, board as u32, layout as u32)?;
                DONE
            }
            NyuChangeShortcut => {
                self.may_change(NO_PARAMETERS)?;
                let [action, keys, other, text, length] = self.arguments()?;
                let mut buffer = [0; 1024];
                let place = buffer.get_mut(..length as usize).ok_or(Status::NAME_TOO_LONG)?;
                if !place.is_empty() {
                    user::read_bytes(text, place)?;
                }
                let text = core::str::from_utf8(place).map_err(|_| Status::INVALID_PARAMETER)?;
                desktop::shortcuts::change(self.process(), action as u32, keys as u32, other as u32, text)?;
                DONE
            }
            NyuOpenSound => {
                let [target, room] = self.arguments()?;
                check_memory()?;
                let (process, room) = (self.process(), room as u32);
                if room & SOUND_HEAR != 0 {
                    let ear = sound::ear::open(process.id, &process.program, room & !SOUND_HEAR)?;
                    return self.create(target, FILE_READ_DATA.into(), ear, 0);
                }
                let stream = sound::open(process.id, &process.program, room)?;
                self.create(target, (FILE_READ_DATA | FILE_WRITE_DATA).into(), stream, 0)
            }
            NyuWriteSound => {
                let [stream, pairs, count] = self.arguments()?;
                self.get_sound(stream, FILE_WRITE_DATA)?.write(pairs, count as u32)?;
                DONE
            }
            NyuControlSound => {
                let [stream, action, value] = self.arguments()?;
                if stream == 0 {
                    if self.who()?.is_confined() {
                        return Err(Status::ACCESS_DENIED);
                    }
                    sound::change(self.process().program.seat, action as u32, value)?;
                    return DONE;
                }
                if let Ok(ear) = self.get_ear(stream) {
                    match (action as u32, value) {
                        (SOUND_RUN, 0 | 1) => ear.run(value != 0, self.process()),
                        (SOUND_FORGET, 0) => ear.forget()?,
                        (SOUND_RAW, 0 | 1) if firewall::is_settings(self.process()) => ear.set_raw(value != 0),
                        (SOUND_RAW, 0 | 1) => return Err(Status::ACCESS_DENIED),
                        (SOUND_EVENT, 0) => ear.set_event(None),
                        (SOUND_EVENT, _) => ear.set_event(Some(self.get_event(value, EVENT_MODIFY_STATE)?)),
                        _ => return Err(Status::INVALID_PARAMETER),
                    }
                    return DONE;
                }
                let stream = self.get_sound(stream, FILE_WRITE_DATA)?;
                match (action as u32, value) {
                    (SOUND_RUN, 0 | 1) => stream.run(value != 0),
                    (SOUND_FORGET, 0) => stream.forget()?,
                    (SOUND_LOUD, _) => stream.set_loud(value)?,
                    (SOUND_EVENT, 0) => stream.set_event(None),
                    (SOUND_EVENT, _) => stream.set_event(Some(self.get_event(value, EVENT_MODIFY_STATE)?)),
                    _ => return Err(Status::INVALID_PARAMETER),
                }
                DONE
            }
            NyuQuerySound => {
                let [stream, target] = self.arguments()?;
                write(target, match self.get_ear(stream) {
                    _ if stream == 0 => sound::state(self.process().program.seat),
                    Ok(ear) => ear.state(),
                    Err(_) => self.get_sound(stream, FILE_READ_DATA)?.state(),
                })?;
                DONE
            }
            NyuReadSound => {
                let [stream, pairs, count, target] = self.arguments()?;
                let ear = self.get_ear(stream)?;
                write(target, 0u32)?;
                write(target, ear.read(pairs, count as u32)?)?;
                DONE
            }
            NyuMicrophone => {
                let [action, buffer, length, needed] = self.arguments()?;
                let (action, length) = (action as u32, length as u32 as usize);
                let user = self.who()?.user.account_id();
                if self.who()?.is_confined() {
                    return Err(Status::ACCESS_DENIED);
                }
                if matches!(action, HEAR_LIST | HEAR_SOUND) {
                    let text = match action {
                        HEAR_LIST => user.map(hearing::list).unwrap_or_default(),
                        _ => hearing::sound(self.process())?,
                    };
                    write(needed, text.len() as u32)?;
                    if text.len() > length {
                        return Err(Status::BUFFER_TOO_SMALL);
                    }
                    if !text.is_empty() {
                        user::write_bytes(buffer, text.as_bytes())?;
                    }
                    return DONE;
                }
                self.may_change(NO_PARAMETERS)?;
                let mut bytes = [0; 1024];
                let place = bytes.get_mut(..length).ok_or(Status::NAME_TOO_LONG)?;
                user::read_bytes(buffer, place)?;
                hearing::change(self.process(), action, core::str::from_utf8(place).map_err(|_| Status::OBJECT_NAME_INVALID)?)?;
                DONE
            }
            NyuTimers => {
                let [order, length, buffer, room, result] = self.arguments()?;
                if self.who()?.is_confined() {
                    return Err(Status::ACCESS_DENIED);
                }
                let (length, seat) = (length as u32, self.process().program.seat);
                if length == 0 {
                    let text = alarm::list(seat);
                    write(result, text.len() as u32)?;
                    if text.len() > room as u32 as usize {
                        return Err(Status::BUFFER_TOO_SMALL);
                    }
                    user::write_bytes(buffer, text.as_bytes())?;
                    return DONE;
                }
                if length > alarm::LONGEST_ORDER {
                    return Err(Status::NAME_TOO_LONG);
                }
                let mut bytes = vec![0; length as usize];
                user::read_bytes(order, &mut bytes)?;
                let id = alarm::obey(seat, core::str::from_utf8(&bytes).map_err(|_| Status::INVALID_PARAMETER)?)?;
                write(result, id)?;
                DONE
            }
            NyuHotKey => {
                self.may_change(NO_PARAMETERS)?;
                let [window, number, keys] = self.arguments()?;
                check_memory()?;
                let (desk, _) = self.thread.desk().ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
                let owner = desktop::Owner { thread: self.thread.id, process: self.process().id,
                    queue: self.thread.messages.clone(), program: self.process().program.clone(), desk,
                    starter: self.process().parent, level: self.process().token.level() };
                desktop::hotkeys::change(owner, window as u32, number as u32, keys as u32)?;
                DONE
            }
            NyuChangeDevice => {
                self.may_change(NO_PARAMETERS)?;
                devices::change(self.process(), self.argument(1)?, self.argument(2)? as u32)?;
                DONE
            }
            NyuQueryClock => {
                write(self.argument(1)?, clock::info())?;
                DONE
            }
            NyuChangeClock => {
                self.may_change(NO_PARAMETERS)?;
                let [action, value, text, length] = self.arguments()?;
                let mut buffer = [0; 255];
                let place = buffer.get_mut(..length as usize).ok_or(Status::NAME_TOO_LONG)?;
                if !place.is_empty() {
                    user::read_bytes(text, place)?;
                }
                let text = core::str::from_utf8(place).map_err(|_| Status::INVALID_PARAMETER)?;
                clock::change(self.process(), action as u32, value, text)?;
                DONE
            }
            NyuChangePackage => {
                self.may_change(NO_PARAMETERS)?;
                let [action, text, length] = self.arguments()?;
                let mut buffer = [0; MAX_PATH];
                let place = buffer.get_mut(..length as usize).ok_or(Status::NAME_TOO_LONG)?;
                if !place.is_empty() {
                    user::read_bytes(text, place)?;
                }
                let text = core::str::from_utf8(place).map_err(|_| Status::OBJECT_NAME_INVALID)?;
                packages::change(self.process(), action as u32, text)?;
                DONE
            }
            NyuCheckRevoked => {
                let [order, length, cached, answers, room] = self.arguments()?;
                let length = length as u32 as usize;
                if length > zert::revoked::LONGEST_ORDER {
                    return Err(Status::INVALID_BUFFER_SIZE);
                }
                let mut bytes = vec![0; length];
                if length > 0 {
                    user::read_bytes(order, &mut bytes)?;
                }
                // Kürzer ist kein Zertifikat.
                let path = zert::revoked::read_order(&bytes).filter(|path| path.iter().all(|one| one.len() >= 64)).ok_or(Status::INVALID_PARAMETER)?;
                if room as u32 as usize != path.len().saturating_sub(1) * zert::revoked::Answer::SIZE {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let found: Vec<u8> = revocation::check(Some(self.process()), &path, if cached as u32 != 0 { 0 } else { revocation::HELP }).iter().flat_map(zert::revoked::Answer::write).collect();
                if !found.is_empty() {
                    user::write_bytes(answers, &found)?;
                }
                DONE
            }
            NyuShieldWork => {
                let [action, number, offset, buffer, length, result] = self.arguments()?;
                // Nur dem Dienst selbst, sonst ließe sich hier Speicher füllen.
                if !shield::is_guard(self.process()) {
                    return Err(Status::ACCESS_DENIED);
                }
                let numbers = [number, offset, length];
                let answer = match action as u32 {
                    SHIELD_READ => {
                        let mut room = vec![0; length.min(SHIELD_PIECE as u64) as usize];
                        let answer = shield::work(self.process(), SHIELD_READ, numbers, shield::Buffer::Room(&mut room))?;
                        user::write_bytes(buffer, &room[..answer[0] as usize])?;
                        answer
                    }
                    SHIELD_ANSWER => {
                        let mut name = [0; 80];
                        let name = name.get_mut(..length as usize).ok_or(Status::NAME_TOO_LONG)?;
                        if !name.is_empty() {
                            user::read_bytes(buffer, name)?;
                        }
                        // Er steht später in einer Zeile mit anderem.
                        let name = core::str::from_utf8(name).ok().filter(|name| !name.contains(char::is_control)).ok_or(Status::INVALID_PARAMETER)?;
                        shield::work(self.process(), SHIELD_ANSWER, numbers, shield::Buffer::Text(name))?
                    }
                    action => shield::work(self.process(), action, numbers, shield::Buffer::None)?,
                };
                write(result, answer)?;
                DONE
            }
            NyuChangeShare => self.change_share(),
            NyuQueryShares => self.query_shares(),
            NyuQueryShield => {
                let [buffer, length, needed] = self.arguments()?;
                let text = shield::list(self.process());
                write(needed, text.len() as u32)?;
                if text.len() > length as u32 as usize {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                user::write_bytes(buffer, text.as_bytes())?;
                DONE
            }
            NyuChangeShield => {
                self.may_change(NO_PARAMETERS)?;
                let [action, value, text, length] = self.arguments()?;
                if length > 1024 {
                    return Err(Status::NAME_TOO_LONG);
                }
                let mut bytes = vec![0; length as usize];
                if !bytes.is_empty() {
                    user::read_bytes(text, &mut bytes)?;
                }
                let text = core::str::from_utf8(&bytes).map_err(|_| Status::INVALID_PARAMETER)?;
                shield::change(self.process(), action as u32, value, text)?;
                DONE
            }
            NyuQueryAccounts => {
                let [buffer, length, needed] = self.arguments()?;
                let text = accounts::list(self.process());
                write(needed, text.len() as u32)?;
                if text.len() > length as u32 as usize {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                user::write_bytes(buffer, text.as_bytes())?;
                DONE
            }
            NyuSetLockLook => {
                self.may_change(NO_PARAMETERS)?;
                let [look, pixels, width, height] = self.arguments()?;
                let look: nt::lock::LockLook = read::<[u32; nt::lock::LOOK_WORDS]>(look)?.into();
                let size = (pixels != 0).then_some((width as u32 as u64, height as u32 as u64));
                desktop::lock::set_look(self.process().id, look, size, |cells| user::read_bytes(look.cells, cells), |y, row| {
                    let at = pixels.wrapping_add((y as u64).wrapping_mul(4 * row.len() as u64));
                    user::read_bytes(at, unsafe { core::slice::from_raw_parts_mut(row.as_mut_ptr().cast(), 4 * row.len()) })
                })?;
                DONE
            }
            NyuSetOption => {
                self.may_change(NO_PARAMETERS)?;
                desktop::set_option(self.process().id, self.argument(1)? as u32, self.argument(2)? as u32)?;
                DONE
            }
            NyuNotify => {
                let [action, window, value, id, title, text] = self.arguments()?;
                let [action, window, value, id] = [action, window, value, id].map(|value| value as u32);
                let only = |known: u32| if action & !0xff & !known == 0 { Ok(()) } else { Err(Status::INVALID_PARAMETER) };
                match action & 0xff {
                    NOTIFY_SHOW => {
                        self.process().program.sight.show();
                        only(NOTIFY_MODERN | NOTIFY_NOW | NOTIFY_SILENT)?;
                        if self.process().token.is_confined() {
                            return Err(Status::ACCESS_DENIED);
                        }
                        check_memory()?;
                        let order = desktop::news::Order { window, message: value, id, modern: action & NOTIFY_MODERN != 0, now: action & NOTIFY_NOW != 0, silent: action & NOTIFY_SILENT != 0,
                            title: &read_title(title)?, text: &read_title(text)? };
                        desktop::news::notify(self.process(), order)?;
                    }
                    NOTIFY_HIDE => {
                        only(NOTIFY_FORGET)?;
                        desktop::news::take_back(self.process(), window, id, action & NOTIFY_FORGET != 0);
                    }
                    NOTIFY_MUTE => {
                        only(0)?;
                        self.may_change(NO_PARAMETERS)?;
                        let mut buffer = [0u16; 512];
                        let path = String::from_utf16_lossy(read_text(title, &mut buffer)?);
                        desktop::news::mute(self.process().id, &path, value)?;
                    }
                    NOTIFY_QUIET => {
                        only(0)?;
                        self.may_change(NO_PARAMETERS)?;
                        if value > 1 {
                            return Err(Status::INVALID_PARAMETER);
                        }
                        desktop::news::set_quiet(self.process().id, value == 1)?;
                    }
                    _ => return Err(Status::INVALID_PARAMETER),
                }
                DONE
            }
            NyuTray => {
                let [action, window, id, message, flags, pixels, tip, place] = self.arguments()?;
                let [action, window, id, message, flags] = [action, window, id, message, flags].map(|value| value as u32);
                let own = self.process().id;
                match action {
                    TRAY_SET => {
                        self.process().program.sight.show();
                        if flags & !TRAY_KNOWN != 0 || !matches!(flags >> TRAY_VERSION & 7, 0 | 3 | 4) {
                            return Err(Status::INVALID_PARAMETER);
                        }
                        // Wer eingesperrt läuft, kann dort auch niemandem etwas vormachen.
                        if self.process().token.is_confined() {
                            return Err(Status::ACCESS_DENIED);
                        }
                        check_memory()?;
                        let mut image = Vec::new();
                        if flags & TRAY_ICON != 0 && pixels != 0 {
                            image = alloc::vec![0u32; (TRAY_SIDE * TRAY_SIDE) as usize];
                            // Jeder Wert ist als Farbe gültig, deshalb darf das Programm direkt hinein.
                            user::read_bytes(pixels, unsafe { core::slice::from_raw_parts_mut(image.as_mut_ptr().cast(), 4 * image.len()) })?;
                        }
                        let tip = if flags & TRAY_TIP != 0 { read_title(tip)? } else { String::new() };
                        desktop::tray::set(own, desktop::tray::Order { window, id, message, flags, image, tip })?;
                    }
                    TRAY_DROP if desktop::tray::drop_icon(own, window, id) => {}
                    TRAY_FOCUS if desktop::tray::focus(own) => {}
                    TRAY_PLACE => write(place, desktop::tray::place(own, window, id).ok_or(Status::NOT_FOUND)?)?,
                    TRAY_PINNED => {
                        let [pinned, allowed] = desktop::pins::look_up(self.process());
                        write(place, [i32::from(pinned), i32::from(allowed), 0, 0])?;
                    }
                    TRAY_PIN => {
                        // First the address, the answer would be lost otherwise.
                        write(place, [0i32; 4])?;
                        write(place, [i32::from(desktop::pins::ask(self.process())?), 0, 0, 0])?;
                    }
                    TRAY_NAME => desktop::pins::name(self.process(), read_title(tip)?)?,
                    TRAY_DROP | TRAY_FOCUS => return Err(Status::NOT_FOUND),
                    _ => return Err(Status::INVALID_PARAMETER),
                }
                DONE
            }
            NtSetThreadExecutionState => {
                let [flags, previous] = self.arguments()?;
                // Erst die Adresse prüfen, sonst gälte es trotz des Fehlers.
                write(previous, nt::energy::ES_CONTINUOUS)?;
                let desk = self.thread.desk().map(|desk| desk.0);
                write(previous, desktop::energy::set_state(self.thread.id, &self.process().program, desk, flags as u32)?)?;
                DONE
            }
            NyuWriteEvent => {
                let [head, text, data] = self.arguments()?;
                events::write(self.process(), &*self.who()?, read(head)?, text, data)?;
                DONE
            }
            NyuQueryEvents => {
                let [channel, after, buffer, length, needed] = self.arguments()?;
                let text = events::list(&*self.who()?, channel as u32, after as u32)?;
                write(needed, text.len() as u32)?;
                if text.len() > length as u32 as usize {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                user::write_bytes(buffer, text.as_bytes())?;
                DONE
            }
            NyuClearEvents => {
                events::clear(&*self.who()?, self.argument(1)? as u32)?;
                DONE
            }
            NyuEndSession => {
                self.may_change(NO_EXIT)?;
                desktop::lock::end_session(self.process(), self.argument(1)? as u32)?;
                DONE
            }
            NyuQueryAgents => {
                let [buffer, length, needed] = self.arguments()?;
                let text = agents::list(self.process())?;
                write(needed, text.len() as u32)?;
                if text.len() > length as u32 as usize {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                user::write_bytes(buffer, text.as_bytes())?;
                DONE
            }
            NyuChangeAgent => {
                self.may_change(NO_PARAMETERS)?;
                let [action, number, text, length] = self.arguments()?;
                let length = length as u32 as usize;
                if length > AGENT_TEXT {
                    return Err(Status::NAME_TOO_LONG);
                }
                let mut buffer = vec![0; length];
                if length != 0 {
                    user::read_bytes(text, &mut buffer)?;
                }
                let text = core::str::from_utf8(&buffer).map_err(|_| Status::INVALID_PARAMETER)?;
                agents::change(self.process(), action as u32, number as u32, text)?;
                DONE
            }
            NyuChangeAccount => {
                self.may_change(NO_PARAMETERS)?;
                let [action, id, text, length] = self.arguments()?;
                let mut buffer = [0; nt::account::ACCOUNT_TEXT];
                let place = buffer.get_mut(..length as usize).ok_or(Status::NAME_TOO_LONG)?;
                if !place.is_empty() {
                    user::read_bytes(text, place)?;
                }
                let done = core::str::from_utf8(place).map_err(|_| Status::INVALID_PARAMETER)
                    .and_then(|text| accounts::change(self.process(), action as u32, id as u32, text));
                // Hier stand vielleicht ein Kennwort.
                place.iter_mut().for_each(|byte| unsafe { core::ptr::write_volatile(byte, 0) });
                done?;
                DONE
            }
            NyuSetFace => {
                self.may_change(NO_PARAMETERS)?;
                let [id, pixels] = self.arguments()?;
                let pixels = if pixels == 0 { None } else {
                    check_memory()?;
                    let mut own = alloc::vec![0u32; nt::account::FACE_PIXELS];
                    user::read_bytes(pixels, unsafe { core::slice::from_raw_parts_mut(own.as_mut_ptr().cast(), 4 * own.len()) })?;
                    Some(own)
                };
                accounts::change_face(self.process(), id as u32, pixels)?;
                DONE
            }
            NyuQueryFace => {
                let [id, target] = self.arguments()?;
                let pixels = accounts::read_face(self.process(), id as u32)?;
                user::write_bytes(target, unsafe { core::slice::from_raw_parts(pixels.as_ptr().cast(), 4 * pixels.len()) })?;
                DONE
            }
            NyuQueryGuard => {
                let [which, target] = self.arguments()?;
                // Vertritt der Thread jemanden, ist es dessen Schlüssel.
                let who = self.who()?;
                user::write_bytes(target, &accounts::guard_of(&who, which as u32, self.process().id)?)?;
                DONE
            }
            NyuSetClipboard => {
                job::forbids(self.process(), NO_WRITE_CLIPBOARD)?;
                self.check_clipboard()?;
                let [text, units, more, bytes, number] = self.arguments()?;
                write(number, clipboard::set(self.process().id, (text, units), (more, bytes))?)?;
                DONE
            }
            NyuWatchDirectory => {
                let [target, directory, filter, flags] = self.arguments()?;
                if self.get_share(directory)?.is_some() {
                    return Err(Status::NOT_SUPPORTED); // Der Kernel erfährt nicht, was andere dort ändern.
                }
                let directory = self.get_file(directory, FILE_READ_DATA)?;
                check_memory()?;
                let watch = directory.watch(self.process().id, self.who()?, filter as u32, flags as u32)?;
                self.create(target, (SYNCHRONIZE | FILE_READ_DATA).into(), Object::Watch(watch), 0)
            }
            NyuReadWatch => {
                let [watch, buffer, length, used] = self.arguments()?;
                let watch = self.get(watch, FILE_READ_DATA, |o| if let Object::Watch(w) = o { Some(w) } else { None })?;
                // Vorab prüfen, Abgeholtes wäre sonst verloren.
                write(used, 0u32)?;
                let (status, bytes) = watch.take(length as u32 as usize)?;
                if !bytes.is_empty() {
                    user::write_bytes(buffer, &bytes)?;
                }
                write(used, bytes.len() as u32)?;
                Ok(status)
            }
            NyuFindWindow => {
                let [target, name, title, after, desk] = self.arguments()?;
                let title = if title == 0 { None } else { Some(read_title(title)?) };
                let caller = self.caller()?;
                // Auf einem anderen Desktop als dem eigenen findet er nur eigene.
                let desk = if desk == 0 { caller.desk.clone() } else { self.get_desk(desk, 1)?.0 };
                let found = desktop::find_window(&caller, &desk, name, title.as_deref(), after as u32);
                write(target, found.unwrap_or(0))?;
                DONE
            }
            NyuSendData => {
                let [target, window, first, second, buffer, length] = self.arguments()?;
                check_memory()?;
                write(target, 0u64)?;
                let data = desktop::Data::new(length as u32 as usize, |bytes| user::read_bytes(buffer, bytes))?;
                let reply = desktop::send_letter(&self.caller()?, window as u32, 0, [first, second], data)?;
                self.create(target, (SYNCHRONIZE | FILE_READ_DATA).into(), Object::Reply(reply), 0)
            }
            NyuAskWindow => {
                let [target, window, what, buffer, length] = self.arguments()?;
                check_memory()?;
                write(target, 0u64)?;
                let data = desktop::Data::new(length as u32 as usize, |bytes| user::read_bytes(buffer, bytes))?;
                let reply = desktop::send_letter(&self.caller()?, window as u32, window::LETTER_ASKS, [what, 0], data)?;
                self.create(target, (SYNCHRONIZE | FILE_READ_DATA).into(), Object::Reply(reply), 0)
            }
            NyuEmbedWindow => {
                let [window, host, parent, area, open] = self.arguments()?;
                let area = if host as u32 == 0 { [0; 6] } else { read(area)? };
                check_memory()?;
                desktop::embed(&self.caller()?, window as u32, host as u32, parent, area, open as u32 != 0)?;
                DONE
            }
            NyuQueryEmbedded => {
                let [window, target] = self.arguments()?;
                write(target, [0u64; 5])?;
                write(target, desktop::embedded(&self.caller()?, window as u32)?)?;
                DONE
            }
            NyuGiveKeys => {
                desktop::give_keys(self.process().id, self.argument(1)? as u32)?;
                DONE
            }
            NyuTakeData => {
                let [target, info, buffer, length] = self.arguments()?;
                write(target, 0u64)?;
                write(info, [0u64; 4])?;
                let letter = match self.thread.messages.take_letter(length as u32 as usize) {
                    Ok(letter) => letter,
                    Err(None) => return Err(Status::OBJECT_NAME_NOT_FOUND),
                    Err(Some(needed)) => {
                        write(info, needed)?;
                        return Err(Status::BUFFER_TOO_SMALL);
                    }
                };
                if !letter.data.bytes.is_empty() {
                    user::write_bytes(buffer, &letter.data.bytes)?;
                }
                write(info, letter.info())?;
                self.create(target, FILE_WRITE_DATA.into(), Object::Answer(letter.answer), 0)
            }
            NyuAnswerData => {
                let [handle, value] = self.arguments()?;
                self.get(handle, FILE_WRITE_DATA, |o| if let Object::Answer(a) = o { Some(a) } else { None })?.give(value);
                DONE
            }
            NyuReadAnswer => {
                let [handle, target] = self.arguments()?;
                let reply = self.get(handle, FILE_READ_DATA, |o| if let Object::Reply(r) = o { Some(r) } else { None })?;
                let Some(value) = reply.value() else { return Ok(Status::PENDING) };
                write(target, value)?;
                DONE
            }
            NyuQueryWindowOwner => {
                let [window, target] = self.arguments()?;
                write(target, [0u32; 2])?;
                write(target, desktop::owner_of(&self.caller()?, window as u32).ok_or(Status::INVALID_HANDLE)?)?;
                DONE
            }
            NyuAcceptFiles => {
                let [window, on] = self.arguments()?;
                let process = self.process();
                desktop::accept_files(process.id, window as u32, on as u32 != 0, process.token.is_admin())?;
                DONE
            }
            NyuQueryDrop => {
                let process = self.process();
                write(self.argument(1)?, desktop::over_files(process.id, process.token.is_admin())?)?;
                DONE
            }
            NyuDropFiles => {
                job::forbids(self.process(), NO_HANDLES)?;
                let [target, buffer, length, allowed] = self.arguments()?;
                check_memory()?;
                write(target, 0u64)?;
                if !matches!(allowed as u32, 1..=3) {
                    return Err(Status::INVALID_PARAMETER);
                }
                let data = desktop::Data::new(length as u32 as usize, |bytes| user::read_bytes(buffer, bytes))?;
                let process = self.process();
                let reply = desktop::give_files(process.id, process.token.is_admin(), allowed as u32, data)?;
                self.create(target, (SYNCHRONIZE | FILE_READ_DATA).into(), Object::Reply(reply), 0)
            }
            NtOpenProcess => {
                let [target, access, attributes, id] = self.arguments()?;
                let inherit = check_unnamed(attributes)? & OBJ_INHERIT != 0;
                let [id, thread]: [u64; 2] = read(id)?;
                check_memory()?;
                write(target, 0u64)?;
                if id == 0 || thread != 0 {
                    return Err(Status::INVALID_CID);
                }
                let (process, most) = inspect::find(self.process(), id)?;
                let object = Object::Process(process);
                let access = if access as u32 & MAXIMUM_ALLOWED != 0 { most } else { object.access(access as u32)? };
                if access & !most != 0 {
                    return Err(Status::ACCESS_DENIED);
                }
                self.give_as(self.process(), target, object, access, inherit)
            }
            NtSuspendProcess => {
                let [handle] = self.arguments()?;
                inspect::suspend(&self.get_process(handle, PROCESS_SUSPEND_RESUME)?)?;
                DONE
            }
            NtResumeProcess => {
                let [handle] = self.arguments()?;
                let process = self.get_process(handle, PROCESS_SUSPEND_RESUME)?;
                if shield::is_halted(process.id) {
                    return Err(Status::ACCESS_DENIED);
                }
                inspect::resume(&process);
                DONE
            }
            NtSetInformationProcess => {
                let [handle, class, buffer, length] = self.arguments()?;
                let process = self.get_process(handle, PROCESS_SET_INFORMATION)?;
                match (class as u32, length as u32) {
                    (PROCESS_PRIORITY_CLASS, 2) => {
                        let [_, class]: [u8; 2] = read(buffer)?;
                        let new = CLASSES.into_iter().find(|new| new.0 == class).ok_or(Status::INVALID_PARAMETER)?;
                        // Echtzeit verdrängt alles andere, deshalb nur mit Erlaubnis.
                        if new.1 >= REALTIME && !self.process().token.has(SE_INCREASE_BASE_PRIORITY) {
                            return Err(Status::PRIVILEGE_NOT_HELD);
                        }
                        process.set_priority(new);
                    }
                    (PROCESS_MITIGATION_POLICY, 8) if process.id != self.process().id => return Err(Status::ACCESS_DENIED),
                    (PROCESS_MITIGATION_POLICY, 8) => {
                        let [policy, flags]: [u32; 2] = read(buffer)?;
                        process.rules.set(policy, flags)?;
                    }
                    (PROCESS_AFFINITY_MASK, 8) => {
                        let mask: u64 = read(buffer)?;
                        if mask == 0 || mask & !scheduler::online() != 0 {
                            return Err(Status::INVALID_PARAMETER);
                        }
                        // Erst merken, dann ändern: So trifft es auch Threads, die gerade entstehen.
                        process.affinity.store(mask, Relaxed);
                        scheduler::set_affinity(|thread| Arc::ptr_eq(&thread.process, &process), mask);
                    }
                    (PROCESS_PRIORITY_CLASS | PROCESS_AFFINITY_MASK | PROCESS_MITIGATION_POLICY, _) => return Err(Status::INFO_LENGTH_MISMATCH),
                    _ => return Err(Status::NOT_IMPLEMENTED),
                }
                DONE
            }
            NyuOpenProgram => {
                let [target, access, id] = self.arguments()?;
                check_memory()?;
                write(target, 0u64)?;
                // Nur ansehen. Speicher, Threads und Handles des anderen bleiben tabu, auch beim selben Programm.
                if access as u32 & !PROCESS_QUERY_LIMITED != 0 {
                    return Err(Status::ACCESS_DENIED);
                }
                let mut found = None;
                scheduler::visit_programs(|thread| if thread.process.id == id as u32 && found.is_none() {
                    found = Some(thread.process.clone());
                });
                // Ob es ein fremder ist oder keiner, geht niemanden etwas an.
                let found = found.filter(|found| found.id == self.process().id || found.program.is_same(&self.process().program));
                let object = Object::Process(found.ok_or(Status::ACCESS_DENIED)?);
                self.give(self.process(), target, object, PROCESS_QUERY_LIMITED)
            }
            NyuGetClipboard => {
                job::forbids(self.process(), NO_READ_CLIPBOARD)?;
                self.check_clipboard()?;
                let [text, units, more, bytes, info] = self.arguments()?;
                clipboard::get(self.process().id, (text, units), (more, bytes), info)?;
                DONE
            }
            _ => Err(Status::INVALID_SYSTEM_SERVICE),
        }
    }

    /// Aufrufe, deren erster Parameter ein Fenster ist
    fn window(&self, number: u32) -> Outcome {
        let process = self.process().id;
        let window = self.argument(1)? as u32;
        match number {
            NtUserDestroyWindow => desktop::destroy(self.thread.id, process, window)?,
            NtUserSetWindowPos => {
                let [_, frame, flags] = self.arguments()?;
                let flags = flags as u32;
                let frame = if flags & (window::SET_PLACE | window::SET_SIZE) != 0 { read_sides(frame)? } else { [0; 4] };
                check_memory()?;
                match desktop::set_position(process, window, frame, flags) {
                    Err(Status::ACCESS_DENIED) if flags == window::SET_ACTIVE => desktop::hand_over(&self.caller()?, window)?,
                    done => done?,
                }
            }
            NtUserSetWindowText => {
                let title = read_title(self.argument(2)?)?;
                desktop::set_title(process, window, title)?;
            }
            NtUserPresent => {
                let [_, area, pixels, stride] = self.arguments()?;
                let [left, top, right, bottom] = read_sides(area)?;
                desktop::present(process, self.caller().ok().as_ref(), window, Rect::new(left, top, right, bottom), |x, y, row| {
                    let skip = (y as u64).wrapping_mul(u64::from(stride as u32)).wrapping_add(x as u64);
                    // Jeder Wert ist als Farbe gültig, deshalb darf das Programm direkt hinein.
                    let bytes = unsafe { core::slice::from_raw_parts_mut(row.as_mut_ptr().cast(), 4 * row.len()) };
                    user::read_bytes(pixels.wrapping_add(skip.wrapping_mul(4)), bytes)
                })?;
            }
            NtUserGetWindowInfo => write(self.argument(2)?, desktop::window_info(process, self.caller().ok().as_ref(), window)?)?,
            NtUserSetCursor => desktop::set_cursor(process, window, self.argument(2)? as u32)?,
            NtUserSetCapture => desktop::set_capture(process, window)?,
            NyuSetWindowIcon => {
                let mut icon = Vec::new();
                let [_, pixels, side] = self.arguments()?;
                if pixels != 0 {
                    let side = side as u32;
                    if side == 0 || side > window::ICON_MOST {
                        return Err(Status::INVALID_PARAMETER);
                    }
                    check_memory()?;
                    let count = (side * side) as usize;
                    icon.try_reserve_exact(count).map_err(|_| Status::NO_MEMORY)?;
                    icon.resize(count, 0u32);
                    // Jeder Wert ist als Farbe gültig, deshalb darf das Programm direkt hinein.
                    user::read_bytes(pixels, unsafe { core::slice::from_raw_parts_mut(icon.as_mut_ptr().cast(), 4 * count) })?;
                }
                desktop::set_icon(process, window, icon)?;
            }
            NyuDragWindow => desktop::drag(process, window, self.argument(2)? as u32)?,
            NyuSetWindowOpacity => {
                let [_, alpha, key] = self.arguments()?;
                desktop::set_opacity(process, window, alpha as u32, key as u32)?;
            }
            NyuBackdrop => {
                let [_, action, area, result] = self.arguments()?;
                let action = action as u32;
                if action == window::BACKDROP_BE && !crate::shell::draws_desktop(process) {
                    return Err(Status::ACCESS_DENIED);
                }
                let [left, top, right, bottom] = if action == window::BACKDROP_LIGHT { read_sides(area)? } else { [0; 4] };
                check_memory()?;
                write(result, 0u32)?;
                write(result, desktop::backdrop(process, window, action, Rect::new(left, top, right, bottom))?)?;
            }
            NyuCaret => {
                let line = self.argument(2)?;
                desktop::set_caret(process, window, if line == 0 { None } else { Some(read_sides(line)?) })?;
            }
            NyuMarkWindow => {
                let [_, what, value, old] = self.arguments()?;
                write(old, 0u32)?;
                write(old, desktop::capture::mark(process, window, what as u32, value as u32)?)?;
            }
            NyuSetCarried => {
                let [_, pixels, size] = self.arguments()?;
                let (image, corner) = if pixels == 0 { (None, (0, 0)) } else {
                    let [width, height, x, y] = read_sides(size)?;
                    desktop::may_carry(process, window, (width, height))?;
                    crate::process::check_room(4 * width as usize * height as usize)?;
                    let mut image = grafik::Surface::new(width, height, 0).ok_or(Status::NO_MEMORY)?;
                    for y in 0..height {
                        let row = grafik::Pixels::row(&mut image, y);
                        // Jeder Wert ist als Farbe gültig, deshalb darf das Programm direkt hinein.
                        let bytes = unsafe { core::slice::from_raw_parts_mut(row.as_mut_ptr().cast(), 4 * row.len()) };
                        user::read_bytes(pixels.wrapping_add(4 * y as u64 * width as u64), bytes)?;
                    }
                    (Some(image), (x, y))
                };
                desktop::set_carried(process, window, image, corner)?;
            }
            _ => return Err(Status::INVALID_SYSTEM_SERVICE),
        }
        DONE
    }

    /// Siehe `NyuCapture`.
    fn capture(&self) -> Outcome {
        let [action, screen, pixels, count, result] = self.arguments()?;
        // Wer den Bildschirm sieht, sieht auch Nachrichten und Kennwörter. Das darf bisher nur dieses eine Programm.
        if self.process().token.is_confined() || !firewall::is_shooter(self.process()) {
            return Err(Status::ACCESS_DENIED);
        }
        check_memory()?;
        let (action, screen) = (action as u32, screen as u32 as usize);
        match action {
            window::CAPTURE_TAKE | window::CAPTURE_PRESSED => {
                write(result, [0i32; 4])?;
                write(result, [desktop::capture::take(action == window::CAPTURE_PRESSED)? as i32, 0, 0, 0])?;
            }
            window::CAPTURE_READ | window::CAPTURE_POINTER => {
                let pointer = action == window::CAPTURE_POINTER;
                let area = desktop::capture::read(screen, pointer, 0, None)?;
                write(result, area)?;
                let (width, height) = (area[2] as u64, area[3] as u64);
                if count == 0 {
                    return DONE;
                }
                if count < width * height {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                let mut row = Vec::new();
                for y in 0..height {
                    // Zwischen zwei Zeilen darf der Schreibtisch weiterarbeiten.
                    if desktop::capture::read(screen, pointer, y as i32, Some(&mut row))? != area {
                        return Err(Status::NO_MORE_ENTRIES);
                    }
                    let bytes = unsafe { core::slice::from_raw_parts(row.as_ptr().cast(), 4 * row.len()) };
                    user::write_bytes(pixels.wrapping_add(4 * y * width), bytes)?;
                }
            }
            window::CAPTURE_FORGET => desktop::capture::forget(),
            _ => return Err(Status::INVALID_PARAMETER),
        }
        DONE
    }

    /// Legt ein neues Objekt mit Handle an. `flags` stammt aus OBJECT_ATTRIBUTES.
    fn create(&self, target: u64, access: u64, object: Object, flags: u32) -> Outcome {
        check_memory()?;
        let access = object.access_to_new(access as u32)?;
        self.give_as(self.process(), target, object, access, flags & OBJ_INHERIT != 0)
    }

    /// Ein vorhandenes Objekt, an dem er vielleicht nichts ändern darf
    fn create_found(&self, target: u64, access: u64, (object, may_change): (Object, bool), flags: u32) -> Outcome {
        check_memory()?;
        let access = if may_change { object.access(access as u32)? } else { object.access_to_look(access as u32)? };
        self.give_as(self.process(), target, object, access, flags & OBJ_INHERIT != 0)
    }

    /// Wie `create`, das Objekt darf aber einen Namen haben und dann schon da sein.
    fn create_shared(&self, target: u64, access: u64, attributes: u64, object: Object) -> Outcome {
        let mut name = [0; MAX_PATH];
        let (name, flags) = self.object_name(attributes, &mut name)?;
        self.create_named(target, access, name, flags, object)
    }
    fn create_named(&self, target: u64, access: u64, name: Option<&[u16]>, flags: u32, object: Object) -> Outcome {
        let Some(name) = name else {
            return self.create(target, access, object, flags);
        };
        if name.is_empty() {
            return Err(Status::OBJECT_PATH_SYNTAX_BAD);
        }
        check_memory()?;
        object::check_folder(name, true, &*self.who()?)?;
        let Some(found) = object::add_named(name, &object, &*self.who()?)? else {
            return self.create(target, access, object, flags);
        };
        if flags & OBJ_OPENIF == 0 {
            return Err(Status::OBJECT_NAME_COLLISION);
        }
        if core::mem::discriminant(&found.0) != core::mem::discriminant(&object) {
            return Err(Status::OBJECT_TYPE_MISMATCH);
        }
        self.create_found(target, access, found, flags).map(|_| Status::OBJECT_NAME_EXISTS)
    }
    /// Ordner oder Verweis unter einem Namen
    fn create_name(&self, number: u32) -> Outcome {
        let [target, access, attributes] = self.arguments()?;
        let mut name = [0; MAX_PATH];
        let (name, flags) = self.object_name(attributes, &mut name)?;
        check_memory()?;
        let object = if number == NtCreateDirectoryObject {
            let path = name.map_or(Vec::new(), |name| name.iter().copied().chain([u16::from(b'\\')]).collect());
            // Ohne Namen käme man darin nirgends hin, und leer stünde es für den gemeinsamen.
            if path.is_empty() {
                return Err(Status::NOT_SUPPORTED);
            }
            Object::Folder(Arc::new(object::Folder { path }))
        } else {
            let mut text = [0; MAX_PATH];
            let text = read_text(self.argument(4)?, &mut text)?;
            if text.is_empty() {
                return Err(Status::INVALID_PARAMETER);
            }
            Object::Link(Arc::new(object::Link { target: text.to_vec() }))
        };
        self.create_named(target, access, name, flags, object)
    }
    fn read_link(&self) -> Outcome {
        let [handle, target, needed] = self.arguments()?;
        let link = self.get(handle, SYMBOLIC_LINK_QUERY, |o| if let Object::Link(link) = o { Some(link) } else { None })?;
        let [lengths, place]: [u64; 2] = read(target)?;
        let length = 2 * link.target.len();
        if needed != 0 {
            write(needed, length as u32)?;
        }
        let room = usize::from((lengths >> 16) as u16);
        if room < length {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        for (at, unit) in link.target.iter().chain([&0]).enumerate().take(room / 2) {
            write(place.wrapping_add(2 * at as u64), *unit)?;
        }
        write(target, length as u16)?;
        DONE
    }
    /// Erst die Paare aus Name und Art, ein leeres dahinter, dann die Texte
    fn list_names(&self) -> Outcome {
        const PAIR: usize = 32;
        /// Mehr kommt auf einmal nie, den Rest holt der nächste Aufruf.
        const MOST: usize = 64 * 1024;
        let [handle, buffer, length, single, restart, context, needed] = self.arguments()?;
        let folder = self.get(handle, DIRECTORY_QUERY, |o| if let Object::Folder(folder) = o { Some(folder) } else { None })?;
        let (room, first) = ((length as u32 as usize).min(MOST), if restart as u8 != 0 { 0 } else { read::<u32>(context)? });
        let who = self.who()?;
        let single = single as u8 != 0;
        let (mut found, mut used, mut at, mut more) = (Vec::new(), PAIR, first, 0);
        check_memory()?;
        object::list(&folder, at, &who, |name, kind| {
            let kind: Vec<u16> = kind.encode_utf16().collect();
            let size = PAIR + 2 * (name.len() + kind.len() + 2);
            if used + size > room {
                more = used + size;
                return false;
            }
            (used, at) = (used + size, at + 1);
            found.push([name.to_vec(), kind]);
            !single
        });
        // Wer nur einen Eintrag will, erfährt, wie viel Platz er braucht.
        if single && more > 0 {
            if needed != 0 {
                write(needed, more as u32)?;
            }
            return Err(Status::BUFFER_TOO_SMALL);
        }
        if found.is_empty() && more == 0 {
            return Err(Status::NO_MORE_ENTRIES);
        }
        if room < PAIR {
            return Ok(Status::MORE_ENTRIES);
        }
        let mut text = buffer.wrapping_add((PAIR * (found.len() + 1)) as u64);
        for (index, pair) in found.iter().enumerate() {
            for (half, units) in pair.iter().enumerate() {
                let (size, place) = (2 * units.len() as u64, buffer.wrapping_add((PAIR * index + 16 * half) as u64));
                write(place, [size | (size + 2) << 16, text])?;
                let bytes: Vec<u8> = units.iter().chain([&0]).flat_map(|unit| unit.to_le_bytes()).collect();
                user::write_bytes(text, &bytes)?;
                text = text.wrapping_add(size + 2);
            }
        }
        write(buffer.wrapping_add((PAIR * found.len()) as u64), [0u64; 4])?;
        write(context, at)?;
        if needed != 0 {
            write(needed, used as u32)?;
        }
        if more > 0 { Ok(Status::MORE_ENTRIES) } else { DONE }
    }
    fn query_state(&self, number: u32) -> Outcome {
        let [handle, class, buffer, length, needed] = self.arguments()?;
        if class as u32 != 0 {
            return Err(Status::INVALID_INFO_CLASS);
        }
        let size = if number == NtQueryTimer { 16 } else { 8 };
        if length as u32 != size {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        const LOOK: u32 = 1; // EVENT_QUERY_STATE und so weiter, überall dasselbe
        let values = self.get(handle, LOOK, |object| Some(match (number, object) {
            (NtQueryEvent, Object::Event(event)) => [(!event.is_manual()).into(), event.count().min(1), 0, 0],
            (NtQuerySemaphore, Object::Semaphore(event)) => [event.count(), event.limit(), 0, 0],
            (NtQueryMutant, Object::Mutant(mutant)) => {
                let (count, abandoned) = mutant.state();
                [count as u32, u32::from(mutant.is_held_by(&self.thread)) | u32::from(abandoned) << 8, 0, 0]
            }
            (NtQueryTimer, Object::Timer(timer)) => {
                let left = timer.left() as u64;
                [left as u32, (left >> 32) as u32, timer.over.count().min(1), 0]
            }
            _ => return None,
        }))?;
        let bytes = values.map(u32::to_le_bytes);
        user::write_bytes(buffer, &bytes.as_flattened()[..size as usize])?;
        if needed != 0 {
            write(needed, size)?;
        }
        DONE
    }
    /// Der Mutex dahinter, wenn er diesem Thread gehört
    fn held<'a>(&self, object: &'a Object) -> Option<&'a Arc<Mutant>> {
        match object {
            Object::Mutant(mutant) if mutant.is_held_by(&self.thread) => Some(mutant),
            _ => None,
        }
    }
    /// Das Warten war erfolgreich. Liefert, ob es ein verlassener Mutex war.
    fn took(&self, object: &Object) -> bool {
        matches!(object, Object::Mutant(mutant) if mutant.take(&self.thread))
    }

    fn query_system(&self) -> Outcome {
        let [class, buffer, length, needed] = self.arguments()?;
        let length = length as u32;
        let mut bytes = [0u8; 256];
        let size = match class as u32 {
            SYSTEM_MEMORY => {
                let memory = [frames::all_pages(), frames::user_pages()].map(|pages| (pages as u64 * PAGE).to_le_bytes());
                bytes[..16].copy_from_slice(memory.as_flattened());
                16
            }
            SYSTEM_RANDOM if (1..=256).contains(&length) => {
                bytes.chunks_mut(8).for_each(|part| part.copy_from_slice(&random::next().to_le_bytes()));
                length
            }
            SYSTEM_RANDOM => return Err(Status::INFO_LENGTH_MISMATCH),
            SYSTEM_FIRMWARE => {
                check_memory()?;
                if length < 16 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let question = read::<[u32; 3]>(buffer)?;
                let answer = inspect::tables(question)?;
                if (length as usize) < answer.len() {
                    // Der Kopf sagt, wie viel es wäre.
                    if needed != 0 {
                        write(needed, answer.len() as u32)?;
                    }
                    user::write_bytes(buffer, &answer[..16])?;
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                return self.hand_over(&answer, buffer, length, needed);
            }
            SYSTEM_NETWORK_HISTORY => {
                self.may_change(NO_PARAMETERS)?;
                check_memory()?;
                return self.hand_over(&history::query(self.process())?, buffer, length, needed);
            }
            class => {
                check_memory()?;
                let answer = inspect::system(self.process(), class, buffer).ok_or(Status::INVALID_INFO_CLASS)?;
                return self.hand_over(&answer, buffer, length, needed);
            }
        };
        if needed != 0 {
            write(needed, size)?;
        }
        if length < size {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        user::write_bytes(buffer, &bytes[..size as usize])?;
        DONE
    }

    /// Gibt eine Antwort weiter und sagt, wie lang sie ist.
    fn hand_over(&self, answer: &[u8], buffer: u64, length: u32, needed: u64) -> Outcome {
        if needed != 0 {
            write(needed, answer.len() as u32)?;
        }
        if (length as usize) < answer.len() {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        if !answer.is_empty() {
            user::write_bytes(buffer, answer)?;
        }
        DONE
    }
    /// Prozess, in dessen Speicher der Aufrufer hineinsehen darf. Bei einem fremden reicht Ansehen dafür nicht.
    fn get_memory_of(&self, handle: u64) -> Result<Arc<Process>, Status> {
        let (process, granted) = self.get_process_granted(handle, 0)?;
        match inspect::may_map(self.process(), &process, granted) {
            true => Ok(process),
            false => Err(Status::ACCESS_DENIED),
        }
    }

    /// Liest aus dem Speicher eines anderen Prozesses, soweit der dort selbst lesen dürfte.
    fn read_other(&self) -> Outcome {
        let [handle, address, buffer, size, count] = self.arguments()?;
        let process = self.get_process(handle, PROCESS_VM_READ).or_else(|status| self.tell_done((0, status), count).and(Err(status)))?;
        let result = self.in_parts(address, buffer, size, |done, part| {
            // Nach dem Ende ist dort nichts mehr. Die Sperre geht wieder auf, bevor in den eigenen Speicher geschrieben wird.
            let found = process.space.lock().as_mut().map_or(0, |space| space.get(address + done, part).map_or(0, |()| part.len()));
            // Wie bei Windows kommt ein Stück ganz an oder gar nicht.
            user::write_bytes(buffer + done, &part[..found]).map_or(0, |()| found)
        });
        self.tell_done(result, count)
    }
    /// Schreibt in den Speicher eines anderen Prozesses, soweit der dort selbst schreiben dürfte. In Code nur, wer dort auch die
    /// Rechte ändern darf, denn damit käme er genauso hinein.
    fn write_other(&self) -> Outcome {
        let [handle, address, buffer, size, count] = self.arguments()?;
        let (process, granted) = self.get_process_granted(handle, PROCESS_VM_WRITE)
            .or_else(|status| self.tell_done((0, status), count).and(Err(status)))?;
        let code = granted & PROCESS_VM_OPERATION != 0 && self.thread.may_make_code();
        if process.space.lock().is_none() {
            return Err(Status::PROCESS_IS_TERMINATING);
        }
        let result = self.in_parts(address, buffer, size, |done, part| {
            // Erst lesen, dann als Eingriff vermerken: Was bis dahin in den eigenen Speicher kam, zählt schon mit.
            match user::read_bytes(buffer + done, part).and_then(|()| inspect::touch(self.process(), &process)) {
                Ok(()) => process.space.lock().as_mut().map_or(0, |space| space.put_some(address + done, part, code)),
                Err(_) => 0,
            }
        });
        self.tell_done(result, count)
    }
    /// Teilt einen langen Weg in Stücke. `work` bekommt die Stelle und einen Puffer im Kernel und sagt, wie viel davon klappte.
    fn in_parts(&self, address: u64, buffer: u64, size: u64, mut work: impl FnMut(u64, &mut [u8]) -> usize) -> (u64, Status) {
        const PART: u64 = PIECE as u64;
        if size == 0 {
            return (0, Status::SUCCESS);
        }
        if [address, buffer].iter().any(|start| start.checked_add(size).is_none_or(|end| end > user::END)) {
            return (0, Status::ACCESS_VIOLATION);
        }
        let mut part = match check_memory().and_then(|()| piece()) {
            Ok(part) => part,
            Err(status) => return (0, status),
        };
        part.resize(size.min(PART) as usize, 0);
        let mut done = 0;
        while done < size {
            if self.thread.is_ending() {
                return (done, Status::PROCESS_IS_TERMINATING);
            }
            let wanted = (size - done).min(PART) as usize;
            let worked = work(done, &mut part[..wanted]);
            done += worked as u64;
            if worked < wanted {
                return (done, Status::PARTIAL_COPY);
            }
        }
        (done, Status::SUCCESS)
    }
    fn tell_done(&self, (done, status): (u64, Status), count: u64) -> Outcome {
        if count != 0 {
            write(count, done)?;
        }
        match status {
            Status::SUCCESS => DONE,
            status => Err(status),
        }
    }

    /// Wessen Fenster darf er außer den eigenen erreichen?
    fn caller(&self) -> Result<desktop::Caller<'_>, Status> {
        let program = job::forbids(self.process(), NO_HANDLES).is_ok().then(|| &*self.process().program);
        let desk = self.thread.desk().ok_or(Status::OBJECT_NAME_NOT_FOUND)?.0;
        Ok(desktop::Caller { process: self.process().id, parent: self.process().parent, program, desk, level: self.process().token.level() })
    }
    fn get_job(&self, handle: u64, access: u32) -> Result<Arc<Job>, Status> {
        self.get(handle, access, |o| if let Object::Job(job) = o { Some(job.0.clone()) } else { None })
    }
    fn query_job(&self) -> Outcome {
        let [handle, class, buffer, length, needed] = self.arguments()?;
        // Ohne Handle ist der eigene Job gemeint.
        let job = match handle {
            0 => job::of(self.process()).ok_or(Status::ACCESS_DENIED)?,
            _ => self.get_job(handle, JOB_QUERY)?,
        };
        let size = match class as u32 {
            BASIC_ACCOUNTING => 48,
            BASIC_LIMITS => 64,
            SURFACE => 4,
            ACCOUNTING_AND_IO => 96,
            EXTENDED_LIMITS => 144,
            // Der Port lässt sich nur setzen. Eine falsche Länge fällt trotzdem zuerst auf.
            PORT => 16,
            PROCESS_LIST => {
                check_memory()?;
                // So viele, wie hineinpassen, davor wie viele es gibt und wie viele da stehen
                let all = job.processes();
                let room = (length as u32 as usize).checked_sub(16).ok_or(Status::INFO_LENGTH_MISMATCH)? / 8;
                let shown = all.len().min(room);
                write(buffer, [all.len() as u32, shown as u32])?;
                for (i, &id) in all.iter().take(shown).enumerate() {
                    write(buffer.wrapping_add(8 + 8 * i as u64), u64::from(id))?;
                }
                if needed != 0 {
                    write(needed, 8 + 8 * shown as u32)?;
                }
                return if shown < all.len() { Err(Status::BUFFER_OVERFLOW) } else { DONE };
            }
            _ => return Err(Status::INVALID_INFO_CLASS),
        };
        if length as u32 != size {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let mut answer = [0u64; 18];
        match class as u32 {
            PORT => return Err(Status::INVALID_INFO_CLASS),
            SURFACE => answer[0] = job.surface().into(),
            BASIC_ACCOUNTING | ACCOUNTING_AND_IO => {
                check_memory()?;
                answer[..12].copy_from_slice(&job.accounting());
            }
            _ => {
                let (limits, bounds) = job.limits();
                answer[2] = limits.flags.into();
                answer[5] = limits.active.into();
                answer[7] = u64::from(limits.class) | u64::from(limits.scheduling) << 32;
                answer[14..16].copy_from_slice(&bounds);
                answer[16..].copy_from_slice(&job.peaks());
            }
        }
        let bytes: Vec<u8> = answer.iter().flat_map(|value| value.to_le_bytes()).take(size as usize).collect();
        self.hand_over(&bytes, buffer, size, needed)
    }
    fn set_job(&self) -> Outcome {
        let [handle, class, buffer, length] = self.arguments()?;
        let (class, length) = (class as u32, length as u32);
        let job = self.get_job(handle, JOB_SET)?;
        let wanted = match class {
            BASIC_LIMITS => 64,
            SURFACE => 4,
            PORT => 16,
            EXTENDED_LIMITS => 144,
            _ => return Err(Status::INVALID_INFO_CLASS),
        };
        if length != wanted {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        check_memory()?;
        match class {
            SURFACE => job.set_surface(read(buffer)?)?,
            PORT => {
                let [key, port]: [u64; 2] = read(buffer)?;
                job.set_port(if port == 0 { None } else { Some((self.get_completion(port)?, key)) })?;
            }
            _ => {
                let [_, _, flags, least, most, active, _, class_and_more]: [u64; 8] = read(buffer)?;
                // Die Grenzen für Speicher und Verlassen kennt nur die längere Angabe.
                if class == BASIC_LIMITS && flags as u32 & !0xff != 0 {
                    return Err(Status::INVALID_PARAMETER);
                }
                // Ein Arbeitsspeicher ohne Größe
                if flags & 1 != 0 && (least == 0 || most < least) {
                    return Err(Status::INVALID_PARAMETER);
                }
                let bounds = if class == EXTENDED_LIMITS { Some(read::<[u64; 2]>(buffer.wrapping_add(112))?) } else { None };
                let limits = Limits { flags: flags as u32, active: active as u32, class: class_and_more as u32, scheduling: 0 };
                // Echtzeit verdrängt alles andere, deshalb nur mit Erlaubnis.
                if limits.flags & PRIORITY_CLASS != 0 && limits.class == 0x100 && !self.process().token.has(SE_INCREASE_BASE_PRIORITY) {
                    return Err(Status::PRIVILEGE_NOT_HELD);
                }
                job.set_limits(limits, bounds)?;
            }
        }
        DONE
    }

    fn get_completion(&self, handle: u64) -> Result<Arc<Completion>, Status> {
        self.get(handle, IO_COMPLETION_MODIFY_STATE, |o| {
            if let Object::Completion(c) = o { Some(c) } else { None }
        })
    }

    fn wait_several(&self) -> Outcome {
        let [count, handles, kind, _alertable, timeout] = self.arguments()?;
        let count = count as u32 as usize;
        // 0 = alle, 1 = eines, dazu unser eigener Wert für "eines oder eine Nachricht"
        let messages = kind as u32 == nt::window::WAIT_ANY_OR_MESSAGE;
        if !(usize::from(!messages)..=MAXIMUM_WAIT_OBJECTS).contains(&count) || kind as u32 > 1 && !messages {
            return Err(Status::INVALID_PARAMETER_MIX);
        }
        let all = kind as u32 == 0;
        let deadline = if timeout == 0 { FOREVER } else { deadline(read(timeout)?) };
        // Die Kopien halten die Objekte am Leben, bis das Warten vorbei ist. Alles liegt auf dem Stapel, sonst könnten
        // viele wartende Threads den letzten Speicher des Kernels verbrauchen.
        let mut objects = [const { Object::Null }; MAXIMUM_WAIT_OBJECTS];
        let objects = &mut objects[..count];
        for (i, object) in objects.iter_mut().enumerate() {
            let handle = read(handles.wrapping_add(8 * i as u64))?;
            // Auf sich selbst wartet man hier nicht, auch nicht für immer.
            if matches!(handle, CURRENT_PROCESS | CURRENT_THREAD | CURRENT_PROCESS_TOKEN | CURRENT_THREAD_TOKEN | EFFECTIVE_TOKEN) {
                return Err(Status::INVALID_HANDLE);
            }
            *object = self.get(handle, SYNCHRONIZE, Some)?;
        }
        let objects = &*objects;
        let mutants = objects.iter().filter(|object| matches!(object, Object::Mutant(_))).count();
        if mutants > 0 {
            Mutant::prepare(&self.thread, mutants)?;
        }
        // Dasselbe Objekt doppelt: Bei "alle" wie Windows ablehnen, sonst zählt das erste.
        let mut events: [&Event; MAXIMUM_WAIT_OBJECTS + 1] = [&self.thread.messages.ready; MAXIMUM_WAIT_OBJECTS + 1];
        let mut places = [0u32; MAXIMUM_WAIT_OBJECTS + 1];
        let mut used = 0;
        // Mutexe, die ihm schon gehören, bekommt er ohne zu warten.
        let mut held: Option<usize> = None;
        for (i, object) in objects.iter().enumerate() {
            let event = object.event().ok_or(Status::OBJECT_TYPE_MISMATCH)?;
            if !all && held.is_some() || self.held(object).is_some() {
                if all && objects[..i].iter().any(|other| other.event().is_some_and(|e| core::ptr::eq(e, event))) {
                    return Err(Status::INVALID_PARAMETER_MIX);
                }
                held = held.or(Some(i));
                continue;
            }
            if !events[..used].iter().any(|other| core::ptr::eq(*other, event)) {
                (events[used], places[used]) = (event, i as u32);
                used += 1;
            } else if all {
                return Err(Status::INVALID_PARAMETER_MIX);
            }
        }
        if messages && held.is_none() {
            (events[used], places[used]) = (&self.thread.messages.ready, count as u32);
            used += 1;
        }
        let deadline = if !all && held.is_some() { 0 } else { deadline };
        match scheduler::wait_several(&events[..used], all, deadline) {
            Some(_) if all => {
                let mut abandoned = false;
                for object in objects {
                    match self.held(object) {
                        Some(mutant) => mutant.again()?,
                        None => abandoned |= self.took(object),
                    }
                }
                Ok(if abandoned { Status::ABANDONED } else { Status::SUCCESS })
            }
            Some(index) => {
                let place = places[index];
                let abandoned = objects.get(place as usize).is_some_and(|object| self.took(object));
                Ok(Status(if abandoned { Status::ABANDONED.0 + place } else { place }))
            }
            None => match held.filter(|_| !all) {
                Some(place) => {
                    self.held(&objects[place]).map_or(Ok(()), |mutant| mutant.again())?;
                    Ok(Status(place as u32))
                }
                None => Ok(Status::TIMEOUT),
            },
        }
    }

    fn query_memory(&self) -> Outcome {
        let [handle, address, class, buffer, length, needed] = self.arguments()?;
        match class as u32 {
            0 => {}
            MEMORY_WORKING_SET_EX => return self.query_resident(handle, buffer, length, needed),
            _ => return Err(Status::INVALID_INFO_CLASS),
        }
        if address >= user::END {
            return Err(Status::INVALID_PARAMETER);
        }
        if length < 48 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let process = self.get_memory_of(handle)?;
        let region = process.space.lock().as_ref().ok_or(Status::PROCESS_IS_TERMINATING)?
            .query(address);
        let (state, kind, first) = match region.state {
            State::Free => (MEM_FREE, 0, 0),
            State::Committed if region.image => (MEM_COMMIT, MEM_IMAGE, PAGE_EXECUTE_WRITECOPY),
            State::Reserved if region.image => (MEM_RESERVE, MEM_IMAGE, PAGE_EXECUTE_WRITECOPY),
            _ if region.mapped => (MEM_COMMIT, MEM_MAPPED, PAGE_READWRITE),
            State::Reserved if region.vacant => (MEM_RESERVE, MEM_PRIVATE, PAGE_NOACCESS),
            State::Reserved => (MEM_RESERVE, MEM_PRIVATE, PAGE_READWRITE),
            State::Committed => (MEM_COMMIT, MEM_PRIVATE, PAGE_READWRITE),
        };
        let protection = match region.state {
            State::Free => PAGE_NOACCESS,
            _ => region.rights.map_or(0, protection_of),
        };
        write(buffer, [region.start, region.base, first.into(), region.end - region.start,
            u64::from(state) | u64::from(protection) << 32, kind.into()])?;
        if needed != 0 {
            write(needed, 48u64)?;
        }
        DONE
    }

    /// Zu jeder Adresse in der Liste: Liegt ihre Seite im Speicher? Chrome zählt so, was es belegt.
    fn query_resident(&self, handle: u64, buffer: u64, length: u64, needed: u64) -> Outcome {
        const ENTRY: u64 = 16;
        const TOGETHER: u64 = 128;
        let count = length / ENTRY;
        if count == 0 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let process = self.get_memory_of(handle)?;
        for from in (0..count).step_by(TOGETHER as usize) {
            let place = buffer.checked_add(from * ENTRY).ok_or(Status::ACCESS_VIOLATION)?;
            let mut list = [0; (TOGETHER * ENTRY) as usize];
            let list = &mut list[..((count - from).min(TOGETHER) * ENTRY) as usize];
            user::read_bytes(place, list)?;
            {
                let space = process.space.lock();
                let space = space.as_ref().ok_or(Status::PROCESS_IS_TERMINATING)?;
                for entry in list.chunks_exact_mut(ENTRY as usize) {
                    let address = u64::from_le_bytes(entry[..8].try_into().unwrap());
                    let about = match space.resident(address) {
                        None | Some((Rights::Nothing | Rights::Guard, _)) => 0,
                        // Da, von wie vielen benutzt, Rechte, gemeinsam
                        Some((rights, shared)) => 1 | u64::from(protection_of(rights)) << 4 | if shared { 1 << 1 | 1 << 15 } else { 0 },
                    };
                    entry[8..].copy_from_slice(&about.to_le_bytes());
                }
            }
            user::write_bytes(place, list)?;
        }
        if needed != 0 {
            write(needed, count * ENTRY)?;
        }
        DONE
    }

    /// Einträge eines Ordners. Die Lesestelle ist die Nummer, ab der es weitergeht, und davor kommen `.` und `..`, außer ganz oben.
    fn list_directory(&self) -> Outcome {
        let [handle, event, routine, _context, result, buffer, length, class, single, pattern,
            restart] = self.arguments()?;
        if event != 0 || routine != 0 || pattern != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        let class = class as u32;
        let start = name_start(class)?;
        if let Some((file, granted)) = self.get_share(handle)? {
            if granted & FILE_READ_DATA == 0 {
                return Err(Status::ACCESS_DENIED);
            }
            return self.list_share(&file, class, [result, buffer, length, single], restart as u8 != 0);
        }
        let file = self.get_file(handle, FILE_READ_DATA)?;
        if !file.is_directory() {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut position = file.position.lock();
        if restart as u8 != 0 {
            *position = 0;
        }
        write(result, [0u64; 2])?;
        let length = u64::from(length as u32);
        let (mut too_long, mut used, mut last) = (false, 0u64, None);
        let mut outcome = Ok(());
        let first = *position;
        let mut visit = |name: &[u16], entry: fat::Entry, number: u64, next: u64| {
            let at = used.next_multiple_of(8);
            let end = at + (start + 2 * name.len()) as u64;
            if end > length {
                too_long = true;
                return true;
            }
            outcome = (|| {
                let mut head = [0u8; 104];
                let [created, accessed, written] = entry.times();
                for (i, time) in [created, accessed, written, written].into_iter().enumerate() {
                    head[8 + 8 * i..][..8].copy_from_slice(&time.to_le_bytes());
                }
                head[40..48].copy_from_slice(&u64::from(entry.size()).to_le_bytes());
                head[48..56].copy_from_slice(&u64::from(entry.size()).to_le_bytes());
                head[56..60].copy_from_slice(&entry.attributes().to_le_bytes());
                head[60..64].copy_from_slice(&(2 * name.len() as u32).to_le_bytes());
                let at = buffer.checked_add(at).ok_or(Status::ACCESS_VIOLATION)?;
                user::write_bytes(at, list_head(class, &mut head, number))?;
                for (i, &unit) in name.iter().enumerate() {
                    write(at + (start + 2 * i) as u64, unit)?;
                }
                if let Some(last) = last {
                    write(last, (at - last) as u32)?;
                }
                last = Some(at);
                Ok(())
            })();
            if outcome.is_err() {
                return true;
            }
            (used, *position) = (end, next);
            single as u8 != 0
        };
        let mut full = false;
        if !file.is_top() {
            for dots in first..DOTS {
                // `..` shows the same times as `.` here.
                full = full || visit(&[b'.'.into(); DOTS as usize][..dots as usize + 1], file.entry(), file.number(), dots + 1);
            }
        }
        if !full {
            file.list_from(first.saturating_sub(DOTS) as u32, |name, entry, index| visit(name.text(), entry, file.number_of(index), u64::from(index) + 1 + DOTS))?;
        }
        outcome?;
        if used == 0 {
            // Ein Eintrag, der nie passt, darf nicht wie das Ende aussehen.
            return Err(if too_long { Status::BUFFER_TOO_SMALL } else { Status::NO_MORE_FILES });
        }
        write(result, [0u64, used])?;
        DONE
    }

    /// Was für ein Objekt ist das, was darf dieses Handle, und wie heißt es? Rechte braucht man dafür wie bei Windows keine.
    fn describe(&self, handle: u64, class: u32, buffer: u64, length: u32, needed: u64) -> Outcome {
        let (object, access) = self.object(handle)?;
        let kind = object.kind();
        // Text ohne und mit dem Ende dahinter. Der Zeiger im Kopf zeigt gleich hinter ihn.
        let text = |facts: &mut Vec<u8>, head: usize, text: &[u16]| {
            let bytes = 2 * text.len();
            facts.resize(head, 0);
            if bytes > 0 {
                let at = buffer.wrapping_add(head as u64);
                facts[..2].copy_from_slice(&(bytes as u16).to_le_bytes());
                facts[2..4].copy_from_slice(&(bytes as u16 + 2).to_le_bytes());
                facts[8..16].copy_from_slice(&at.to_le_bytes());
                facts.extend(text.iter().chain([&0]).flat_map(|unit| unit.to_le_bytes()));
            }
        };
        let mut facts = Vec::new();
        match class {
            OBJECT_BASIC_INFORMATION => {
                if length != 56 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let inherit = self.process().handles.lock().inherits(handle).is_ok_and(|inherit| *inherit);
                let name = object.name().map_or(0, |name| 2 * name.len() as u32 + 18);
                // Wie viele Handles es sonst noch gibt, verrät der Kernel nicht.
                let all = [if inherit { OBJ_INHERIT } else { 0 }, access, 1, 1, 0, 0, 0, 0, 0, name, 104 + (2 * kind.len() as u32 + 2).next_multiple_of(8), 0, 0, 0];
                facts.extend(all.iter().flat_map(|value| value.to_le_bytes()));
            }
            OBJECT_NAME_INFORMATION => {
                check_memory()?;
                let name = match &object {
                    Object::File(file) => {
                        let volume = alloc::format!("{VOLUME}{}", file.volume().letter - b'A' + 1);
                        volume.encode_utf16().chain(file.local_path()).collect()
                    }
                    Object::Share(file) => r"\Device\Mup".encode_utf16().chain(file.local_path()).collect(),
                    _ => object.name().unwrap_or_default(),
                };
                if name.len() > 32_766 {
                    return Err(Status::NAME_TOO_LONG);
                }
                text(&mut facts, 16, &name);
            }
            nt::registry::FOLDER_INFORMATION => {
                let Object::Key(key) = &object else { return Err(Status::OBJECT_TYPE_MISMATCH) };
                check_memory()?;
                facts.extend(key.folder()?.iter().flat_map(|unit| unit.to_le_bytes()));
            }
            OBJECT_TYPE_INFORMATION => {
                text(&mut facts, 104, &kind.encode_utf16().collect::<Vec<_>>());
                let (all, read, write, execute) = object.rights();
                for (at, value) in [(64, object.refused_flags()), (68, read), (72, write), (76, execute), (80, all), (84, all)] {
                    facts[at..at + 4].copy_from_slice(&value.to_le_bytes());
                }
                facts.resize(facts.len().next_multiple_of(8), 0);
            }
            _ => return Err(Status::INVALID_INFO_CLASS),
        }
        if needed != 0 {
            write(needed, facts.len() as u32)?;
        }
        if (length as usize) < facts.len() {
            // Bei Geräten und Dateien antwortet das Dateisystem, und das sagt es anders.
            let by_device = class == OBJECT_NAME_INFORMATION && kind == "File" && length >= 16;
            return Err(if by_device { Status::BUFFER_OVERFLOW } else { Status::INFO_LENGTH_MISMATCH });
        }
        user::write_bytes(buffer, &facts)?;
        DONE
    }
    /// Der ganze Pfad zu einem Namen, der ab einem geöffneten Ordner zählt. Aus dem führt er nie heraus: `..` ist kein gültiger Name.
    /// Danach gelten dieselben Prüfungen wie bei jedem anderen Pfad, das Handle selbst gibt keine Rechte weiter.
    fn below<'a>(&self, root: u64, name: u64, buffer: &'a mut [u16; MAX_PATH]) -> Result<&'a mut [u16], Status> {
        const SEPARATOR: u16 = b'\\' as u16;
        check_memory()?;
        let root = self.get(root, 0, |object| matches!(object, Object::File(_) | Object::Pipes).then_some(object))?;
        let Object::File(file) = root else {
            let start: Vec<u16> = r"\??\PIPE\".encode_utf16().collect();
            let (front, back) = buffer.split_at_mut(start.len());
            front.copy_from_slice(&start);
            let length = read_text(name, back)?.len();
            return Ok(&mut buffer[..start.len() + length]);
        };
        // An der Stelle eines gelöschten Ordners kann längst ein anderer liegen.
        if file.is_gone() || file.is_deleted() {
            return Err(Status::DELETE_PENDING);
        }
        let mut path: Vec<u16> = r"\??\".encode_utf16().chain(file.folder().full_path()).collect();
        let name = read_text(name, buffer)?;
        if name.first() == Some(&SEPARATOR) {
            return Err(Status::INVALID_PARAMETER);
        }
        if !name.is_empty() {
            if path.last() != Some(&SEPARATOR) {
                path.push(SEPARATOR);
            }
            path.extend_from_slice(name);
        }
        let units = buffer.get_mut(..path.len()).ok_or(Status::NAME_TOO_LONG)?;
        units.copy_from_slice(&path);
        Ok(units)
    }
    /// Öffnet eine Datei nur kurz, um ihre Angaben zu lesen: Zeiten, belegter Platz, Größe und Merkmale.
    fn look_at(&self, attributes: u64) -> Result<([u64; 4], u64, u64, u32), Status> {
        let [length, root, name, flags, _descriptor, _quality]: [u64; 6] = read(attributes)?;
        if length as u32 != 48 {
            return Err(Status::INVALID_PARAMETER);
        }
        check_file_flags(flags as u32)?;
        let mut path = [0u16; MAX_PATH];
        let path = if root == 0 { read_text(name, &mut path)? } else { self.below(root, name, &mut path)? };
        let path = on_drive(path).ok_or(Status::OBJECT_PATH_SYNTAX_BAD)?;
        check_memory()?;
        // Geräte haben keine solchen Angaben.
        if path.len() == 3 && path.iter().zip(*b"NUL").all(|(&c, name)| c & !0x20 == name.into()) || pipe_name(path).is_some() {
            return Err(Status::INVALID_INFO_CLASS);
        }
        let request = fat::Request { access: FILE_READ_ATTRIBUTES, share: 7, disposition: FILE_OPEN, options: 0, attributes: 0, rights: None };
        let who = self.who()?;
        if let Some(place) = shares::target(path, &who) {
            let info = shares::File::open(place?, &request)?.0.info()?;
            return Ok((info.times, info.allocated, info.size, info.attributes));
        }
        let (file, _, _) = fat::open_traced(path, Some(&*who), &request, self.process().trace())?;
        let entry = file.entry();
        let [created, accessed, written] = entry.times();
        Ok(([created, accessed, written, written], file.allocated(), file.size().into(), entry.attributes()))
    }
    fn open_file(&self, target: u64, attributes: u64, result: u64, mut request: fat::Request) -> Outcome {
        let options = request.options;
        let [length, root, name, flags, descriptor, quality]: [u64; 6] = read(attributes)?;
        if length as u32 != 48 {
            return Err(Status::INVALID_PARAMETER);
        }
        check_file_flags(flags as u32)?;
        if options & FILE_OPEN_BY_FILE_ID != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        let inherit = flags as u32 & OBJ_INHERIT != 0;
        let synchronous = options & (FILE_SYNCHRONOUS_ALERT | FILE_SYNCHRONOUS_NONALERT);
        let kinds = FILE_DIRECTORY_FILE | FILE_NON_DIRECTORY_FILE;
        if synchronous.count_ones() > 1 || options & kinds == kinds {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut path = [0u16; MAX_PATH];
        let path = if root == 0 { read_text(name, &mut path)? } else { self.below(root, name, &mut path)? };
        if network::afd::is_name(path) {
            return self.open_afd(target, result, &request, inherit);
        }
        let path = on_drive(path).ok_or(Status::OBJECT_PATH_SYNTAX_BAD)?;
        write(result, [0u64; 2])?;
        check_memory()?;
        if path.len() == 3 && path.iter().zip(*b"NUL").all(|(&c, name)| c & !0x20 == name.into()) {
            if options & FILE_DIRECTORY_FILE != 0 {
                return Err(Status::NOT_A_DIRECTORY);
            }
            let access = Object::Null.access(request.access)?;
            write(result, [0u64, FILE_OPENED])?;
            return self.give_as(self.process(), target, Object::Null, access, inherit);
        }
        // Die eigene Konsole, auch wenn Eingabe und Ausgabe umgeleitet sind. Nur für die Programme, denen sie gerade gehört.
        let is = |name: &str| path.len() == name.len() && path.iter().zip(name.bytes()).all(|(&c, name)| u8::try_from(c).is_ok_and(|c| c.eq_ignore_ascii_case(&name)));
        if is("CONIN$") || is("CONOUT$") {
            if !input::is_reading(self.process()) || options & FILE_DIRECTORY_FILE != 0 {
                return Err(Status::OBJECT_NAME_NOT_FOUND);
            }
            let (object, access) = match is("CONIN$") {
                true => (Object::Console(self.process().tab.clone()), FILE_READ_DATA),
                false => (Object::Console(None), FILE_WRITE_DATA),
            };
            write(result, [0u64, FILE_OPENED])?;
            return self.give_as(self.process(), target, object, access | SYNCHRONIZE, inherit);
        }
        if let Some(name) = pipe_name(path) {
            return self.open_pipe(name, target, result, &request, quality, inherit);
        }
        if options & FILE_DIRECTORY_FILE != 0 && !matches!(request.disposition, FILE_OPEN | FILE_CREATE | FILE_OPEN_IF) {
            return Err(Status::INVALID_PARAMETER);
        }
        if descriptor != 0 {
            request.rights = Some(security::read_descriptor(descriptor)?);
        }
        // Vorab prüfen, eine angelegte Datei ließe sich nicht sauber zurücknehmen.
        write(target, 0u64)?;
        if synchronous != 0 && request.access & (SYNCHRONIZE | MAXIMUM_ALLOWED | GENERIC_ALL | GENERIC_READ
            | GENERIC_WRITE | GENERIC_EXECUTE) == 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        if let Some(place) = shares::target(path, &*self.who()?) {
            return self.open_share(place?, target, result, &request, inherit);
        }
        let (file, access, action) = fat::open_traced(path, Some(&*self.who()?), &request, self.process().trace())?;
        if action == FILE_OVERWRITTEN {
            let kept = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_READONLY;
            let attributes = Some(request.attributes & kept | FILE_ATTRIBUTE_ARCHIVE);
            file.change(&fat::Change { attributes, ..Default::default() })?;
        }
        write(result, [0u64, action])?;
        self.give_as(self.process(), target, Object::File(Arc::new(file)), access, inherit)
    }

    /// Schlüssel der Registry. `made`: legt ihn an, wenn es ihn nicht gibt, und sagt dort, ob er neu ist.
    fn open_key(&self, target: u64, access: u32, attributes: u64, made: Option<u64>) -> Outcome {
        const VIEWS: u32 = 0x300; // die Sicht für 32 oder 64 Bit wählt schon die Bibliothek
        const OPEN_LINK: u32 = 0x100;
        let [length, root, name, flags, descriptor, _quality]: [u64; 6] = read(attributes)?;
        if length as u32 != 48 {
            return Err(Status::INVALID_PARAMETER);
        }
        // Neue Schlüssel erben ihre Rechte.
        if flags as u32 & !(OBJ_CASE_INSENSITIVE | OBJ_INHERIT | OBJ_OPENIF | OPEN_LINK) != 0 || descriptor != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        let mut path = [0u16; MAX_PATH];
        let name = read_text(name, &mut path)?;
        let above = match root {
            0 => None,
            _ => Some(self.get(root, 0, |object| if let Object::Key(key) = object { Some(key) } else { None })?),
        };
        // Unter `\REGISTRY\USER` gibt es nur volle Namen.
        let mut full = Vec::new();
        let (above, name) = match above {
            Some(key) if key.is_users() && name.first() != Some(&(b'\\' as u16)) => {
                full.extend(key.name());
                full.push(b'\\' as u16);
                full.extend_from_slice(name);
                (None, &full[..])
            }
            Some(key) => (Some(key.folder()?), &*name),
            None => (None, &*name),
        };
        check_memory()?;
        write(target, 0u64)?;
        if let Some(made) = made.filter(|&made| made != 0) {
            write(made, read::<u32>(made)?)?;
        }
        let users = above.is_none() && registry::is_users(name);
        let folder = if users { Vec::new() } else { registry::folder_of(above, name, &self.process().token)? };
        let all = [(GENERIC_ALL, nt::registry::ALL), (GENERIC_READ, 0x2_0019), (GENERIC_WRITE, 0x2_0006), (GENERIC_EXECUTE, 0x2_0019)];
        let general = GENERIC_ALL | GENERIC_READ | GENERIC_WRITE | GENERIC_EXECUTE | MAXIMUM_ALLOWED;
        let mut rights = access & !(general | VIEWS) | all.iter().filter(|(general, _)| access & general != 0).fold(0, |rights, (_, own)| rights | own);
        let everything = access & MAXIMUM_ALLOWED != 0;
        if rights & !nt::registry::ALL != 0 || rights == 0 && !everything {
            return Err(Status::ACCESS_DENIED);
        }
        if users {
            // Mehr als hineinsehen darf dort niemand, und auch das nur über den vollen Namen.
            const READ: u32 = 0x2_0019;
            if rights & !READ != 0 {
                return Err(Status::ACCESS_DENIED);
            }
            if let Some(made) = made.filter(|&made| made != 0) {
                write(made, 2u32)?;
            }
            let rights = if everything { READ } else { rights };
            return self.give_as(self.process(), target, Object::Key(Arc::new(registry::Key::USERS)), rights, flags as u32 & OBJ_INHERIT != 0);
        }
        let request = fat::Request { access: nt::registry::folder_rights(rights) | if everything { MAXIMUM_ALLOWED } else { 0 }, share: 7,
            disposition: if made.is_some() { FILE_OPEN_IF } else { FILE_OPEN }, options: FILE_DIRECTORY_FILE, attributes: 0, rights: None };
        let (file, granted, action) = fat::open_traced(&folder, Some(&*self.who()?), &request, self.process().trace()).map_err(|status| match status {
            Status::OBJECT_PATH_NOT_FOUND | Status::NOT_A_DIRECTORY => Status::OBJECT_NAME_NOT_FOUND,
            Status::DELETE_PENDING => Status::KEY_DELETED,
            status => status,
        })?;
        if everything {
            rights |= (0..20).map(|bit| 1 << bit).filter(|bit| nt::registry::ALL & bit != 0 && nt::registry::folder_rights(*bit) & !granted == 0).sum::<u32>();
            if rights == 0 {
                return Err(Status::ACCESS_DENIED);
            }
        }
        if let Some(made) = made.filter(|&made| made != 0) {
            write(made, if action == FILE_CREATED { 1u32 } else { 2 })?;
        }
        let key = Object::Key(Arc::new(registry::Key::new(&file)));
        self.give_as(self.process(), target, key, rights, flags as u32 & OBJ_INHERIT != 0)
    }

    fn get_file(&self, handle: u64, access: u32) -> Result<Arc<fat::File>, Status> {
        self.get(handle, access, |o| if let Object::File(f) = o { Some(f) } else { None })
    }

    fn read_file(&self) -> Outcome {
        let [handle, event, routine, context, result, buffer, length, offset, _key] = self.arguments()?;
        if routine != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        self.with_event(handle, REQUEST_RECEIVE, [event, context, result, buffer, length], |result| self.read_file_to(handle, result, buffer, length, offset))
    }
    fn read_file_to(&self, handle: u64, result: &dyn Fn(u64) -> Result<(), Status>, buffer: u64, length: u64, offset: u64) -> Outcome {
        let object = self.get(handle, FILE_READ_DATA, Some)?;
        result(0)?;
        let at = || match offset {
            0 => Ok(None),
            _ => read::<i64>(offset).map(|offset| Some(offset).filter(|&offset| offset != CURRENT_POSITION)),
        };
        let file = match object {
            Object::File(file) => file,
            Object::Share(file) => {
                result(self.read_share(&file, buffer, length as u32, at()?)?)?;
                return DONE;
            }
            Object::Console(_) => {
                let (mut line, _) = input::read(self.process(), length as u32 as usize, "", None)?;
                let copied = user::write_bytes(buffer, &line);
                clipboard::wipe(&mut line); // vielleicht ein Kennwort
                copied?;
                result(line.len() as u64)?;
                return DONE;
            }
            Object::Null => return Err(Status::END_OF_FILE),
            Object::Pipe(end) => return self.read_pipe(&end, result, buffer, length as u32 as usize),
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        };
        result(self.read_at(&file, buffer, length as u32, at()?)?)?;
        DONE
    }
    /// Siehe `NyuReadConsole`.
    fn read_console(&self) -> Outcome {
        const MOST: u32 = 8192;
        let [handle, order, buffer, length, result] = self.arguments()?;
        self.get(handle, FILE_READ_DATA, |object| matches!(object, Object::Console(_)).then_some(()))?;
        let ([given, wake], length): ([u32; 2], u32) = (read(order)?, length as u32);
        write(result, [0u32; 2])?;
        if given > length.min(MOST) {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut text = alloc::vec![0; given as usize];
        user::read_bytes(buffer, &mut text)?;
        let text: String = String::from_utf8_lossy(&text).chars().filter(|c| !c.is_control()).collect();
        let (mut line, state) = input::read(self.process(), length as usize, &text, Some(wake))?;
        let copied = user::write_bytes(buffer, &line);
        clipboard::wipe(&mut line); // vielleicht ein Kennwort
        copied?;
        write(result, [line.len() as u32, state])?;
        DONE
    }
    /// Siehe `NyuConsoleKeys`.
    fn console_keys(&self) -> Outcome {
        use nt::console::*;
        /// So viele auf einmal
        const MOST: usize = 256;
        let [handle, action, buffer, count, result] = self.arguments()?;
        self.get(handle, FILE_READ_DATA, |object| matches!(object, Object::Console(_)).then_some(()))?;
        let (action, count) = (action as u32, (count as u32 as usize).min(MOST));
        write(result, [0u32; 2])?;
        match action {
            KEYS_PEEK | KEYS_TAKE | KEYS_FLUSH => {
                let (found, left) = input::keys(self.process(), action, count)?;
                for (i, record) in found.iter().enumerate() {
                    write(buffer.wrapping_add((i * size_of::<KeyRecord>()) as u64), *record)?;
                }
                write(result, [found.len() as u32, left])?;
            }
            KEYS_PUT => {
                let records = (0..count).map(|i| read::<KeyRecord>(buffer.wrapping_add((i * size_of::<KeyRecord>()) as u64))).collect::<Result<Vec<_>, _>>()?;
                input::put_keys(self.process(), &records)?;
                write(result, [count as u32, 0])?;
            }
            _ => return Err(Status::INVALID_PARAMETER),
        }
        DONE
    }
    /// Siehe `NyuControlConsole`.
    fn control_console(&self) -> Outcome {
        use nt::console::*;
        let [handle, output, mode, state] = self.arguments()?;
        let (output, mode) = (output as u32, mode as u32);
        let size = [mode & 0xffff, mode >> 16];
        if output == PSEUDO_NEW {
            let pipe = |handle, access| self.get(handle, access, |object| if let Object::Pipe(end) = object { Some(end) } else { None });
            let [low, high, flags]: [u32; 3] = read(state)?;
            let pipes = [pipe(handle, FILE_READ_DATA)?, pipe(u64::from(low) | u64::from(high) << 32, FILE_WRITE_DATA)?];
            check_memory()?;
            return self.give(self.process(), state, Object::Pseudo(Arc::new(Pseudo::new(size, pipes, flags & 1 != 0)?)), FILE_ALL);
        }
        if matches!(output, PSEUDO_SIZE | PSEUDO_RELEASE | PSEUDO_CLEAR) {
            let pseudo = self.get_pseudo(handle)?;
            match output {
                PSEUDO_SIZE => pseudo.resize(size)?,
                PSEUDO_RELEASE => pseudo.release(),
                _ => desktop::clear_unseen(pseudo.tab.number, mode & 1 != 0),
            }
            return DONE;
        }
        let access = *[FILE_READ_DATA, FILE_WRITE_DATA].get(output as usize).ok_or(Status::INVALID_PARAMETER)?;
        self.get(handle, access, |object| matches!(object, Object::Console(_)).then_some(()))?;
        let process = self.process();
        let place = &process.console[output as usize];
        let (columns, rows, x, y, visible) = desktop::escape::size(process.tab());
        write(state, [place.load(Relaxed), columns, rows, x, y, visible.into()])?;
        if mode == KEEP {
            return DONE;
        }
        let possible = match output {
            // Zeilen gibt es nur mit Strg+C, die Anzeige und das Bearbeiten nur mit Zeilen.
            // `KEYS_AS_TEXT` may be set with lines as well, Git Bash does so. It counts once there are none: a line is edited here.
            0 => mode & !0x3ff == 0 && matches!(mode & USUAL_INPUT, 0 | PROCESSED | 3 | USUAL_INPUT),
            _ => mode & !(USUAL_OUTPUT | SEQUENCES | ONLY_DOWN) == 0 && (mode & SEQUENCES == 0 || mode & USUAL_OUTPUT == USUAL_OUTPUT),
        };
        if !possible {
            return Err(Status::INVALID_PARAMETER);
        }
        place.store(mode, Relaxed);
        if output == 0 {
            input::set_mode(process, mode);
        } else if mode & SEQUENCES == 0 {
            desktop::escape::ended(process);
        }
        DONE
    }
    fn read_at(&self, file: &fat::File, buffer: u64, length: u32, offset: Option<i64>) -> Result<u64, Status> {
        // Bleibt bis zum Ende gesperrt: Gleichzeitige Leser bekommen aufeinanderfolgende
        // Teile, nie denselben.
        let mut position = (!file.background).then(|| file.position.lock());
        let start = match (offset, &position) {
            (Some(offset), _) => u64::try_from(offset).map_err(|_| Status::INVALID_PARAMETER)?,
            (None, Some(position)) => **position,
            (None, None) => return Err(Status::INVALID_PARAMETER),
        };
        let length = u64::from(length);
        if length != 0 && !file.is_directory() && start >= file.size().into() {
            return Err(Status::END_OF_FILE);
        }
        file.check_locks(self.process().id.into(), start, length, false)?;
        let mut count = 0;
        if self.is_lazy(buffer, length) {
            // Das Ziel liest vielleicht selbst aus einer Datei. Beides zugleich könnte ewig aufeinander warten.
            let mut piece = piece()?;
            while count < length {
                piece.clear();
                let wanted = (length - count).min(PIECE as u64);
                let got = file.read(start.saturating_add(count), wanted, |bytes| {
                    piece.extend_from_slice(bytes);
                    Ok(())
                })?;
                user::write_with(buffer.wrapping_add(count), &piece, Fetch::Always)?;
                count += got;
                if got < wanted {
                    break;
                }
            }
        } else {
            file.read(start, length, |bytes| {
                user::write_with(buffer.wrapping_add(count), bytes, Fetch::Never)?;
                count += bytes.len() as u64;
                Ok(())
            })?;
        }
        if let Some(position) = &mut position {
            **position = start + count;
        }
        self.process().traffic.add(inspect::READ, count);
        Ok(count)
    }

    fn query_file(&self) -> Outcome {
        let [handle, result, buffer, length, class] = self.arguments()?;
        let (length, class) = (length as u32, class as u32);
        if let Some((file, granted)) = self.get_share(handle)? {
            return self.query_share(&file, granted, [result, buffer], length, class);
        }
        let used = match class {
            FILE_ACCESS_INFORMATION => {
                let (object, access) = self.object(handle)?;
                if object.kind() != "File" {
                    return Err(Status::OBJECT_TYPE_MISMATCH);
                }
                if length < 4 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                write(buffer, access)?;
                4
            }
            // Zeiten hat eine Pipe nicht.
            FILE_BASIC_INFORMATION if self.get_pipe(handle, FILE_READ_ATTRIBUTES).is_ok() => {
                if length < 40 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                write(buffer, [0, 0, 0, 0, u64::from(nt::FILE_ATTRIBUTE_NORMAL)])?;
                40
            }
            FILE_BASIC_INFORMATION => {
                let file = self.get_file(handle, FILE_READ_ATTRIBUTES)?;
                if length < 40 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let entry = file.entry();
                let [created, accessed, written] = entry.times();
                write(buffer, [created, accessed, written, written, entry.attributes().into()])?;
                40u64
            }
            FILE_PIPE_INFORMATION | FILE_PIPE_LOCAL_INFORMATION | FILE_STANDARD_INFORMATION if self.get_pipe(handle, 0).is_ok() => {
                let end = self.get_pipe(handle, 0)?;
                let (mode, info) = (end.mode(), end.info());
                // Belegt sind beide Richtungen, und bei der Größe steht, was gerade zu lesen ist. Ein Verweis, verschwindet mit dem Schließen
                let sizes = [[info[4].saturating_add(info[6]), 0], [info[5], 0], [1, 1]];
                let data = match class {
                    FILE_PIPE_INFORMATION => &mode[..],
                    FILE_PIPE_LOCAL_INFORMATION => &info,
                    _ => sizes.as_flattened(),
                };
                if (length as usize) < 4 * data.len() {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                for (i, &part) in data.iter().enumerate() {
                    write(buffer.wrapping_add(4 * i as u64), part)?;
                }
                4 * data.len() as u64
            }
            FILE_STANDARD_INFORMATION => {
                let file = self.get_file(handle, 0)?;
                if length < 24 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                // Belegt, Größe, dann Verweise (4 Byte), wird gelöscht, ist Ordner
                write(buffer, [file.allocated(), file.size().into(),
                    1 | u64::from(file.is_deleted()) << 32 | u64::from(file.is_directory()) << 40])?;
                24u64
            }
            FILE_PROCESS_IDS => {
                let file = self.get_file(handle, FILE_READ_ATTRIBUTES)?;
                check_memory()?;
                let found = inspect::users(self.process(), &file, handle);
                if (length as usize) < 8 + 8 * found.len() {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                write(buffer, found.len() as u64)?;
                for (i, &id) in found.iter().enumerate() {
                    write(buffer.wrapping_add(8 + 8 * i as u64), u64::from(id))?;
                }
                8 + 8 * found.len() as u64
            }
            FILE_INTERNAL_INFORMATION => {
                let file = self.get_file(handle, 0)?;
                if length < 8 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                write(buffer, file.number())?;
                8
            }
            FILE_NAME_INFORMATION | FILE_VOLUME_NAME_INFORMATION => {
                if length < 8 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let pipe = self.get_pipe(handle, 0).ok().filter(|_| class == FILE_NAME_INFORMATION);
                let file = || self.get_file(handle, 0);
                let path = if let Some(pipe) = pipe { pipe.path() } else if class == FILE_NAME_INFORMATION { file()?.local_path() } else { let file = file()?; alloc::format!("\\??\\{}:", char::from(file.volume().letter)).encode_utf16().collect() };
                let used = write_name(buffer, length as usize, &path)?;
                if used < 4 + 2 * path.len() {
                    write(result, [u64::from(Status::BUFFER_OVERFLOW.0), used as u64])?;
                    return Err(Status::BUFFER_OVERFLOW);
                }
                used as u64
            }
            FILE_MODE_INFORMATION => {
                let mode = match self.get_pipe(handle, 0) {
                    Ok(end) => if end.is_background() { 0 } else { FILE_SYNCHRONOUS_NONALERT },
                    Err(_) => self.get_file(handle, 0)?.mode,
                };
                if length < 4 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                write(buffer, mode)?;
                4
            }
            FILE_ALL_INFORMATION => {
                let file = self.get_file(handle, FILE_READ_ATTRIBUTES)?;
                let (_, granted) = self.object(handle)?;
                if length < 104 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let entry = file.entry();
                let [created, accessed, written] = entry.times();
                let position = *file.position.lock();
                write(buffer, all_of([created, accessed, written, written], entry.attributes(), [file.allocated(), file.size().into()], [file.is_deleted(), file.is_directory()],
                    [file.number(), granted.into(), position, file.mode.into()]))?;
                let path = file.local_path();
                let used = write_name(buffer.wrapping_add(96), length as usize - 96, &path)?;
                if used < 4 + 2 * path.len() {
                    write(result, [u64::from(Status::BUFFER_OVERFLOW.0), 96 + used as u64])?;
                    return Err(Status::BUFFER_OVERFLOW);
                }
                96 + used as u64
            }
            FILE_POSITION_INFORMATION => {
                let object = self.get(handle, 0, Some)?;
                if length < 8 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let position = match object {
                    Object::Null => 0,
                    _ => *self.get_file(handle, 0)?.position.lock(),
                };
                write(buffer, position)?;
                8
            }
            _ => return Err(Status::NOT_IMPLEMENTED),
        };
        write(result, [0, used])?;
        DONE
    }

    fn set_file(&self) -> Outcome {
        let [handle, result, buffer, length, class] = self.arguments()?;
        let (length, class) = (length as u32, class as u32);
        let wanted = match class {
            FILE_BASIC_INFORMATION => 40,
            FILE_RENAME_INFORMATION => 24,
            FILE_DISPOSITION_INFORMATION => 1,
            FILE_PIPE_INFORMATION => 8,
            FILE_POSITION_INFORMATION | FILE_ALLOCATION_INFORMATION | FILE_END_OF_FILE_INFORMATION => 8,
            _ => return Err(Status::NOT_IMPLEMENTED),
        };
        if length < wanted {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        if let Some((file, granted)) = self.get_share(handle)? {
            return self.set_share(&file, granted, [result, buffer], length, class);
        }
        if class == FILE_PIPE_INFORMATION {
            self.get_pipe(handle, FILE_WRITE_ATTRIBUTES)?.set_mode(read(buffer)?)?;
            write(result, [0u64; 2])?;
            return DONE;
        }
        let size = || u64::try_from(read::<i64>(buffer)?).map_err(|_| Status::INVALID_PARAMETER);
        if class == FILE_POSITION_INFORMATION {
            let new = size()?;
            if matches!(self.get(handle, 0, Some)?, Object::Null) {
                write(result, [0u64; 2])?;
                return DONE; // dort ist jede Stelle gleich
            }
            *self.get_file(handle, 0)?.position.lock() = new;
            write(result, [0u64; 2])?;
            return DONE;
        }
        check_memory()?;
        match class {
            FILE_BASIC_INFORMATION => {
                let file = self.get_file(handle, FILE_WRITE_ATTRIBUTES)?;
                let [created, accessed, written, _changed, attributes]: [u64; 5] = read(buffer)?;
                // 0 und -1 heißen: so lassen.
                let time = |time: u64| Some(time).filter(|&time| (1..=i64::MAX as u64).contains(&time));
                file.change(&fat::Change {
                    attributes: Some(attributes as u32).filter(|&attributes| attributes != 0),
                    times: [time(created), time(accessed), time(written)],
                })?;
            }
            FILE_DISPOSITION_INFORMATION => {
                let file = self.get_file(handle, DELETE)?;
                let mut delete = [0u8];
                user::read_bytes(buffer, &mut delete)?;
                file.set_delete(delete[0] != 0)?;
            }
            FILE_RENAME_INFORMATION => {
                let file = self.get_file(handle, DELETE)?;
                let [replace, root]: [u64; 2] = read(buffer)?;
                let size: u32 = read(buffer.wrapping_add(16))?;
                if root != 0 {
                    return Err(Status::NOT_SUPPORTED);
                }
                if size % 2 != 0 || size > length - 20 {
                    return Err(Status::INVALID_PARAMETER);
                }
                let mut path = [0u16; MAX_PATH];
                let path = path.get_mut(..size as usize / 2).ok_or(Status::NAME_TOO_LONG)?;
                let bytes = unsafe { core::slice::from_raw_parts_mut(path.as_mut_ptr().cast(), size as usize) };
                user::read_bytes(buffer.wrapping_add(20), bytes)?;
                let path = on_drive(path).ok_or(Status::OBJECT_PATH_SYNTAX_BAD)?;
                fat::rename(&file, path, replace as u8 != 0, &*self.who()?)?;
            }
            _ => {
                let file = self.get_file(handle, FILE_WRITE_DATA)?;
                let new = size()?;
                // Platz im Voraus belegen wäre nur schneller, verkleinern muss wirken.
                if class == FILE_END_OF_FILE_INFORMATION || new < file.size().into() {
                    file.set_size(new)?;
                }
            }
        }
        write(result, [0u64; 2])?;
        DONE
    }

    fn set_volume(&self) -> Outcome {
        let [handle, result, buffer, length, class] = self.arguments()?;
        if class as u32 != FILE_FS_LABEL_INFORMATION {
            return Err(Status::INVALID_INFO_CLASS);
        }
        let file = self.get_file(handle, 0)?;
        self.may_change(NO_PARAMETERS)?;
        if !self.who()?.is_admin() {
            return Err(Status::ACCESS_DENIED);
        }
        let size: u32 = read(buffer)?;
        if (length as u32) < 4 || size % 2 != 0 || size > length as u32 - 4 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let mut bytes = [0u8; 32];
        let bytes = bytes.get_mut(..size as usize).ok_or(Status::INVALID_PARAMETER)?;
        user::read_bytes(buffer.wrapping_add(4), bytes)?;
        let name: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        file.volume().set_label(&name)?;
        write(result, [0u64; 2])?;
        DONE
    }
    fn query_volume(&self) -> Outcome {
        let [handle, result, buffer, length, class] = self.arguments()?;
        let object = self.get(handle, 0, Some)?;
        let mut data: Vec<u8> = Vec::new();
        match (class as u32, &object) {
            (class, Object::Share(file)) => data = self.share_volume(file, class)?.ok_or(Status::INVALID_INFO_CLASS)?,
            (FILE_FS_DEVICE_INFORMATION, _) => {
                let kind = match object {
                    Object::File(_) => FILE_DEVICE_DISK,
                    Object::Console(_) => FILE_DEVICE_CONSOLE,
                    Object::Null => FILE_DEVICE_NULL,
                    Object::Pipe(_) | Object::Pipes => FILE_DEVICE_NAMED_PIPE,
                    _ => return Err(Status::OBJECT_TYPE_MISMATCH),
                };
                data.extend(u64::from(kind).to_le_bytes());
            }
            (FILE_FS_SIZE_INFORMATION, Object::File(file)) => {
                let (all, free, sectors) = file.volume().space()?;
                [all.into(), free.into(), u64::from(sectors) | 512 << 32].iter()
                    .for_each(|value: &u64| data.extend(value.to_le_bytes()));
            }
            // Nobody has a limit.
            (FILE_FS_FULL_SIZE_INFORMATION, Object::File(file)) => {
                let (all, free, sectors) = file.volume().space()?;
                [all.into(), free.into(), free.into(), u64::from(sectors) | 512 << 32].iter()
                    .for_each(|value: &u64| data.extend(value.to_le_bytes()));
            }
            (FILE_FS_VOLUME_INFORMATION, Object::File(file)) => {
                let label = file.volume().label()?;
                // Angelegt, Seriennummer, Länge und Text des Namens
                data.extend([0; 8]);
                data.extend(file.volume().serial.to_le_bytes());
                data.extend((2 * label.len() as u32).to_le_bytes());
                data.extend([0; 2]);
                data.extend(label.into_iter().flat_map(u16::to_le_bytes));
            }
            (FILE_FS_ATTRIBUTE_INFORMATION, Object::File(_)) => {
                // Behält Groß- und Kleinschreibung, kennt Unicode und Rechte
                data.extend(0xeu32.to_le_bytes());
                data.extend(255u32.to_le_bytes());
                data.extend(10u32.to_le_bytes());
                data.extend("FAT32".encode_utf16().flat_map(u16::to_le_bytes));
            }
            _ => return Err(Status::INVALID_INFO_CLASS),
        }
        // The name at the end may be cut short. Many only want the serial number and have no room for it.
        let (length, least) = (length as u32 as usize, match class as u32 { FILE_FS_VOLUME_INFORMATION => 24, FILE_FS_ATTRIBUTE_INFORMATION => 16, _ => data.len() });
        if length < least {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let status = if length < data.len() { Status::BUFFER_OVERFLOW } else { Status::SUCCESS };
        if status != Status::SUCCESS {
            data.truncate(length);
            if class as u32 == FILE_FS_ATTRIBUTE_INFORMATION {
                data[8..12].copy_from_slice(&(length as u32 - 12).to_le_bytes());
            }
        }
        user::write_bytes(buffer, &data)?;
        write(result, [u64::from(status.0), data.len() as u64])?;
        if status == Status::SUCCESS { DONE } else { Err(status) }
    }

    fn close(&self) -> Outcome {
        let handle = self.argument(1)?;
        if matches!(handle, CURRENT_PROCESS | CURRENT_THREAD | CURRENT_PROCESS_TOKEN | CURRENT_THREAD_TOKEN | EFFECTIVE_TOKEN) {
            return DONE;
        }
        if self.object(handle)?.0.is_place() {
            return Err(Status::INVALID_HANDLE); // siehe `close_place`
        }
        let object = self.process().handles.lock().remove(handle)?;
        let is_pipe = matches!(object, Object::Pipe(_));
        drop(object); // erst nach dem Entsperren der Tabelle
        if is_pipe {
            crate::pipe::settle();
        }
        DONE
    }

    fn create_thread(&self) -> Outcome {
        let [target, access, attributes, handle, entry, argument, flags, zero_bits, commit,
            reserve, list] = self.arguments()?;
        if flags as u32 & !THREAD_CREATE_SUSPENDED != 0 || zero_bits != 0 || list != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        let inherit = check_unnamed(attributes)? & OBJ_INHERIT != 0;
        let process = self.get_process(handle, PROCESS_CREATE_THREAD)?;
        inspect::touch(self.process(), &process)?;
        // Vorab prüfen, ein schon laufender Thread ließe sich nicht zurücknehmen.
        write(target, 0u64)?;
        check_memory()?;
        let access = Object::Thread(self.thread.clone()).access(access as u32)?;
        let stack = process::StackSize { reserve, commit };
        // Er läuft erst los, wenn das hier vorbei ist. Sonst könnte er selbst der sein, der diesen Thread beendet hat und nun aufräumt.
        let thread = process.add_thread(entry, argument, stack, flags as u32 != 0)?;
        // Wurde dieser Thread gerade mit allen anderen beendet, gilt das auch für den neuen.
        if self.thread.is_ending() {
            thread.terminate(Status::PROCESS_IS_TERMINATING);
        }
        if flags as u32 == 0 {
            // Wurde dieser Thread inzwischen angehalten, wartet der neue mit. Wer den ganzen Prozess anhält, könnte ihn übersehen haben.
            // Kommt das Anhalten erst nach dem Warten, sieht `inspect::suspend` ihn schon.
            self.thread.released.wait_program(FOREVER);
            thread.start();
        }
        self.give_as(self.process(), target, Object::Thread(thread.clone()), access, inherit)
            .inspect_err(|&status| thread.terminate(status))
    }

    fn create_section(&self) -> Outcome {
        let [target, access, attributes, size, protection, kind, file] = self.arguments()?;
        let size: u64 = if size == 0 { 0 } else { read(size)? };
        let (kind, protection) = (kind as u32, protection as u32);
        if kind == SEC_IMAGE {
            if size != 0 || file == 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            // Welches Recht die Datei dafür hergeben muss, sagt der Schutz. Zum Ausführen allein genügt FILE_EXECUTE.
            let needed = match protection {
                PAGE_READONLY | PAGE_WRITECOPY => FILE_READ_DATA,
                PAGE_READWRITE => FILE_READ_DATA | FILE_WRITE_DATA,
                PAGE_EXECUTE => FILE_EXECUTE,
                PAGE_EXECUTE_READ | PAGE_EXECUTE_WRITECOPY => FILE_EXECUTE | FILE_READ_DATA,
                PAGE_EXECUTE_READWRITE => FILE_EXECUTE | FILE_READ_DATA | FILE_WRITE_DATA,
                _ => return Err(Status::INVALID_PAGE_PROTECTION),
            };
            check_memory()?;
            let file = self.get_file(file, needed)?;
            if file.is_directory() {
                return Err(Status::INVALID_FILE_FOR_SECTION);
            }
            // Wer nur noch Bibliotheken des Systems darf, legt andere gar nicht erst an. Eine, die ihm ein Programm ohne diese
            // Regel übergibt, darf er wie unter Windows benutzen: Browser reichen so ihre eigene herein.
            let process = self.process();
            if process.rules.has(rules::SYSTEM_ONLY) && !pe::is_from_system(&file, process.block_32.is_some()) {
                return Err(Status::INVALID_IMAGE_HASH);
            }
            if process.rules.has(rules::LOW) && pe::is_low(&file) {
                return Err(Status::ACCESS_DENIED);
            }
            return self.create_shared(target, access, attributes, Object::Section(Section::of_image(file.for_section(false, true)?)));
        }
        if kind == SEC_IMAGE_NO_EXECUTE {
            if size != 0 || file == 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            if protection != PAGE_READONLY {
                return Err(Status::INVALID_PAGE_PROTECTION);
            }
            check_memory()?;
            let file = self.get_file(file, FILE_READ_DATA)?;
            if file.is_directory() {
                return Err(Status::INVALID_FILE_FOR_SECTION);
            }
            let (size, pieces) = pe::pieces(&*file)?;
            let section = Section::laid_out(file.for_section(false, false)?, size, pieces)?;
            return self.create_shared(target, access, attributes, Object::Section(section));
        }
        // Ausführbar wird nur, was als Bibliothek geladen ist.
        let writable = match protection {
            PAGE_READONLY | PAGE_WRITECOPY => false,
            PAGE_READWRITE => true,
            PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE => return Err(Status::DYNAMIC_CODE_BLOCKED),
            _ => return Err(Status::INVALID_PAGE_PROTECTION),
        };
        if !matches!(kind, SEC_COMMIT | SEC_RESERVE) || size > i64::MAX as u64 {
            return Err(Status::INVALID_PARAMETER);
        }
        check_memory()?;
        if file == 0 {
            if size == 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            let section = Section::new(size, writable, None)?;
            return self.create_shared(target, access, attributes, Object::Section(section));
        }
        let needed = FILE_READ_DATA | if writable { FILE_WRITE_DATA } else { 0 };
        let file = self.get(file, needed, Some)?;
        let Object::File(file) = file else { return Err(Status::INVALID_FILE_FOR_SECTION) };
        if file.is_directory() {
            return Err(Status::INVALID_FILE_FOR_SECTION);
        }
        let current = u64::from(file.size());
        let size = match size {
            0 if current == 0 => return Err(Status::MAPPED_FILE_SIZE_ZERO),
            0 => current,
            _ if size > current && !writable => return Err(Status::SECTION_TOO_BIG),
            _ if size > current => {
                file.reach(size)?;
                size
            }
            _ => size,
        };
        let section = Section::new(size, writable, Some(file.for_section(writable, false)?))?;
        self.create_shared(target, access, attributes, Object::Section(section))
    }

    /// Eine Bibliothek des Systems, zum Lesen abgebildet. Wie bei Windows darf das jeder, für den „Jeder“ noch gilt: Sonst
    /// könnte kein Programm laufen, dem schon beim Start die Gruppe der Benutzer fehlt.
    fn open_known(&self, target: u64, access: u64, library: &[u16]) -> Outcome {
        let who = self.who()?;
        if !who.reaches(&Sid::everyone()) {
            return Err(Status::ACCESS_DENIED);
        }
        check_memory()?;
        write(target, 0u64)?;
        let folder = if self.process().block_32.is_some() { r"C:\Windows\SysWOW64\" } else { r"C:\Windows\System32\" };
        let path: Vec<u16> = folder.encode_utf16().chain(library.iter().copied()).collect();
        // Nur, was jeder gewöhnliche Benutzer auch so lesen darf.
        let (file, ..) = fat::open_as(&path, Some(&Token::of(who.user.clone())), &fat::Request { access: FILE_READ_DATA | SYNCHRONIZE,
            share: FILE_SHARE_READ | FILE_SHARE_DELETE, disposition: FILE_OPEN, options: FILE_NON_DIRECTORY_FILE, attributes: 0, rights: None })?;
        let object = Object::Section(Section::of_image(Arc::new(file)));
        let access = object.access_to_look(access as u32)?;
        self.give(self.process(), target, object, access)
    }

    fn map_section(&self, [handle, process, base_pointer, offset_pointer, size_pointer]: [u64; 5], kind: u32, protection: u32, reach: Option<Reach>) -> Outcome {
        let (base, size): (u64, u64) = (read(base_pointer)?, read(size_pointer)?);
        let offset: u64 = if offset_pointer == 0 { 0 } else { read(offset_pointer)? };
        let any = self.get(handle, SECTION_MAP_READ, |o| if let Object::Section(s) = o { Some(s) } else { None });
        if let Some((section, file)) = any.as_ref().ok().and_then(|section| Some((section, section.image()?))) {
            if base != 0 || offset != 0 || size != 0 || kind & !MEM_TOP_DOWN != 0 || reach.is_some() {
                return Err(Status::INVALID_PARAMETER);
            }
            check_memory()?;
            write(base_pointer, base)?;
            write(size_pointer, size)?;
            let checked = shield::check(file, None)?;
            let (start, size) = self.with_space(process, |space| {
                let image = pe::load_section(section, space, pe::LARGE)?;
                if let Err(status) = checked.holds(file) {
                    let _ = space.unmap(image.base); // `section` lebt hier noch
                    return Err(status);
                }
                Ok((image.base, space.region_end(image.base).map_or(0, |end| end - image.base)))
            })?;
            write(base_pointer, start)?;
            write(size_pointer, size)?;
            return DONE;
        }
        let (rights, access, copy) = match protection {
            PAGE_READONLY => (Rights::Read, SECTION_MAP_READ, false),
            PAGE_WRITECOPY => (Rights::Write, SECTION_MAP_READ, true),
            PAGE_READWRITE => (Rights::Write, SECTION_MAP_WRITE, false),
            PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE => return Err(Status::DYNAMIC_CODE_BLOCKED),
            _ => return Err(Status::INVALID_PAGE_PROTECTION),
        };
        // `NtMapViewOfSection` has already refused this.
        let replace = kind & MEM_REPLACE_PLACEHOLDER != 0;
        if kind & !(MEM_TOP_DOWN | MEM_RESERVE | MEM_REPLACE_PLACEHOLDER) != 0 || reach.is_some() && (base != 0 || replace) {
            return Err(Status::INVALID_PARAMETER);
        }
        let section = self.get(handle, access, |o| if let Object::Section(s) = o { Some(s) } else { None })?;
        if access == SECTION_MAP_WRITE && !section.writable {
            return Err(Status::SECTION_PROTECTION);
        }
        // A placeholder may have been cut at any page.
        if (base | offset) % if replace { PAGE } else { GRANULARITY } != 0 {
            return Err(Status::MAPPED_ALIGNMENT);
        }
        let left = section.size.checked_sub(offset).filter(|&left| left > 0).ok_or(Status::INVALID_VIEW_SIZE)?;
        let size = if size == 0 { left } else { size };
        if size > left.next_multiple_of(PAGE) {
            return Err(Status::INVALID_VIEW_SIZE);
        }
        let size = size.next_multiple_of(PAGE);
        check_memory()?;
        // Vorab prüfen, dann muss danach nichts zurückgenommen werden.
        write(base_pointer, base)?;
        write(size_pointer, size)?;
        let start = self.with_space(process, |space| {
            let base = reach.map_or(Some(base), |reach| space.find(size, reach)).ok_or(Status::NO_MEMORY)?;
            space.map(section.clone(), Look { base, offset, size, rights, copy, replace })
        })?;
        write(base_pointer, start)?;
        DONE
    }

    /// Startet ein Programm mit dem Token des Aufrufers.
    fn create_process(&self) -> Outcome {
        let [process_target, thread_target, process_access, thread_access, process_attributes, thread_attributes,
            process_flags, thread_flags, parameters, _information, list] = self.arguments()?;
        check_memory()?;
        if self.process().rules.has(rules::CHILDREN) {
            return Err(Status::CHILD_PROCESS_BLOCKED);
        }
        let (process_flags, thread_flags) = (process_flags as u32, thread_flags as u32);
        if process_flags & !(PROCESS_CREATE_INHERIT_HANDLES | PROCESS_CREATE_BREAKAWAY) != 0 || thread_flags & !THREAD_CREATE_SUSPENDED != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        let inherit = [process_attributes, thread_attributes].map(|attributes| {
            check_unnamed(attributes).map(|flags| flags & OBJ_INHERIT != 0)
        });
        // Was nicht dort steht, kennen wir nicht. Lieber absagen, als etwas Wichtiges zu übergehen.
        let (mut image, mut ids, mut console, mut only, mut elevated, mut service) = (None, None, 0u32, None, false, None);
        let (mut for_user, mut pseudo) = (None, None);
        let (mut jobs, mut given, mut wanted, mut children) = (Vec::new(), None, [0u64; 2], 0u32);
        let length: u64 = read(list)?;
        if length % 32 != 8 || length > 8 + 10 * 32 {
            return Err(Status::INVALID_PARAMETER);
        }
        for at in (8..length).step_by(32) {
            let [kind, size, value, _]: [u64; 4] = read(list.wrapping_add(at))?;
            match (kind, size) {
                (PS_ATTRIBUTE_IMAGE_NAME, 2..=2048) => image = Some((size, value)),
                (PS_ATTRIBUTE_CLIENT_ID, 16) => ids = Some(value),
                (PS_ATTRIBUTE_MITIGATION, 4) => wanted = [read::<u32>(value)?.into(), 0],
                (PS_ATTRIBUTE_MITIGATION, 8) => wanted = [read(value)?, 0],
                (PS_ATTRIBUTE_MITIGATION, 16) => wanted = read(value)?,
                (PS_ATTRIBUTE_CHILDREN, 4) => children = read(value)?,
                (PS_ATTRIBUTE_STD_HANDLE_INFO, 8) => console = read(value)?,
                (PS_ATTRIBUTE_PSEUDO, 8) => pseudo = Some(self.get_pseudo(value)?),
                (PS_ATTRIBUTE_ELEVATED, 8) if value == 0 => elevated = true,
                (PS_ATTRIBUTE_SERVICE, 8) => {
                    if self.process().token.user != Sid::system() {
                        return Err(Status::ACCESS_DENIED);
                    }
                    let token = if value & SERVICE_FOR_USER != 0 {
                        if value >> 32 & !3 != 0 {
                            return Err(Status::INVALID_PARAMETER);
                        }
                        for_user = Some(value as u32);
                        accounts::task_token(value as u32, value & SERVICE_ELEVATED != 0)?
                    } else {
                        services::token(value).ok_or(Status::INVALID_PARAMETER)?
                    };
                    service = Some(Arc::new(token));
                }
                (PS_ATTRIBUTE_TOKEN, 8) => {
                    let token = self.get_token(value, TOKEN_ASSIGN_PRIMARY)?;
                    if token.acting.is_some() {
                        return Err(Status::BAD_TOKEN_TYPE);
                    }
                    // In den Raum eines KI-Agenten kommt nur, was schon darin läuft oder was der Kernel dort startet.
                    if token.agent() != self.process().token.agent() {
                        return Err(Status::ACCESS_DENIED);
                    }
                    // Ohne besondere Erlaubnis nur eines, mit dem er nicht mehr darf als der Aufrufer.
                    if !self.process().token.has(SE_ASSIGN_PRIMARY_TOKEN) && !token.is_within(&self.process().token) {
                        return Err(Status::PRIVILEGE_NOT_HELD);
                    }
                    given = Some(token);
                }
                (PS_ATTRIBUTE_HANDLE_LIST, 8..=2048) if size % 8 == 0 => {
                    let handles = (0..size / 8).map(|i| read(value.wrapping_add(8 * i)));
                    only = Some(handles.collect::<Result<Vec<u64>, Status>>()?);
                }
                (PS_ATTRIBUTE_JOB_LIST, 8..=512) if size % 8 == 0 => {
                    let each = |i| self.get_job(read(value.wrapping_add(8 * i))?, JOB_ASSIGN);
                    jobs = (0..size / 8).map(each).collect::<Result<Vec<_>, Status>>()?;
                }
                _ => return Err(Status::NOT_SUPPORTED),
            }
        }
        let (size, address) = image.ok_or(Status::INVALID_PARAMETER)?;
        let own_rules = self.process().rules.for_child(wanted, children)?;
        let mut image = read_units(address, size)?;
        let image = on_drive(&mut image).ok_or(Status::OBJECT_PATH_SYNTAX_BAD)?;

        let field = |offset: u64| parameters.wrapping_add(offset);
        let flags: u32 = read(field(offset::PARAMETERS_FLAGS))?;
        if flags & 1 == 0 {
            return Err(Status::INVALID_PARAMETER); // Zeiger müssten erst umgerechnet werden
        }
        let text = |offset: u64| {
            let [length, start]: [u64; 2] = read(field(offset))?;
            read_units(start, length & 0xffff)
        };
        let command_line = text(offset::PARAMETERS_COMMAND_LINE)?;
        let directory = text(offset::PARAMETERS_DIRECTORY)?;
        let window: [u32; 9] = read(field(offset::PARAMETERS_WINDOW))?;
        let desktop = text(offset::PARAMETERS_DESKTOP)?;
        let title = text(offset::PARAMETERS_TITLE)?;
        let [length, start]: [u64; 2] = read(field(offset::PARAMETERS_RUNTIME))?;
        let mut runtime = alloc::vec![0; (length & 0xffff) as usize];
        // Most programs leave nothing, and then there is no address either.
        if !runtime.is_empty() {
            user::read_bytes(start, &mut runtime)?;
        }
        let size: u64 = read(field(offset::PARAMETERS_ENVIRONMENT_SIZE))?;
        if size > MAX_ENVIRONMENT {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut environment = read_units(read(field(offset::PARAMETERS_ENVIRONMENT))?, size)?;
        environment.extend([0; 2]); // Danach ist sie sicher zu Ende.
        let mut standard: [u64; 3] = read(field(offset::PARAMETERS_STDIN))?;

        // Vorab prüfen, ein schon angelegter Prozess ließe sich nicht unbemerkt zurücknehmen.
        write(process_target, 0u64)?;
        write(thread_target, 0u64)?;
        if let Some(ids) = ids {
            write(ids, [0u64; 2])?;
        }
        let access = [
            Object::Process(self.process().clone()).access(process_access as u32)?,
            Object::Thread(self.thread.clone()).access(thread_access as u32)?,
        ];
        let [process_inherit, thread_inherit] = [inherit[0]?, inherit[1]?];
        // Wer selbst schon alles darf, startet es wie jedes andere.
        let elevated = elevated && !self.process().token.is_admin();
        if elevated && (process_flags | thread_flags != 0 || only.is_some() || given.is_some() || pseudo.is_some()) || service.is_some() && pseudo.is_some() || service.is_some() && given.is_some() {
            return Err(Status::INVALID_PARAMETER);
        }
        check_memory()?;
        // Für einen Benutzer startet nur, was er selbst starten darf.
        let who = match &service {
            Some(token) if for_user.is_some() => token.clone(),
            _ => self.who()?,
        };
        let (file, ..) = fat::open_as(image, Some(&*who), &fat::Request {
            access: FILE_EXECUTE | SYNCHRONIZE, share: FILE_SHARE_READ | FILE_SHARE_DELETE, disposition: FILE_OPEN,
            options: FILE_NON_DIRECTORY_FILE, attributes: 0, rights: None })?;
        let is_console = pe::is_console(&file)?;
        if !elevated && rights::is_needed(&file, given.as_ref().or(service.as_ref().filter(|_| for_user.is_some())).unwrap_or(&self.process().token)) {
            return Err(Status::ELEVATION_REQUIRED);
        }
        // Mit mehr Rechten, als der Aufrufer hat, bekommt der es nicht in die Hand: Warten darf er, sonst nichts. Und es
        // bekommt von ihm nur, was auf der Befehlszeile steht, sonst könnte er es damit lenken.
        let (token, access) = match elevated {
            true => (Arc::new(rights::for_program(Some(self.process()), &file, after_name(&String::from_utf16_lossy(&command_line)))?), [SYNCHRONIZE | PROCESS_QUERY_LIMITED, SYNCHRONIZE]),
            false => (service.clone().or(given).unwrap_or_else(|| self.process().token.clone()), access),
        };
        let apart = elevated || service.is_some();
        // Mit mehr Rechten gilt nichts von dem, was der Aufrufer dafür will.
        let rules = if apart { 0 } else { own_rules };
        if apart {
            jobs.clear();
        } else {
            // Der des Aufrufers zuerst, die genannten kommen darunter.
            jobs.splice(..0, job::for_child(self.process(), process_flags & PROCESS_CREATE_BREAKAWAY != 0)?);
        }
        if apart {
            environment = accounts::environment(&token, true).encode_utf16().collect();
            runtime.clear();
        }

        let mut handles = match process_flags & PROCESS_CREATE_INHERIT_HANDLES != 0 {
            true => self.process().handles.lock().inherited(only.as_deref())?,
            false if only.is_some() => return Err(Status::INVALID_PARAMETER),
            false => object::Handles::new(),
        };
        let tab = match &pseudo {
            Some(pseudo) => Some(pseudo.enter()?),
            None if service.is_some() => None,
            None => self.process().tab.clone(),
        };
        // In a pseudo console all of them read together, as if it had only one command line.
        let session = match &pseudo {
            Some(_) => tab.as_ref().and_then(|tab| tab.owner()).unwrap_or_else(process::new_session),
            None if is_console && !apart => self.process().session,
            None => process::new_session(),
        };
        // Programme an der Eingabezeile bekommen die drei Handles des Aufrufers, wenn er es will.
        if apart {
            standard = [0; 3];
            if is_console && elevated {
                let output = handles.insert(Object::Console(None), FILE_WRITE_DATA | SYNCHRONIZE, true)?;
                standard = [handles.insert(Object::Console(self.process().tab.clone()), FILE_READ_DATA | SYNCHRONIZE, true)?, output, output];
            }
        } else if pseudo.is_some() {
            // Where nothing is named, and instead of the caller's own console, it gets the new one. Files and pipes of the caller stay,
            // as on Windows.
            for (i, handle) in standard.iter_mut().enumerate().filter(|_| is_console) {
                let found = if console & 3 == 1 { self.process().handles.lock().get(*handle).ok() } else { None };
                *handle = match found.filter(|(object, _)| *handle != 0 && !matches!(object, Object::Console(_))) {
                    Some((object, access)) => handles.insert(object, access, true)?,
                    None if *handle != 0 && console & 3 != 1 => *handle,
                    None if i == 0 => handles.insert(Object::Console(tab.clone()), FILE_READ_DATA | SYNCHRONIZE, true)?,
                    None => handles.insert(Object::Console(None), FILE_WRITE_DATA | SYNCHRONIZE, true)?,
                };
            }
        } else if console & 3 == 1 {
            for handle in &mut standard {
                let found = self.process().handles.lock().get(*handle).ok().filter(|_| is_console && *handle != 0);
                *handle = match found {
                    Some((object, access)) => handles.insert(object, access, true)?,
                    None => 0,
                };
            }
        }
        let name = image.rsplit(|&c| c == b'\\'.into()).next().unwrap_or(image);
        let name = String::from_utf16_lossy(name);
        let seat = if service.is_some() { for_user.unwrap_or(services::SEAT) } else { self.process().program.seat };
        // Gibt es den Desktop nicht, startet es wie bei Windows trotzdem und scheitert erst an der `user32`.
        let desk = match (apart, desktop.is_empty()) {
            (true, _) => Some(station::first(seat)?),
            (false, true) => self.process().desk(),
            (false, false) => self.find_desk(seat, &desktop),
        };
        let thread = Process::create(Plan {
            name: name.strip_suffix(".exe").unwrap_or(&name),
            path: image,
            file: &file,
            command_line: &command_line,
            directory: &directory,
            environment: &environment,
            window,
            title: &title,
            desktop: &desktop,
            runtime: &runtime,
            token,
            seat,
            desk,
            rules,
            handles,
            parent: self.process().id,
            trace: self.process().trace(),
            // Wer sich zurücknimmt, startet auch nichts Wichtigeres.
            priority: Some(self.process().priority()).filter(|own| own.1 < scheduler::NORMAL).unwrap_or(CLASSES[2]),
            standard,
            session,
            tab: tab.clone(),
            chosen: !apart && desktop::start::is_opener(&self.process().program.path),
            starter: (!apart).then(|| self.process().program.clone()),
        }).inspect_err(|status| {
            // Das Programm, das es starten wollte, zeigt oft nur, dass es nicht ging.
            crate::println!("{} startet nicht: {} (0x{:08x})", String::from_utf16_lossy(image), status.text(), status.0);
        })?;
        let process = &thread.process;
        if let Some(tab) = tab.filter(|tab| pseudo.is_some() && tab.owner().is_none()) {
            tab.give_to(Some(session)); // before it runs, otherwise it would see the end of the input
        }
        let give = || {
            jobs.iter().try_for_each(|job| job.enter(process))?;
            self.give_as(self.process(), process_target, Object::Process(process.clone()), access[0], process_inherit)?;
            self.give_as(self.process(), thread_target, Object::Thread(thread.clone()), access[1], thread_inherit)?;
            if let Some(ids) = ids {
                write(ids, [u64::from(process.id), thread.id.into()])?;
            }
            DONE
        };
        if let Err(status) = give() {
            process.terminate(status);
            return Err(status);
        }
        // Wurde der Job gerade beendet, gilt das auch für ihn.
        if self.thread.is_ending() && !jobs.is_empty() {
            process.terminate(self.process().status());
        }
        // Strg+C gerade eben gilt auch für ihn.
        if self.thread.is_ending() && self.process().status() == Status::CONTROL_C_EXIT && is_console {
            process.terminate(Status::CONTROL_C_EXIT);
        }
        // Was der Benutzer ab jetzt tippt, meint das Programm mit den Rechten.
        if elevated && is_console {
            input::lend(self.process(), process);
        }
        let path = String::from_utf16_lossy(&process.program.path);
        let opens = !apart && desktop::start::is_opener(&self.process().program.path);
        desktop::child_started(self.process().id, process.id, (!is_console && service.is_none()).then_some((path.strip_prefix(r"\??\").unwrap_or(&path), opens)));
        if thread_flags & THREAD_CREATE_SUSPENDED == 0 {
            thread.resume();
        }
        DONE
    }

    fn write_file(&self) -> Outcome {
        let [handle, event, routine, context, result, buffer, length, offset, key] = self.arguments()?;
        if routine != 0 || key != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        self.with_event(handle, REQUEST_SEND, [event, context, result, buffer, length], |result| self.write_file_to(handle, result, buffer, length, offset))
    }
    /// For `NtReadFile` and `NtWriteFile`: `work` waits for the result. With an event, a pipe opened for the background gets an order
    /// instead, everything else is done at once and then sets the event. With an event and 32 bits, the result is the short form
    /// right away, because it may come later.
    fn with_event(&self, handle: u64, kind: u32, [event, context, result, buffer, length]: [u64; 5], work: impl FnOnce(&dyn Fn(u64) -> Result<(), Status>) -> Outcome)
        -> Outcome {
        if event == 0 {
            return work(&|count| write(result, [0u64, count]));
        }
        let (object, granted) = self.object(handle)?;
        let event = self.get_event(event, EVENT_MODIFY_STATE)?;
        if let Object::Pipe(end) = &object {
            if end.is_background() && !end.is_hasty() {
                let access = if kind == REQUEST_RECEIVE { FILE_READ_DATA } else { FILE_WRITE_DATA | FILE_APPEND_DATA };
                if granted & access == 0 {
                    return Err(Status::ACCESS_DENIED);
                }
                if result % self.word() != 0 {
                    return Err(Status::DATATYPE_MISALIGNMENT);
                }
                check_memory()?;
                let request = SocketRequest { kind, overlapped: result, count: 1, ..SocketRequest::default() };
                let buffers = alloc::vec![SocketBuffer { length: length as u32, data: buffer, ..SocketBuffer::default() }];
                let order = Order { request, buffers, event: Some(event), quiet: context == 0, context, port: None, target: None, part: None };
                return end.start(self.process(), self.thread.id, &self.face(), order).map(|(status, _)| status);
            }
        }
        event.reset();
        let is_short = self.word() == 4;
        let done = work(&|count| if is_short { write(result, [0u32, count as u32]) } else { write(result, [0u64, count]) })?;
        event.set();
        Ok(done)
    }
    fn write_file_to(&self, handle: u64, result: &dyn Fn(u64) -> Result<(), Status>, mut buffer: u64, length: u64, offset: u64) -> Outcome {
        let (object, granted) = self.object(handle)?;
        if granted & (FILE_WRITE_DATA | FILE_APPEND_DATA) == 0 {
            return Err(Status::ACCESS_DENIED);
        }
        let length = length as u32 as usize;
        match object {
            Object::File(file) => {
                let only_append = granted & FILE_WRITE_DATA == 0;
                result(0)?;
                let offset = if offset == 0 { CURRENT_POSITION } else { read(offset)? };
                result(self.write_at(&file, buffer, length as u64, offset, only_append)?)?;
                return DONE;
            }
            Object::Share(file) => {
                result(0)?;
                let offset = if offset == 0 { CURRENT_POSITION } else { read(offset)? };
                result(self.write_share(&file, buffer, length as u64, offset, granted & FILE_WRITE_DATA == 0)?)?;
                return DONE;
            }
            Object::Console(_) if offset == 0 => {}
            Object::Console(_) => return Err(Status::NOT_SUPPORTED),
            Object::Null => {
                result(length as u64)?;
                return DONE;
            }
            Object::Pipe(end) => {
                result(0)?;
                check_memory()?;
                let count = end.write(length, Some(&self.face()), |piece| {
                    if !piece.is_empty() {
                        user::read_bytes(buffer, piece)?;
                    }
                    buffer = buffer.wrapping_add(piece.len() as u64);
                    Ok(())
                })?;
                self.process().traffic.add(inspect::WRITE, count as u64);
                result(count as u64)?;
                return DONE;
            }
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        }
        let mut left = length;
        let mut chunk = [0u8; 512];
        let mut kept = 0; // angefangenes Zeichen aus dem vorigen Stück
        while left > 0 && !self.thread.is_ending() {
            let count = left.min(chunk.len() - kept);
            user::read_bytes(buffer, &mut chunk[kept..kept + count])?;
            buffer += count as u64;
            left -= count;
            let filled = kept + count;
            let end = if left > 0 { whole_characters(&chunk[..filled]) } else { filled };
            // Wer nicht mehr hier sitzt, schreibt dem Nächsten nichts in die Konsole.
            if self.process().program.seat == accounts::current().id {
                let mode = self.process().console[1].load(Relaxed);
                if mode & nt::console::SEQUENCES != 0 {
                    console::control(self.process(), &chunk[..end], format_args!("{}", Printable(&chunk[..end])), mode & nt::console::ONLY_DOWN != 0);
                } else {
                    console::print_in(self.process().tab(), format_args!("{}", Printable(&chunk[..end])));
                }
            }
            chunk.copy_within(end..filled, 0);
            kept = filled - end;
        }
        if let Some(mirror) = self.process().tab.as_ref().and_then(|tab| tab.mirror.as_ref()) {
            mirror.settle();
        }
        result(length as u64)?;
        DONE
    }

    /// Sperren darf, wer lesen oder schreiben darf.
    fn lockable(&self, handle: u64) -> Result<Arc<fat::File>, Status> {
        let (object, granted) = self.object(handle)?;
        match object {
            Object::File(_) if granted & (FILE_READ_DATA | FILE_WRITE_DATA) == 0 => Err(Status::ACCESS_DENIED),
            Object::File(file) => Ok(file),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    fn is_lazy(&self, start: u64, length: u64) -> bool {
        self.process().space.lock().as_ref().is_some_and(|space| space.is_lazy(start, length))
    }

    fn write_at(&self, file: &fat::File, buffer: u64, length: u64, offset: i64, only_append: bool) -> Result<u64, Status> {
        check_memory()?;
        let mut position = (!file.background).then(|| file.position.lock());
        let start = match (offset, &position) {
            _ if only_append => fat::Start::End,
            (END_POSITION, _) => fat::Start::End,
            (CURRENT_POSITION, Some(position)) => fat::Start::At(**position),
            (offset, _) => fat::Start::At(u64::try_from(offset).map_err(|_| Status::INVALID_PARAMETER)?),
        };
        let place = match start {
            fat::Start::At(at) => at,
            fat::Start::End => file.size().into(),
        };
        file.check_locks(self.process().id.into(), place, length, true)?;
        let mut count = 0;
        let start = if length != 0 && self.is_lazy(buffer, length) {
            // Wie beim Lesen: Kommt der Text selbst aus einer Datei, dann stückweise.
            let (mut piece, mut place) = (piece()?, start);
            while count < length {
                piece.resize((length - count).min(PIECE as u64) as usize, 0);
                user::read_with(buffer.wrapping_add(count), &mut piece, Fetch::Always)?;
                let mut rest = &piece[..];
                let (at, written) = file.write(place, piece.len() as u64, |bytes| {
                    let (now, later) = rest.split_at(bytes.len());
                    bytes.copy_from_slice(now);
                    rest = later;
                    Ok(())
                })?;
                count += written;
                place = fat::Start::At(at + written);
            }
            match place {
                fat::Start::At(end) => end - count,
                fat::Start::End => 0,
            }
        } else {
            file.write(start, length, |bytes| {
                user::read_with(buffer.wrapping_add(count), bytes, Fetch::Never)?;
                count += bytes.len() as u64;
                Ok(())
            })?.0
        };
        if let Some(position) = &mut position {
            **position = start + count;
        }
        self.process().traffic.add(inspect::WRITE, count);
        Ok(count)
    }
    /// Auftrag an eine Datei, die für den Hintergrund geöffnet ist. Er ist fertig, bevor der Aufruf zurückkehrt.
    fn start_file(&self, binding: &scheduler::Mutex<delivery::Binding>, order: Order, run: impl FnOnce(u32, u64, u32, i64) -> Result<u64, Status>) -> Result<(Status, u32), Status> {
        let Order { request, buffers, event, quiet, port, .. } = order;
        let [SocketBuffer { length, data, .. }] = buffers[..] else { return Err(Status::INVALID_PARAMETER) };
        if request.flags != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let (port, lasting, skip) = match port {
            Some(port) => (Some((Slot::new(port)?, request.key)), false, false),
            None => {
                let target = binding.lock().target();
                target.slot(quiet)?
            }
        };
        if let Some(event) = &event {
            event.reset();
        }
        let offset = self.read_overlapped(request.overlapped)?.0;
        let result = match request.kind {
            REQUEST_RECEIVE | REQUEST_SEND => run(request.kind, data, length, offset),
            _ => return Err(Status::INVALID_DEVICE_REQUEST),
        };
        // Vom Ende der Datei erfährt man bei Windows wie von einem gelungenen Lesen: erst danach, auch am Port.
        let (status, count) = match result {
            Err(Status::END_OF_FILE) if request.kind == REQUEST_RECEIVE => (Status::END_OF_FILE, 0),
            result => (Status::SUCCESS, result?),
        };
        let is_done = status == Status::SUCCESS;
        Delivery { process: self.process().clone(), thread: self.thread.id, overlapped: request.overlapped, context: request.overlapped,
            event, port, lasting, skip }.finish(status, count, is_done, |_| Ok(()));
        Ok((if is_done { status } else { Status::PENDING }, count as u32))
    }

    /// Wie breit ein Zeiger im OVERLAPPED dieses Prozesses ist
    fn word(&self) -> u64 {
        if self.process().block_32.is_some() { 4 } else { 8 }
    }
    /// Stelle in der Datei und Ereignis aus einem OVERLAPPED
    fn read_overlapped(&self, address: u64) -> Result<(i64, u64), Status> {
        let after = address.wrapping_add(2 * self.word());
        let offset = read::<i64>(after)?;
        let event = after.wrapping_add(8);
        Ok((offset, if self.word() == 4 { read::<u32>(event)?.into() } else { read(event)? }))
    }
    /// Status und Anzahl, für Zeiger mit 32 oder 64 Bit
    fn write_overlapped(&self, address: u64, status: Status) -> Result<(), Status> {
        if self.word() == 4 { write(address, [status.0, 0]) } else { write(address, [u64::from(status.0), 0]) }
    }

    /// Führt `work` mit dem Adressraum eines Prozesses aus.
    fn with_space<T>(&self, handle: u64, work: impl FnOnce(&mut Space) -> Result<T, Status>)
        -> Result<T, Status> {
        let process = self.get_process(handle, PROCESS_VM_OPERATION)?;
        inspect::touch(self.process(), &process)?;
        let mut space = process.space.lock();
        work(space.as_mut().ok_or(Status::PROCESS_IS_TERMINATING)?)
    }

    fn allocate(&self) -> Outcome {
        let [handle, base, zero_bits, size, kind, protection] = self.arguments()?;
        // Placeholders only work with `NtAllocateVirtualMemoryEx`.
        if zero_bits != 0 || kind as u32 & (MEM_RESERVE_PLACEHOLDER | MEM_REPLACE_PLACEHOLDER) != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        self.allocate_in(handle, base, size, kind as u32, protection as u32, None)
    }
    fn allocate_in(&self, handle: u64, base_pointer: u64, size_pointer: u64, kind: u32, protection: u32, reach: Option<Reach>) -> Outcome {
        let (base, size): (u64, u64) = (read(base_pointer)?, read(size_pointer)?);
        let (kind, rights) = (kind & !MEM_TOP_DOWN, rights(protection)?);
        // Wer schon weiß, wohin, hat keine Grenzen mehr zu nennen.
        if reach.is_some() && base != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        if kind == MEM_RESET {
            let start = base & !(PAGE - 1);
            let size = pages(start, base, size)?;
            return self.with_space(handle, |space| match space.contains(start, start + size) {
                true => DONE,
                false => Err(Status::CONFLICTING_ADDRESSES),
            });
        }
        if matches!(rights, Rights::Execute | Rights::Both) && !self.thread.may_make_code() {
            return Err(Status::DYNAMIC_CODE_BLOCKED);
        }
        let (hold, replace) = (kind & MEM_RESERVE_PLACEHOLDER != 0, kind & MEM_REPLACE_PLACEHOLDER != 0);
        let kind = kind & !(MEM_RESERVE_PLACEHOLDER | MEM_REPLACE_PLACEHOLDER);
        if size == 0 || kind == 0 || kind & !(MEM_COMMIT | MEM_RESERVE) != 0 || hold && (replace || kind != MEM_RESERVE || rights != Rights::Nothing)
            || replace && (kind & MEM_RESERVE == 0 || reach.is_some()) {
            return Err(Status::INVALID_PARAMETER);
        }
        check_memory()?;
        let reserve = kind & MEM_RESERVE != 0 || base == 0;
        // A placeholder may have been cut at any page.
        let start = base & !(if reserve && !replace { GRANULARITY } else { PAGE } - 1);
        let (start, end) = self.with_space(handle, |space| {
            let size = pages(start, base, size)?;
            let start = match (reserve, base) {
                _ if replace => space.fill(start, size).map(|_| start)?,
                (true, 0) => match reach {
                    Some(reach) => {
                        let start = space.find(size, reach).ok_or(match reach.high - reach.low < size {
                            true => Status::INVALID_PARAMETER, // It could never fit.
                            false => Status::CONFLICTING_ADDRESSES,
                        })?;
                        space.reserve_at(start, size).map(|_| start)?
                    }
                    None => space.reserve(size)?,
                },
                (true, _) => space.reserve_at(start, size).map(|_| start)?,
                _ => start,
            };
            let end = start + size;
            if kind & MEM_COMMIT != 0 {
                if let Err(status) = space.commit(start, end, rights) {
                    if replace {
                        let _ = space.split(start, end);
                    } else if reserve {
                        let _ = space.release(start);
                    }
                    return Err(status);
                }
            }
            if hold {
                space.hold(start);
            }
            Ok((start, end))
        })?;
        write(base_pointer, start)?;
        write(size_pointer, end - start)?;
        DONE
    }

    fn free(&self) -> Outcome {
        let [handle, base_pointer, size_pointer, kind] = self.arguments()?;
        let (base, size): (u64, u64) = (read(base_pointer)?, read(size_pointer)?);
        let start = base & !(PAGE - 1);
        if kind as u32 == MEM_UNMAP_PRESERVE {
            let section = self.with_space(handle, |space| space.unmap_holding(base))?;
            drop(section); // only once nothing is locked any more
            return DONE;
        }
        const SPLIT: u32 = MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER;
        const MERGE: u32 = MEM_RELEASE | MEM_COALESCE_PLACEHOLDERS;
        if kind as u32 == SPLIT {
            check_memory()?; // The kernel remembers every part.
        }
        let size = self.with_space(handle, |space| {
            if !space.is_taken(start) {
                return Err(Status::MEMORY_NOT_ALLOCATED);
            }
            if space.view(start).is_some() || space.is_image(start) {
                return Err(Status::UNABLE_TO_DELETE_SECTION);
            }
            let whole = space.region_end(start).map(|end| end - start);
            match kind as u32 {
                MEM_RELEASE => {
                    let whole = whole.ok_or(Status::FREE_VM_NOT_AT_BASE)?;
                    if size != 0 && pages(start, base, size)? != whole {
                        return Err(Status::UNABLE_TO_FREE_VM);
                    }
                    space.release(start)
                }
                SPLIT | MERGE => {
                    // Here nothing is rounded.
                    if size == 0 || (base | size) % PAGE != 0 {
                        return Err(Status::INVALID_PARAMETER);
                    }
                    let end = base.checked_add(size).ok_or(Status::INVALID_PARAMETER)?;
                    if kind as u32 == SPLIT { space.split(base, end) } else { space.merge(base, end) }.map(|()| size)
                }
                MEM_DECOMMIT => {
                    let size = match size {
                        0 => whole.ok_or(Status::FREE_VM_NOT_AT_BASE)?,
                        _ => pages(start, base, size)?,
                    };
                    if space.query(start).vacant {
                        return Err(Status::MEMORY_NOT_ALLOCATED); // In a placeholder there is nothing yet.
                    }
                    if !space.contains(start, start + size) {
                        return Err(Status::UNABLE_TO_FREE_VM);
                    }
                    space.decommit(start, start + size);
                    Ok(size)
                }
                _ => Err(Status::INVALID_PARAMETER),
            }
        })?;
        write(base_pointer, start)?;
        write(size_pointer, size)?;
        DONE
    }

    fn protect(&self) -> Outcome {
        let [handle, base_pointer, size_pointer, protection, old_pointer] = self.arguments()?;
        let (base, size): (u64, u64) = (read(base_pointer)?, read(size_pointer)?);
        // Unter dem eigenen Stapel richtet der Kernel die Warnseite selbst wieder ein.
        if protection as u32 == PAGE_READWRITE | PAGE_GUARD && handle == CURRENT_PROCESS
            && self.with_space(handle, |space| self.thread.recover(space, base & !(PAGE - 1)))? {
            return write(old_pointer, PAGE_READWRITE).map(|()| Status::SUCCESS);
        }
        // In geladenen Programmen heißt beschreibbar immer auch: eine eigene Kopie. Die hat hier jeder von Anfang an.
        let copy = matches!(protection as u32, PAGE_WRITECOPY | PAGE_EXECUTE_WRITECOPY);
        let rights = match protection as u32 {
            PAGE_WRITECOPY => Rights::Write,
            PAGE_EXECUTE_WRITECOPY => Rights::Both,
            protection => rights(protection)?,
        };
        if matches!(rights, Rights::Execute | Rights::Both) && !self.thread.may_make_code() {
            return Err(Status::DYNAMIC_CODE_BLOCKED);
        }
        write(old_pointer, 0u32)?;
        let start = base & !(PAGE - 1);
        let (size, old) = self.with_space(handle, |space| {
            let size = pages(start, base, size)?;
            if copy && !space.query(start).image {
                return Err(Status::INVALID_PAGE_PROTECTION);
            }
            Ok((size, space.protect(start, start + size, rights)?))
        })?;
        write(base_pointer, start)?;
        write(size_pointer, size)?;
        write(old_pointer, protection_of(old))?;
        DONE
    }

    fn create_event(&self) -> Outcome {
        let [target, access, attributes, kind, set] = self.arguments()?;
        let manual = match kind as u32 {
            0 => true,
            1 => false,
            _ => return Err(Status::INVALID_PARAMETER),
        };
        let event = Arc::new(Event::new(manual));
        if set as u8 != 0 {
            event.signal();
        }
        self.create_shared(target, access, attributes, Object::Event(event))
    }

    fn duplicate(&self) -> Outcome {
        let [from, handle, to, target, access, attributes, options] = self.arguments()?;
        let (access, options) = (access as u32, options as u32);
        let inherit = attributes as u32 & OBJ_INHERIT != 0 || options & DUPLICATE_SAME_ATTRIBUTES != 0
            && from == CURRENT_PROCESS && self.process().handles.lock().inherits(handle).is_ok_and(|inherit| *inherit);
        let source = self.get_process(from, PROCESS_DUP_HANDLE)?;
        // Wer sich dort etwas holt, etwa eine Verbindung, handelt damit in dessen Namen.
        inspect::touch(self.process(), &source)?;
        let result = self.copy_handle(&source, handle, to, target, access, options, inherit);
        // Laut Dokumentation auch dann, wenn das Kopieren scheitert.
        let closes = options & DUPLICATE_CLOSE_SOURCE != 0 && source.handles.lock().get(handle).is_ok_and(|(object, _)| !object.is_place());
        if closes {
            let object = source.handles.lock().remove(handle);
            drop(object);
        }
        result
    }

    fn copy_handle(&self, source: &Arc<Process>, handle: u64, to: u64, target: u64, access: u32,
        options: u32, inherit: bool) -> Outcome {
        // -1 und -2 meinen immer den Aufrufer. In einem fremden Prozess wären sie ein
        // Weg zu vollen Rechten an ihm oder an uns.
        let (object, granted) = if Arc::ptr_eq(source, self.process()) {
            self.object(handle)?
        } else {
            source.handles.lock().get(handle)?
        };
        if target != 0 {
            let receiver = self.get_process(to, PROCESS_DUP_HANDLE)?;
            let access = if options & DUPLICATE_SAME_ACCESS != 0 || access & MAXIMUM_ALLOWED != 0 {
                granted
            } else {
                object.access_to_new(access)?
            };
            if access & !granted != 0 {
                return Err(Status::ACCESS_DENIED);
            }
            check_memory()?;
            self.give_as(&receiver, target, object, access, inherit)?;
        }
        DONE
    }

    fn query_process(&self) -> Outcome {
        let [handle, class, buffer, length, needed] = self.arguments()?;
        let (process, granted) = self.get_process_granted(handle, PROCESS_QUERY_LIMITED)?;
        if !matches!(class as u32, PROCESS_BASIC_INFORMATION | PROCESS_TIMES) {
            check_memory()?;
            if class as u32 == PROCESS_MITIGATION_POLICY {
                // Die Nummer der Regel steht schon im Puffer.
                let policy: u32 = if length as u32 == 8 { read(buffer)? } else { return Err(Status::INFO_LENGTH_MISMATCH) };
                let flags = process.rules.get(policy).ok_or(Status::INVALID_PARAMETER)?;
                return self.hand_over([policy, flags].map(u32::to_le_bytes).as_flattened(), buffer, 8, needed);
            }
            if class as u32 == nt::system::PROCESS_CONSOLE {
                if !Arc::ptr_eq(&process, self.process()) {
                    return Err(Status::ACCESS_DENIED);
                }
                let all: Vec<u8> = inspect::console(&process).into_iter().flat_map(u32::to_le_bytes).collect();
                return self.hand_over(&all, buffer, length as u32, needed);
            }
            if class as u32 == nt::system::PROCESS_HANDLE_TABLE {
                const NEEDED: u32 = PROCESS_QUERY_INFORMATION | PROCESS_DUP_HANDLE;
                if granted & NEEDED != NEEDED {
                    return Err(Status::ACCESS_DENIED);
                }
                let most = length as u32 as usize / 4;
                if most == 0 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                if buffer % 4 != 0 {
                    return Err(Status::DATATYPE_MISALIGNMENT);
                }
                // Passt nicht alles hinein, kommen wie bei Windows die ersten.
                let mut list: Vec<u8> = Vec::new();
                let count = process.handles.lock().count().min(most);
                list.try_reserve_exact(4 * count).map_err(|_| Status::NO_MEMORY)?;
                process.handles.lock().list(count).for_each(|handle| list.extend_from_slice(&handle.to_le_bytes()));
                user::write_bytes(buffer, &list)?;
                if needed != 0 {
                    write(needed, list.len() as u32)?;
                }
                return DONE;
            }
            let whole = inspect::may_control(self.process(), &process);
            let mut answer = inspect::process(&process, class as u32, whole, buffer)?.ok_or(Status::NOT_IMPLEMENTED)?;
            if class as u32 == PROCESS_VM_COUNTERS && length as u32 == 88 {
                answer.truncate(88); // Der letzte Wert kam erst später dazu.
            }
            return self.hand_over(&answer, buffer, length as u32, needed);
        }
        if class as u32 == PROCESS_TIMES {
            if length as u32 != 32 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            // Beginn, Ende, Zeit im Kernel, Zeit im Programm. Getrennt gemessen wird nicht.
            let used = process.runtime.load(Relaxed) + scheduler::runtime(process.id);
            write(buffer, [process.started.0, process.ended.load(Relaxed), 0, used / 100])?;
            if needed != 0 {
                write(needed, 32u32)?;
            }
            return DONE;
        }
        if length as u32 != 48 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        // Wo der Speicher liegt, erfährt nur, wer mehr darf als ansehen.
        let may_look = granted & PROCESS_QUERY_INFORMATION != 0 && inspect::may_map(self.process(), &process, granted);
        let block = if may_look { process.block } else { 0 };
        write(buffer, [process.status().0.into(), block, 1u64, process.priority().1.into(),
            process.id.into(), process.parent.into()])?;
        if needed != 0 {
            write(needed, 48u32)?;
        }
        DONE
    }

    fn set_thread(&self) -> Outcome {
        let [handle, class, buffer, length] = self.arguments()?;
        if class as u32 == THREAD_IMPERSONATION_TOKEN {
            return if length as u32 == 8 { self.act_as(handle, buffer) } else { Err(Status::INFO_LENGTH_MISMATCH) };
        }
        if class as u32 == THREAD_REGISTERS {
            let thread = self.get_own_thread(handle, THREAD_SET_CONTEXT)?;
            if length as usize != registers::size(&thread) {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            if shield::is_halted(thread.process.id) {
                return Err(Status::ACCESS_DENIED);
            }
            check_memory()?;
            registers::write(&thread, buffer)?;
            return DONE;
        }
        if class as u32 == THREAD_AFFINITY_MASK {
            if length as u32 != 8 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let mask: u64 = read(buffer)?;
            let thread = self.get_thread(handle, THREAD_SET_INFORMATION)?;
            return if scheduler::set_thread_affinity(&thread, mask) { DONE } else { Err(Status::INVALID_PARAMETER) };
        }
        if class as u32 == THREAD_DYNAMIC_CODE {
            if length as u32 != 4 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let wanted: u32 = read(buffer)?;
            let thread = self.get_thread(handle, THREAD_SET_INFORMATION)?;
            if wanted > 1 {
                return Err(Status::INVALID_PARAMETER);
            }
            if wanted == 1 && !thread.process.rules.has(rules::CODE_BY_THREAD) {
                return Err(Status::ACCESS_DENIED);
            }
            thread.makes_code.store(wanted == 1, Relaxed);
            return DONE;
        }
        if !matches!(class as u32, THREAD_PRIORITY | THREAD_BASE_PRIORITY) {
            return Err(Status::NOT_IMPLEMENTED);
        }
        if length as u32 != 4 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let mut priority: u32 = read(buffer)?;
        let thread = self.get_thread(handle, THREAD_SET_INFORMATION)?;
        if class as u32 == THREAD_BASE_PRIORITY && matches!(priority, THREAD_BACKGROUND_BEGIN | THREAD_BACKGROUND_END) {
            // Nur er selbst darf das, deshalb kann hier nichts dazwischenkommen.
            if !Arc::ptr_eq(&thread, &self.thread) {
                return Err(Status::INVALID_PARAMETER);
            }
            let before = thread.resting.load(Relaxed);
            let new = match (priority, before) {
                (THREAD_BACKGROUND_BEGIN, 0) => {
                    let (_, base) = scheduler::priority_of(&thread).ok_or(Status::INVALID_PARAMETER)?;
                    thread.resting.store(base.into(), Relaxed);
                    4
                }
                (THREAD_BACKGROUND_BEGIN, _) => return Err(Status::OBJECT_NAME_COLLISION),
                (_, 0) => return Err(Status::NOT_FOUND),
                _ => {
                    thread.resting.store(0, Relaxed);
                    before as u8
                }
            };
            scheduler::set_priority(&thread, new);
            return DONE;
        }
        if class as u32 == THREAD_BASE_PRIORITY {
            let (_, base) = thread.process.priority();
            // Wer Echtzeit bekommen hat, darf sich darin auch bewegen.
            let is_fast = base >= REALTIME;
            let new = match (priority as i32, is_fast) {
                (15, _) => if is_fast { 31 } else { REALTIME - 1 },
                (-15, _) => if is_fast { REALTIME } else { 1 },
                (distance @ -2..=2, _) | (distance @ -7..=6, true) => (i32::from(base) + distance) as u8,
                _ => return Err(Status::INVALID_PARAMETER),
            };
            if is_fast || new < REALTIME {
                scheduler::set_priority(&thread, new);
                return DONE;
            }
            priority = new.into();
        }
        if !(1..32).contains(&priority) {
            return Err(Status::INVALID_PARAMETER);
        }
        // Echtzeit verdrängt alles andere, deshalb nur mit Erlaubnis.
        if priority >= REALTIME.into() && !self.process().token.has(SE_INCREASE_BASE_PRIORITY) {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        scheduler::set_priority(&thread, priority as u8);
        DONE
    }

    /// In wessen Namen der Aufrufer gerade handelt
    fn who(&self) -> Result<Arc<Token>, Status> {
        match &*self.thread.acting.lock() {
            None => Ok(self.process().token.clone()),
            Some(token) if token.acting.is_some_and(|level| level >= security::IMPERSONATE) => Ok(token.clone()),
            Some(_) => Err(Status::BAD_IMPERSONATION_LEVEL),
        }
    }
    /// Als wer er sich zeigt, auch wenn er damit selbst nichts darf
    fn face(&self) -> Arc<Token> {
        self.thread.acting.lock().clone().unwrap_or_else(|| self.process().token.clone())
    }
    /// Rechnet nur, vergibt nichts. Es sind dieselben Regeln, nach denen auch der Kernel entscheidet.
    fn check_access(&self) -> Outcome {
        const SMALLEST: u32 = 20; // PRIVILEGE_SET mit Platz für eines
        const GENERAL: u32 = 0xf000_0000;
        const ACCESS_SYSTEM_SECURITY: u32 = 0x100_0000;
        let [descriptor, token, wanted, mapping, privileges, length, granted, result] = self.arguments()?;
        let wanted = wanted as u32;
        if wanted & GENERAL != 0 {
            return Err(Status::GENERIC_NOT_MAPPED);
        }
        // Mit den festen Handles geht hier auch das eigene Token des Programms.
        let fixed = matches!(token, CURRENT_PROCESS_TOKEN | EFFECTIVE_TOKEN);
        let token = self.see_token(token)?;
        match token.acting {
            None if fixed => {}
            None => return Err(Status::NO_IMPERSONATION_TOKEN),
            Some(0) => return Err(Status::BAD_IMPERSONATION_LEVEL),
            Some(_) => {}
        }
        if read::<u32>(length)? < SMALLEST {
            write(length, SMALLEST)?;
            return Err(Status::BUFFER_TOO_SMALL);
        }
        let [look, change, run, all]: [u32; 4] = read(mapping)?;
        check_memory()?;
        let rights = security::read_descriptor(descriptor)?.whole()?;
        user::write_bytes(privileges, &[0; SMALLEST as usize])?;
        let asked = wanted & !MAXIMUM_ALLOWED;
        // Ohne Liste darf man alles, auch was es bei dieser Art gar nicht gibt.
        let (level, below) = rights.floor([look, change, run]);
        let allowed = rights.allowed_of(&token, level, below, look | run, all | asked);
        let (found, status) = if wanted & ACCESS_SYSTEM_SECURITY != 0 {
            (0, Status::PRIVILEGE_NOT_HELD)
        } else if asked & !allowed != 0 || wanted == 0 || allowed == 0 {
            (0, Status::ACCESS_DENIED)
        } else {
            (if wanted & MAXIMUM_ALLOWED != 0 { allowed } else { asked }, Status::SUCCESS)
        };
        write(granted, found)?;
        write(result, status.0)?;
        DONE
    }
    /// Einstellungen ändert niemand, der eingesperrt ist, egal ob durch sein Token oder durch einen Job.
    fn may_change(&self, what: u32) -> Result<(), Status> {
        if self.process().token.is_confined() {
            return Err(Status::ACCESS_DENIED);
        }
        job::forbids(self.process(), what)
    }
    /// Nur zum Ansehen, deshalb auch mit den festen Handles. Alles andere kennt sie wie bei Windows nicht.
    fn see_token(&self, handle: u64) -> Result<Arc<Token>, Status> {
        let token = match handle {
            CURRENT_PROCESS_TOKEN => return Ok(self.process().token.clone()),
            CURRENT_THREAD_TOKEN => self.thread.acting.lock().clone().ok_or(Status::NO_TOKEN)?,
            EFFECTIVE_TOKEN => self.face(),
            _ => return self.get_token(handle, TOKEN_QUERY),
        };
        // Stufe 0: Wen der Thread vertritt, soll er nicht erfahren.
        if token.acting == Some(0) { Err(Status::CANT_OPEN_ANONYMOUS) } else { Ok(token) }
    }
    fn get_token(&self, handle: u64, access: u32) -> Result<Arc<Token>, Status> {
        self.get_token_granted(handle, access).map(|(token, _)| token)
    }
    fn get_token_granted(&self, handle: u64, access: u32) -> Result<(Arc<Token>, u32), Status> {
        self.get_granted(handle, access, |o| if let Object::Token(token) = o { Some(token) } else { None })
    }
    fn query_token(&self) -> Outcome {
        let [handle, class, buffer, length, needed] = self.arguments()?;
        let token = self.see_token(handle)?;
        let mut data = Vec::new();
        let mut add = |bytes: &[u8]| data.extend_from_slice(bytes);
        // Liste mit Zeigern auf die Kennungen dahinter und je den Merkmalen
        let mut list = |all: &mut dyn Iterator<Item = (&Sid, u64)>| {
            let all: Vec<_> = all.collect();
            add(&(all.len() as u64).to_le_bytes());
            let mut place = 8 + 16 * all.len();
            for (sid, flags) in &all {
                add(&buffer.wrapping_add(place as u64).to_le_bytes());
                add(&flags.to_le_bytes());
                place += sid.bytes().len();
            }
            all.iter().for_each(|(sid, _)| add(sid.bytes()));
        };
        const ENABLED: u64 = 7; // Pflicht, von Anfang an, eingeschaltet
        const DENY_ONLY: u64 = 0x10;
        let logon = |sid: &Sid| if sid.is_logon() { 0xc000_0000 } else { 0 };
        match class as u32 {
            TOKEN_GROUPS => list(&mut token.groups.iter().map(|sid| (sid, ENABLED | logon(sid))).chain(token.denied.iter().map(|sid| (sid, DENY_ONLY | logon(sid))))),
            TOKEN_LOGON_SID => {
                let (sid, enabled) = token.logon().ok_or(Status::NOT_FOUND)?;
                list(&mut core::iter::once((sid, logon(sid) | if enabled { ENABLED } else { DENY_ONLY })));
            }
            TOKEN_STATISTICS => add(&token.statistics()),
            TOKEN_RESTRICTED_SIDS => list(&mut token.limits.iter().map(|sid| (sid, ENABLED))),
            TOKEN_USER => {
                // Zeiger auf die SID direkt dahinter, Merkmale, dann die SID selbst
                add(&buffer.wrapping_add(16).to_le_bytes());
                add(&(if token.user_denied { DENY_ONLY } else { 0 }).to_le_bytes());
                add(token.user.bytes());
            }
            TOKEN_OWNER | TOKEN_PRIMARY_GROUP => {
                add(&buffer.wrapping_add(8).to_le_bytes());
                add(token.user.bytes());
            }
            TOKEN_DEFAULT_DACL => match token.usual_list() {
                None => add(&[0; 8]),
                Some(list) => {
                    add(&buffer.wrapping_add(8).to_le_bytes());
                    add(&list);
                }
            },
            TOKEN_TYPE => add(&(if token.acting.is_some() { 2u32 } else { 1 }).to_le_bytes()),
            TOKEN_IMPERSONATION_LEVEL => add(&token.acting.ok_or(Status::INVALID_INFO_CLASS)?.to_le_bytes()),
            TOKEN_SESSION_ID | TOKEN_MANDATORY_POLICY => add(&1u32.to_le_bytes()),
            TOKEN_IS_RESTRICTED => add(&u32::from(!token.limits.is_empty()).to_le_bytes()),
            TOKEN_HAS_RESTRICTIONS => add(&[(!token.limits.is_empty() || !token.denied.is_empty() || token.user_denied).into()]),
            TOKEN_UI_ACCESS => add(&[0; 4]),
            TOKEN_IS_APP_CONTAINER => add(&u32::from(token.container.is_some()).to_le_bytes()),
            TOKEN_IS_SANDBOXED => add(&u32::from(token.is_confined()).to_le_bytes()),
            TOKEN_CAPABILITIES => list(&mut token.container.iter().flat_map(|container| &container.abilities).map(|sid| (sid, 4))),
            TOKEN_APP_CONTAINER_SID => match &token.container {
                None => add(&[0; 8]),
                Some(container) => {
                    add(&buffer.wrapping_add(8).to_le_bytes());
                    add(container.sid.bytes());
                }
            },
            // Bei Windows zählt das hoch. Hier steht ein Stück der Kennung, das ist auch für jeden anders.
            TOKEN_APP_CONTAINER_NUMBER => add(&token.container.as_ref().map_or(0, |container| {
                container.sid.bytes().last_chunk().map_or(1, |&last| u32::from_le_bytes(last) | 1)
            }).to_le_bytes()),
            TOKEN_IS_LESS_PRIVILEGED => return Err(Status::INVALID_INFO_CLASS),
            TOKEN_ELEVATION_TYPE => add(&accounts::elevation_type(&token).to_le_bytes()),
            TOKEN_ELEVATION => add(&u32::from(token.is_admin()).to_le_bytes()),
            // S-1-16-…, wie bei Windows: hoch für Administratoren, sonst mittel oder tiefer
            TOKEN_INTEGRITY => {
                add(&buffer.wrapping_add(16).to_le_bytes());
                add(&0x60u64.to_le_bytes());
                add(&[1, 1, 0, 0, 0, 0, 0, 16]);
                add(&token.level().to_le_bytes());
            }
            TOKEN_PRIVILEGES => {
                let [held, active] = token.privileges();
                add(&held.count_ones().to_le_bytes());
                for privilege in (0..64u32).filter(|&p| held & 1 << p != 0) {
                    add(&u64::from(privilege).to_le_bytes());
                    // Von Anfang an, und eingeschaltet
                    add(&(1 | if active & 1 << privilege != 0 { 2u32 } else { 0 }).to_le_bytes());
                }
                if held == 0 {
                    add(&[0; SMALLEST_PRIVILEGES as usize - 4]);
                }
            }
            TOKEN_ENVIRONMENT | TOKEN_ENVIRONMENT_FOR_ALL => {
                // Darin stehen vielleicht Zugangsdaten. Die eines anderen sieht nur ein Administrator.
                let own = &self.process().token;
                if token.user != own.user && !own.is_admin() || own.is_confined() && !token.is_confined() {
                    return Err(Status::ACCESS_DENIED);
                }
                accounts::environment(&token, class as u32 == TOKEN_ENVIRONMENT).encode_utf16().for_each(|unit| add(&unit.to_le_bytes()));
            }
            _ => return Err(Status::NOT_IMPLEMENTED),
        }
        write(needed, data.len() as u32)?;
        if (length as u32 as usize) < data.len() {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        user::write_bytes(buffer, &data)?;
        DONE
    }
    fn set_token(&self) -> Outcome {
        let [handle, class, buffer, length] = self.arguments()?;
        let token = self.get_token(handle, TOKEN_ADJUST_DEFAULT)?;
        if class as u32 == TOKEN_IS_LESS_PRIVILEGED {
            return if read::<u32>(buffer)? != 1 { Err(Status::INVALID_PARAMETER) } else { token.make_strict().map(|()| Status::SUCCESS) };
        }
        if class as u32 == TOKEN_DEFAULT_DACL {
            if (length as u32) < 8 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let list = match read(buffer)? {
                0 => None,
                address => Some(security::read_list(address)?),
            };
            return token.set_usual_list(list).map(|()| Status::SUCCESS);
        }
        if class as u32 != TOKEN_INTEGRITY {
            return Err(Status::NOT_IMPLEMENTED);
        }
        if (length as u32) < 16 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let [sid, _]: [u64; 2] = read(buffer)?;
        let sid = security::read_sid(sid)?;
        let level = match sid.bytes() {
            [1, 1, 0, 0, 0, 0, 0, 16, level @ ..] => u32::from_le_bytes(level.try_into().map_err(|_| Status::INVALID_SID)?),
            _ => return Err(Status::INVALID_PARAMETER),
        };
        token.lower(level).map(|()| Status::SUCCESS)
    }
    fn adjust_privileges(&self) -> Outcome {
        const DEFAULT: u32 = 1;
        const ENABLED: u32 = 2;
        const REMOVED: u32 = 4;
        // Mehr als jedes einmal braucht niemand.
        const MOST: u32 = 64;
        let [handle, all_off, new, length, old, needed] = self.arguments()?;
        let token = self.get_token(handle, TOKEN_ADJUST_PRIVILEGES | if old != 0 { TOKEN_QUERY } else { 0 })?;
        let all_off = all_off as u8 != 0;
        let wanted = match (all_off, new) {
            (true, _) => Vec::new(),
            (false, 0) => return Err(Status::INVALID_PARAMETER),
            (false, _) => {
                let count: u32 = read(new)?;
                if count > MOST {
                    return Err(Status::INVALID_PARAMETER);
                }
                (0..u64::from(count)).map(|i| read::<[u32; 3]>(new.wrapping_add(4 + 12 * i))).collect::<Result<Vec<_>, Status>>()?
            }
        };
        // Erst ausrechnen, was sich ändert. Passt das nicht in die alte Liste, bleibt alles, wie es ist.
        let plan = |now: &mut [u64; 2]| {
            let (mut changed, mut all) = (Vec::with_capacity(MOST as usize), true);
            let shown = |now: &[u64; 2], low: u32| DEFAULT | if now[1] & 1 << low != 0 { ENABLED } else { 0 };
            if all_off {
                changed.extend((0..64u32).filter(|&low| now[1] & 1 << low != 0).map(|low| [low, 0, shown(now, low)]));
                now[1] = 0;
            }
            for &[low, high, flags] in &wanted {
                // Die obere Hälfte der Nummer sieht sich auch Windows nicht an.
                if low >= 64 || now[0] & 1 << low == 0 {
                    all = false;
                    continue;
                }
                let bit = 1u64 << low;
                if flags & REMOVED != 0 {
                    now.iter_mut().for_each(|part| *part &= !bit);
                } else if (flags & ENABLED != 0) != (now[1] & bit != 0) {
                    changed.push([low, high, shown(now, low)]);
                    now[1] ^= bit;
                }
            }
            (changed, all)
        };
        loop {
            let before = token.privileges();
            let mut now = before;
            let (changed, all) = plan(&mut now);
            if old != 0 {
                let size = (4 + 12 * changed.len() as u32).max(SMALLEST_PRIVILEGES);
                write(needed, size)?;
                if (length as u32) < size {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                let mut bytes = alloc::vec![0; size as usize];
                bytes[..4].copy_from_slice(&(changed.len() as u32).to_le_bytes());
                for (to, value) in bytes[4..].chunks_exact_mut(4).zip(changed.iter().flatten()) {
                    to.copy_from_slice(&value.to_le_bytes());
                }
                user::write_bytes(old, &bytes)?;
            }
            if token.adjust(before, now) {
                return Ok(if all { Status::SUCCESS } else { Status::NOT_ALL_ASSIGNED });
            }
        }
    }
    /// Weniger Rechte als das alte Token: nie mehr
    fn filter_token(&self) -> Outcome {
        const DISABLE_MAX_PRIVILEGE: u32 = 1;
        const SANDBOX_INERT: u32 = 2;
        const LIMITED_USER: u32 = 4;
        const WRITE_RESTRICTED: u32 = 8;
        const MOST: u32 = 64;
        const CHANGE_NOTIFY: u32 = 23;
        let [handle, flags, deny, dropped, limits, target] = self.arguments()?;
        let flags = flags as u32;
        let (token, access) = self.get_token_granted(handle, TOKEN_DUPLICATE)?;
        if flags & !(DISABLE_MAX_PRIVILEGE | SANDBOX_INERT | LIMITED_USER | WRITE_RESTRICTED) != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        check_memory()?;
        // TOKEN_GROUPS: Anzahl, dann je Zeiger und Merkmale
        let list = |address: u64, plain: bool| {
            let count: u32 = if address == 0 { 0 } else { read(address)? };
            if count > MOST {
                return Err(Status::INVALID_PARAMETER);
            }
            (0..u64::from(count)).map(|i| {
                let [sid, flags]: [u64; 2] = read(address.wrapping_add(8 + 16 * i))?;
                if sid % 4 != 0 {
                    return Err(Status::DATATYPE_MISALIGNMENT);
                }
                if plain && flags as u32 != 0 {
                    return Err(Status::INVALID_PARAMETER);
                }
                security::read_sid(sid)
            }).collect::<Result<Vec<Sid>, Status>>()
        };
        let (mut deny, limits) = (list(deny, false)?, list(limits, true)?);
        let mut gone = if flags & DISABLE_MAX_PRIVILEGE != 0 { !(1 << CHANGE_NOTIFY) } else { 0 };
        if dropped != 0 {
            let count: u32 = read(dropped)?;
            if count > MOST {
                return Err(Status::INVALID_PARAMETER);
            }
            for i in 0..u64::from(count) {
                let [low, high, _]: [u32; 3] = read(dropped.wrapping_add(4 + 12 * i))?;
                gone |= if high == 0 && low < 64 { 1 << low } else { 0 };
            }
        }
        if flags & LIMITED_USER != 0 {
            deny.push(Sid::admins());
        }
        let new = token.restricted(&deny, gone, limits, flags & WRITE_RESTRICTED != 0);
        if flags & LIMITED_USER != 0 {
            let _ = new.lower(security::MEDIUM);
        }
        self.give(self.process(), target, Object::Token(Arc::new(new)), access)
    }
    /// Dasselbe Token in einem AppContainer
    fn contain_token(&self) -> Outcome {
        const MOST: u32 = 1024;
        const ENABLED: u32 = 4;
        let [target, handle, access, attributes, container, count, list, handle_count, _handles] = self.arguments()?;
        let token = self.get_token(handle, TOKEN_DUPLICATE)?;
        // Wer nur ausweist, wird auch im Container nicht zu jemandem, der handelt.
        if token.acting.is_some_and(|level| level < security::IMPERSONATE) {
            return Err(Status::BAD_IMPERSONATION_LEVEL);
        }
        let flags = check_unnamed(attributes)?;
        if handle_count as u32 != 0 || count as u32 > MOST {
            return Err(Status::INVALID_PARAMETER);
        }
        check_memory()?;
        let aligned = |sid: u64| if sid % 4 == 0 { security::read_sid(sid) } else { Err(Status::DATATYPE_MISALIGNMENT) };
        let abilities = (0..u64::from(count as u32)).map(|i| {
            let [sid, flags]: [u64; 2] = read(list.wrapping_add(16 * i))?;
            if flags as u32 & ENABLED == 0 { Err(Status::INVALID_PARAMETER) } else { aligned(sid) }
        }).collect::<Result<Vec<Sid>, Status>>()?;
        let container = security::Container::new(aligned(container)?, abilities)?;
        // Genau darin ist es schon. Dann gibt es wie bei Windows nichts Neues.
        if token.container.as_deref() == Some(&container) {
            write(target, 0u64)?;
            return DONE;
        }
        let new = token.contained(container)?;
        self.create(target, access, Object::Token(Arc::new(new)), flags)
    }
    fn duplicate_token(&self) -> Outcome {
        const PRIMARY: u32 = 1;
        const ACTING: u32 = 2;
        const DELEGATE: u32 = 3;
        let [handle, wanted, attributes, _effective, kind, target] = self.arguments()?;
        let (token, granted) = self.get_token_granted(handle, TOKEN_DUPLICATE)?;
        let [length, _, _, flags, _, quality]: [u64; 6] = if attributes == 0 { [48, 0, 0, 0, 0, 0] } else { read(attributes)? };
        if length as u32 != 48 {
            return Err(Status::INVALID_PARAMETER);
        }
        let level = if quality == 0 { 0 } else { read::<[u32; 2]>(quality)?[1] };
        if level > DELEGATE {
            return Err(Status::BAD_IMPERSONATION_LEVEL);
        }
        let acting = match kind as u32 {
            PRIMARY => None,
            ACTING => Some(level),
            _ => return Err(Status::INVALID_PARAMETER),
        };
        // Aus einem, das nur ausweist, wird keines, mit dem man handeln kann.
        if token.acting.is_some_and(|old| level > old || acting.is_none() && old < security::IMPERSONATE) {
            return Err(Status::BAD_IMPERSONATION_LEVEL);
        }
        check_memory()?;
        let object = Object::Token(Arc::new(token.acting(acting)));
        let access = if wanted as u32 == 0 { granted } else { object.access(wanted as u32)? };
        self.give_as(self.process(), target, object, access, flags as u32 & OBJ_INHERIT != 0)
    }
    /// Hat jemand die Zugriffsliste des Tokens geändert, gilt auch sie.
    fn guarded(token: &Token, who: &Token, object: &Object, wanted: u32) -> Result<u32, Status> {
        let (open, granted) = (token.openable(who), object.access(wanted)?);
        // Was einzeln verlangt ist, muss ganz da sein. Bei „alles, was geht“ zählt der Rest.
        if object.access(wanted & !MAXIMUM_ALLOWED)? & !open != 0 || granted != 0 && granted & open == 0 {
            return Err(Status::ACCESS_DENIED);
        }
        Ok(granted & open)
    }
    /// `attributes`: nur `OBJ_INHERIT` zählt.
    fn open_process_token(&self, handle: u64, wanted: u64, attributes: u64, target: u64) -> Outcome {
        let process = self.get_process(handle, PROCESS_QUERY_LIMITED)?;
        check_memory()?;
        let object = Object::Token(process.token.clone());
        let mut access = Self::guarded(&process.token, &*self.who()?, &object, wanted as u32)?;
        // An fremden gibt es nur etwas anzusehen, außer man darf auch sonst alles mit dem Prozess.
        if !inspect::may_control(self.process(), &process) || process.token.level() > self.process().token.level() {
            if access & !(TOKEN_QUERY | READ_CONTROL) != 0 && wanted as u32 != MAXIMUM_ALLOWED {
                return Err(Status::ACCESS_DENIED);
            }
            access &= TOKEN_QUERY | READ_CONTROL;
        }
        self.give_as(self.process(), target, object, access, attributes as u32 & OBJ_INHERIT != 0)
    }
    fn open_thread_token(&self, handle: u64, access: u64, as_self: u64, attributes: u64, target: u64) -> Outcome {
        let thread = self.get_thread(handle, THREAD_QUERY_LIMITED)?;
        let token = thread.acting.lock().clone().ok_or(Status::NO_TOKEN)?;
        if token.acting == Some(0) {
            return Err(Status::CANT_OPEN_ANONYMOUS);
        }
        // Im eigenen Namen oder in dem, den er gerade vertritt. Der darf vielleicht nicht einmal das.
        if as_self as u8 == 0 && !self.who()?.reaches(&token.user) {
            return Err(Status::ACCESS_DENIED);
        }
        check_memory()?;
        let who = if as_self as u8 == 0 { self.who()? } else { self.process().token.clone() };
        let object = Object::Token(token.clone());
        let access = Self::guarded(&token, &who, &object, access as u32)?;
        self.give_as(self.process(), target, object, access, attributes as u32 & OBJ_INHERIT != 0)
    }
    /// Ab jetzt handelt der Thread im Namen eines anderen, bei 0 wieder im eigenen.
    fn act_as(&self, handle: u64, buffer: u64) -> Outcome {
        let thread = self.get_thread(handle, THREAD_SET_THREAD_TOKEN)?;
        let token = match read::<u64>(buffer)? {
            0 => None,
            token => {
                let token = self.get_token(token, TOKEN_IMPERSONATE)?;
                let wanted = token.acting.ok_or(Status::BAD_TOKEN_TYPE)?;
                match thread.process.token.acting_as(&token) {
                    level if level == wanted => Some(token),
                    level => Some(Arc::new(token.acting(Some(level)))),
                }
            }
        };
        let old = core::mem::replace(&mut *thread.acting.lock(), token);
        drop(old);
        DONE
    }
}

/// Fensterstationen und Desktops, siehe `station`
impl Call<'_> {
    fn get_station(&self, handle: u64, access: u32) -> Result<(Arc<station::Station>, u32), Status> {
        self.get_granted(handle, access, |o| if let Object::Station(station) = o { Some(station) } else { None })
    }
    fn get_desk(&self, handle: u64, access: u32) -> Result<(Arc<Desk>, u32), Status> {
        self.get_granted(handle, access, |o| if let Object::Desk(desk) = o { Some(desk) } else { None })
    }
    /// Die Zwischenablage gehört zur ersten Station. Wer auf einer anderen sitzt, soll damit nicht hinauskommen.
    fn check_clipboard(&self) -> Result<(), Status> {
        let first = self.process().place.lock().as_ref().is_some_and(|place| place.station.is_first());
        first.then_some(()).ok_or(Status::ACCESS_DENIED)
    }
    /// Der gewünschte Desktop für ein neues Programm, wenn der Aufrufer selbst dorthin darf
    fn find_desk(&self, seat: u32, path: &[u16]) -> Option<Arc<Desk>> {
        let path = String::from_utf16(path).ok()?;
        let own = self.process().place.lock().as_ref()?.station.clone();
        station::by_path(&own, seat, &path, &*self.who().ok()?).ok()
    }

    fn open_place(&self) -> Outcome {
        let [target, access, name, flags] = self.arguments()?;
        let (process, token, flags) = (self.process(), self.who()?, flags as u32);
        if flags & !(window::PLACE_CREATE | window::PLACE_INHERIT | window::PLACE_DESKTOP | window::PLACE_INPUT) != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut buffer = [0; 256];
        let name = match name {
            0 => None,
            name => Some(String::from_utf16(read_text(name, &mut buffer)?).map_err(|_| Status::OBJECT_NAME_INVALID)?),
        };
        let name = name.as_deref().filter(|name| !name.is_empty());
        check_memory()?;
        let (creates, seat) = (flags & window::PLACE_CREATE != 0, process.program.seat);
        let (object, may_change) = if flags & window::PLACE_DESKTOP == 0 {
            let (station, may_change) = match (creates, name) {
                (true, name) => station::open_or_create_station(seat, name, &token)?,
                (false, Some(name)) => station::find_station(seat, name, &token)?,
                (false, None) => return Err(Status::INVALID_HANDLE),
            };
            (Object::Station(station), may_change)
        } else {
            let (own, may_create) = {
                let place = process.place.lock();
                let place = place.as_ref().ok_or(Status::INVALID_HANDLE)?;
                (place.station.clone(), place.may_create)
            };
            let (desk, may_change) = if flags & window::PLACE_INPUT != 0 {
                let desk = station::first(seat)?;
                if !Arc::ptr_eq(&desk.station, &own) || !desktop::is_shown(&desk, &process.program) {
                    return Err(Status::ACCESS_DENIED);
                }
                let may_change = desk.admits(&token).ok_or(Status::ACCESS_DENIED)?;
                (desk, may_change)
            } else {
                let name = name.ok_or(Status::INVALID_HANDLE)?;
                if creates {
                    job::forbids(process, NO_DESKTOPS)?;
                    if !may_create {
                        return Err(Status::ACCESS_DENIED);
                    }
                    station::open_or_create_desk(&own, name, &token)?
                } else {
                    station::find_desk(&own, name, &token)?
                }
            };
            (Object::Desk(desk), may_change)
        };
        let inherit = if flags & window::PLACE_INHERIT != 0 { OBJ_INHERIT } else { 0 };
        self.create_found(target, access, (object, may_change), inherit)
    }

    /// Handle für den Ort, an dem man schon ist, mit allem, was man dort darf
    fn own_handle(&self, object: Object, may_change: Option<bool>) -> Result<(u64, u32), Status> {
        let access = if may_change == Some(true) { object.access(MAXIMUM_ALLOWED)? } else { object.access_to_look(MAXIMUM_ALLOWED)? };
        Ok((self.process().handles.lock().insert(object, access, false)?, access))
    }
    fn query_place(&self) -> Outcome {
        let [target, id] = self.arguments()?;
        let (process, id) = (self.process(), id as u32);
        if target == 0 {
            return if process.place.lock().is_some() { DONE } else { Err(Status::OBJECT_NAME_NOT_FOUND) };
        }
        // Vorab prüfen, sonst gäbe es ein Handle, von dem niemand weiß.
        write(target, 0u64)?;
        check_memory()?;
        let chosen = match id {
            0 => None,
            id => {
                let threads = scheduler::seen();
                let thread = threads.iter().map(|(thread, _)| thread).find(|thread| thread.id == id && Arc::ptr_eq(&thread.process, process));
                let chosen = thread.ok_or(Status::INVALID_HANDLE)?.desk.lock().as_ref().map(|chosen| chosen.handle);
                chosen
            }
        };
        let handle = match chosen {
            Some(handle) => handle,
            None => {
                let mut place = process.place.lock();
                let place = place.as_mut().ok_or(Status::INVALID_HANDLE)?;
                if id == 0 && place.station_handle == 0 {
                    place.station_handle = self.own_handle(Object::Station(place.station.clone()), place.station.admits(&process.token))?.0;
                } else if id != 0 && place.desk_handle == 0 {
                    place.desk_handle = self.own_handle(Object::Desk(place.desk.clone()), place.desk.admits(&process.token))?.0;
                }
                if id == 0 { place.station_handle } else { place.desk_handle }
            }
        };
        write(target, handle)?;
        DONE
    }

    fn set_place(&self) -> Outcome {
        let [handle, flags, number] = self.arguments()?;
        let process = self.process();
        match flags as u32 {
            0 => {
                let (station, access) = self.get_station(handle, 0)?;
                let mut place = process.place.lock();
                let place = place.as_mut().ok_or(Status::INVALID_HANDLE)?;
                let old = core::mem::replace(&mut place.station, station);
                (place.station_handle, place.may_create) = (handle, access & window::STATION_CREATE_DESKTOP != 0);
                drop(old);
            }
            window::PLACE_DESKTOP => {
                let (desk, access) = self.get_desk(handle, 0)?;
                if desktop::has_windows(self.thread.id) {
                    return Err(Status::DEVICE_BUSY);
                }
                let first = process.desk().is_some_and(|own| Arc::ptr_eq(&own, &desk));
                write(number, if first { 0 } else { desk.id })?;
                let chosen = Chosen { desk, handle, may_open: access & window::DESKTOP_CREATE_WINDOW != 0 };
                let old = self.thread.desk.lock().replace(chosen);
                drop(old);
            }
            _ => return Err(Status::INVALID_PARAMETER),
        }
        DONE
    }

    /// Den Ort, an dem man gerade ist, schließt man nicht.
    fn close_place(&self) -> Outcome {
        let [handle, flags] = self.arguments()?;
        let process = self.process();
        let is_used = {
            let place = process.place.lock();
            let used = |used: u64| used != 0 && object::number(used) == object::number(handle);
            place.as_ref().is_some_and(|place| used(place.station_handle) || used(place.desk_handle))
        };
        match flags as u32 {
            0 => drop(self.get_station(handle, 0)?),
            window::PLACE_DESKTOP => drop(self.get_desk(handle, 0)?),
            _ => return Err(Status::INVALID_PARAMETER),
        }
        let chosen = |thread: &Thread| thread.desk.lock().as_ref().is_some_and(|chosen| object::number(chosen.handle) == object::number(handle));
        if is_used || scheduler::seen().iter().any(|(thread, _)| Arc::ptr_eq(&thread.process, process) && chosen(thread)) {
            return Err(Status::DEVICE_BUSY);
        }
        let object = process.handles.lock().remove(handle)?;
        drop(object);
        DONE
    }

    fn query_place_information(&self) -> Outcome {
        const FLAGS: u32 = 1;
        const NAME: u32 = 2;
        const KIND: u32 = 3;
        const INPUT: u32 = 6;
        let [handle, class, buffer, length, needed] = self.arguments()?;
        let (object, granted) = self.object(handle)?;
        // Beide haben ihr eigenes Recht zum Nachsehen: WINSTA_READATTRIBUTES und DESKTOP_READOBJECTS
        let (name, kind, needs) = match &object {
            Object::Station(station) => (&station.name, "WindowStation", 2),
            Object::Desk(desk) => (&desk.name, "Desktop", 1),
            _ => return Err(Status::INVALID_HANDLE),
        };
        if granted & needs == 0 {
            return Err(Status::ACCESS_DENIED);
        }
        check_memory()?;
        let text = |text: &str| text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let answer = match (class as u32, &object) {
            (FLAGS, _) => {
                let inherit = *self.process().handles.lock().inherits(handle)?;
                let shown = matches!(&object, Object::Station(station) if station.is_first() && self.process().program.seat != services::SEAT);
                [u32::from(inherit), 0, u32::from(shown)].iter().flat_map(|value| value.to_le_bytes()).collect()
            }
            (NAME, _) => text(name),
            (KIND, _) => text(kind),
            (INPUT, Object::Desk(desk)) => u32::from(desktop::is_shown(desk, &self.process().program)).to_le_bytes().into(),
            _ => {
                if needed != 0 {
                    write(needed, 0u32)?;
                }
                return Err(Status::INVALID_PARAMETER);
            }
        };
        self.give_all(&answer, buffer, length as u32, needed)
    }
    fn list_places(&self) -> Outcome {
        let [station, buffer, length, needed] = self.arguments()?;
        check_memory()?;
        let names = match station {
            0 => station::names(self.process().program.seat, &*self.who()?),
            station => self.get_station(station, window::STATION_ENUM_DESKTOPS)?.0.names(),
        };
        let bytes: Vec<u8> = names.iter().flat_map(|name| name.encode_utf16().chain([0])).flat_map(u16::to_le_bytes).collect();
        self.give_all(&bytes, buffer, length as u32, needed)
    }
    /// Alles oder nichts, und immer, wie viel es ist
    fn give_all(&self, bytes: &[u8], buffer: u64, length: u32, needed: u64) -> Outcome {
        if needed != 0 {
            write(needed, bytes.len() as u32)?;
        }
        if bytes.len() > length as usize {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        if !bytes.is_empty() {
            user::write_bytes(buffer, bytes)?;
        }
        DONE
    }
}

/// Leitungen zwischen Programmen
impl Call<'_> {
    fn get_pipe(&self, handle: u64, access: u32) -> Result<Arc<pipe::End>, Status> {
        self.get(handle, access, |o| if let Object::Pipe(end) = o { Some(end) } else { None })
    }
    fn create_pipe(&self) -> Outcome {
        let [read_target, write_target, attributes, size] = self.arguments()?;
        let attributes = attributes as u32;
        if attributes & !OBJ_INHERIT != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        write(read_target, 0u64)?;
        write(write_target, 0u64)?;
        check_memory()?;
        let ends = pipe::pair(size as u32, self.process().id)?;
        let mut handles = [0; 2];
        let rights = [FILE_READ_DATA | FILE_READ_EA, FILE_WRITE_DATA | FILE_APPEND_DATA | FILE_WRITE_EA];
        let work = || {
            for (i, end) in ends.into_iter().enumerate() {
                let access = rights[i] | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | READ_CONTROL | SYNCHRONIZE;
                handles[i] = self.process().handles.lock().insert(Object::Pipe(Arc::new(end)), access, attributes != 0)?;
            }
            write(read_target, handles[0])?;
            write(write_target, handles[1])
        };
        let result = work();
        if let Err(status) = result {
            // Ganz oder gar nicht
            for handle in handles.into_iter().filter(|&handle| handle != 0) {
                let object = self.process().handles.lock().remove(handle);
                drop(object);
            }
            return Err(status);
        }
        DONE
    }
    fn offer_pipe(&self) -> Outcome {
        let [target, access, attributes, result, share, disposition, options, messages, read_messages, hasty, limit, inbound,
            outbound, timeout] = self.arguments()?;
        let [length, root, name, flags, descriptor, _quality]: [u64; 6] = read(attributes)?;
        if length as u32 != 48 {
            return Err(Status::INVALID_PARAMETER);
        }
        // Ohne einen der beiden Wünsche nach sofortigem Ergebnis sind es Aufträge im Hintergrund.
        let background = options as u32 & (FILE_SYNCHRONOUS_ALERT | FILE_SYNCHRONOUS_NONALERT) == 0;
        if flags as u32 & !(OBJ_CASE_INSENSITIVE | OBJ_INHERIT) != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        let direction = match share as u32 {
            FILE_SHARE_READ => PIPE_OUTBOUND,
            FILE_SHARE_WRITE => PIPE_INBOUND,
            3 => PIPE_DUPLEX,
            _ => return Err(Status::INVALID_PARAMETER),
        };
        let first = match disposition as u32 {
            FILE_CREATE => true,
            FILE_OPEN_IF => false,
            _ => return Err(Status::INVALID_PARAMETER),
        };
        let (messages, modes, limit) = (messages as u32, [read_messages as u32, hasty as u32], limit as u32);
        if messages > 1 || modes[0] > messages || modes[1] > 1 || limit == 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let timeout = read::<i64>(timeout)?;
        if timeout >= 0 {
            return Err(Status::INVALID_PARAMETER); // nur eine Dauer, kein Zeitpunkt
        }
        let mut path = [0u16; MAX_PATH];
        let path = if root == 0 { read_text(name, &mut path)? } else { self.below(root, name, &mut path)? };
        let name = on_drive(path).and_then(pipe_name).ok_or(Status::OBJECT_PATH_SYNTAX_BAD)?;
        let rights = if descriptor == 0 { None } else { Some(security::read_descriptor(descriptor)?) };
        let access = Object::Pipes.access(access as u32)?;
        write(result, [0u64, FILE_CREATED])?;
        write(target, 0u64)?;
        check_memory()?;
        let how = pipe::How { messages: messages == 1, direction, limit, timeout: timeout.unsigned_abs(),
            rooms: [inbound as u32, outbound as u32] };
        let end = pipe::offer(name, how, first, rights, &*self.who()?, self.process().id)?.in_background(background);
        end.set_mode(modes)?;
        self.give_as(self.process(), target, Object::Pipe(Arc::new(end)), access, flags as u32 & OBJ_INHERIT != 0)
    }
    fn open_afd(&self, target: u64, result: u64, request: &fat::Request, inherit: bool) -> Outcome {
        if request.options & FILE_DIRECTORY_FILE != 0 {
            return Err(Status::NOT_A_DIRECTORY);
        }
        if !matches!(request.disposition, FILE_OPEN | FILE_OPEN_IF) {
            return Err(Status::ACCESS_DENIED);
        }
        // Jede Abfrage läuft im Hintergrund.
        if request.options & (FILE_SYNCHRONOUS_ALERT | FILE_SYNCHRONOUS_NONALERT) != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        check_memory()?;
        let device = Object::Afd(Arc::new(network::afd::Device::new()));
        let access = device.access(request.access)?;
        write(result, [0u64, FILE_OPENED])?;
        self.give_as(self.process(), target, device, access, inherit)
    }
    /// Abfragen gehen über das Gerät selbst oder über irgendeinen Anschluss, gefragt wird nach dem in `PollInfo`.
    fn control_device(&self) -> Outcome {
        let [handle, event, routine, context, result, code, input, input_length, output, output_length] = self.arguments()?;
        let object = self.get(handle, 0, Some)?;
        if !matches!(object, Object::Afd(_) | Object::Socket(_)) || code as u32 != IOCTL_AFD_POLL {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        if routine != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        if result % self.word() != 0 {
            return Err(Status::DATATYPE_MISALIGNMENT);
        }
        let is_32 = self.word() == 4;
        let size = if is_32 { POLL_LENGTH_32 } else { size_of::<PollInfo>() } as u32;
        if (input_length as u32) < size || (output_length as u32) < size {
            return Err(Status::INVALID_PARAMETER);
        }
        let info: PollInfo = if is_32 {
            let [low, high, count, exclusive, socket, events, status] = read::<[u32; 7]>(input)?;
            PollInfo { timeout: (u64::from(high) << 32 | u64::from(low)) as i64, count, exclusive, socket: socket.into(), events, status }
        } else {
            read(input)?
        };
        if info.count == 0 || info.events & !POLL_ALL != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        if info.count > 1 {
            return Err(Status::NOT_SUPPORTED);
        }
        let socket = self.get_socket(info.socket, FILE_READ_DATA)?;
        // Wie bei OVERLAPPED zählt das niedrigste Bit nicht zum Handle.
        let event = if event & !1 == 0 { None } else { Some(self.get_event(event & !1, EVENT_MODIFY_STATE)?) };
        check_memory()?;
        let (origin, port) = match &object {
            Object::Afd(device) => (device.origin(), device.binding.lock().target()),
            Object::Socket(through) => (through.0.origin(), through.0.port()?),
            _ => return Err(Status::INVALID_DEVICE_REQUEST),
        };
        self.write_overlapped(result, Status::PENDING)?;
        let order = network::afd::Order { info, result, output, event, context, deadline: deadline(info.timeout) };
        let done = network::afd::start(&socket, origin, port, self.process(), self.thread.id, order);
        if let Err(status) = done {
            self.write_overlapped(result, status)?;
        }
        done
    }
    /// Ein Client öffnet die Pipe wie eine Datei. Ohne Namen ist es der Ort, an dem man auf eine freie wartet.
    fn open_pipe(&self, name: &[u16], target: u64, result: u64, request: &fat::Request, quality: u64, inherit: bool) -> Outcome {
        if request.options & FILE_DIRECTORY_FILE != 0 {
            return Err(Status::NOT_A_DIRECTORY);
        }
        if request.disposition == FILE_CREATE {
            return Err(Status::ACCESS_DENIED);
        }
        let access = Object::Pipes.access(request.access)?;
        write(result, [0u64, FILE_OPENED])?;
        write(target, 0u64)?;
        if name.is_empty() {
            return self.give_as(self.process(), target, Object::Pipes, access, inherit);
        }
        let background = request.options & (FILE_SYNCHRONOUS_ALERT | FILE_SYNCHRONOUS_NONALERT) == 0;
        let who = self.who()?;
        let guise = match quality {
            0 => pipe::Guise::USUAL,
            place => {
                // SECURITY_QUALITY_OF_SERVICE: Länge, Stufe, dahinter je ein Byte: folgen, nur das Nötige
                let [length, level, how]: [u32; 3] = read(place)?;
                if length != 12 {
                    return Err(Status::INVALID_PARAMETER);
                }
                if level > 3 {
                    return Err(Status::BAD_IMPERSONATION_LEVEL);
                }
                // Eine eigene Kopie: Was er später noch an seinem Token ändert, zählt nicht mehr.
                let fixed = (how & 0xff == 0).then(|| Arc::new(Token::clone(&who)));
                pipe::Guise { level, fixed }
            }
        };
        let end = pipe::connect(name, access, &who, self.process().id, &guise)?.in_background(background);
        self.give_as(self.process(), target, Object::Pipe(Arc::new(end)), access, inherit)
    }
    fn read_pipe(&self, end: &pipe::End, result: &dyn Fn(u64) -> Result<(), Status>, buffer: u64, length: usize) -> Outcome {
        check_memory()?;
        let mut bytes = zeroed(length.min(pipe::MOST))?;
        let (count, more) = end.read(&mut bytes)?;
        if count > 0 {
            user::write_bytes(buffer, &bytes[..count])?;
        }
        self.process().traffic.add(inspect::READ, count as u64);
        result(count as u64)?;
        Ok(if more { Status::BUFFER_OVERFLOW } else { Status::SUCCESS })
    }
    fn control_pipe(&self) -> Outcome {
        let [handle, event, routine, _context, result, code, input, input_length, output, output_length] = self.arguments()?;
        // Wie unter Windows noch vor dem Handle
        if self.process().rules.has(rules::CONTROL) && !rules::is_harmless_order(code as u32) {
            return Err(Status::ACCESS_DENIED);
        }
        if event != 0 || routine != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        let (input_length, output_length) = (input_length as u32 as usize, output_length as u32 as usize);
        write(result, [0u64; 2])?;
        let mut used = 0;
        let mut status = Status::SUCCESS;
        match code as u32 {
            FSCTL_PIPE_LISTEN => self.get_pipe(handle, 0)?.listen()?,
            FSCTL_PIPE_IMPERSONATE => {
                // Eine Datei kennt den Auftrag nicht, was sich gar nicht lesen lässt, ist etwas anderes.
                let end = self.get(handle, 0, |o| match o {
                    Object::Pipe(end) => Some(Some(end)),
                    Object::File(_) | Object::Share(_) => Some(None),
                    _ => None,
                })?.ok_or(Status::INVALID_DEVICE_REQUEST)?;
                let token = end.guise()?;
                check_memory()?;
                let level = self.process().token.acting_as(&token);
                let token = Arc::new(token.acting(Some(level)));
                let old = self.thread.acting.lock().replace(token);
                drop(old);
            }
            FSCTL_PIPE_DISCONNECT => self.get_pipe(handle, 0)?.disconnect()?,
            FSCTL_PIPE_PEEK => {
                let end = self.get_pipe(handle, FILE_READ_DATA)?;
                let room = output_length.checked_sub(PEEK_HEAD).ok_or(Status::INFO_LENGTH_MISMATCH)?;
                check_memory()?;
                let mut bytes = zeroed(room.min(pipe::MOST))?;
                let seen = end.peek(&mut bytes)?;
                write(output, [end.info()[8], seen.available as u32, seen.messages, seen.length as u32])?;
                if seen.count > 0 {
                    user::write_bytes(output.wrapping_add(PEEK_HEAD as u64), &bytes[..seen.count])?;
                }
                used = PEEK_HEAD + seen.count;
                if seen.length > seen.count {
                    status = Status::BUFFER_OVERFLOW;
                }
            }
            FSCTL_PIPE_TRANSCEIVE => {
                let end = self.get_pipe(handle, FILE_READ_DATA | FILE_WRITE_DATA)?;
                check_memory()?;
                let mut bytes = zeroed(output_length.min(pipe::MOST))?;
                let mut from = input;
                let (count, more) = end.transact(input_length, Some(&self.face()), |piece| {
                    if !piece.is_empty() {
                        user::read_bytes(from, piece)?;
                    }
                    from = from.wrapping_add(piece.len() as u64);
                    Ok(())
                }, &mut bytes)?;
                if count > 0 {
                    user::write_bytes(output, &bytes[..count])?;
                }
                self.process().traffic.add(inspect::WRITE, input_length as u64);
                self.process().traffic.add(inspect::READ, count as u64);
                used = count;
                if more {
                    status = Status::BUFFER_OVERFLOW;
                }
            }
            FSCTL_PIPE_PROCESSES => {
                if output_length < 8 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                write(output, self.get_pipe(handle, 0)?.processes()?)?;
                used = 8;
            }
            FSCTL_PIPE_CLIENT => {
                if output_length < 8 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let [process, rank, account] = self.get_pipe(handle, 0)?.client()?;
                if output_length >= 12 {
                    write(output, [process, rank, account])?;
                    used = 12;
                } else {
                    write(output, [process, rank])?;
                    used = 8;
                }
            }
            FSCTL_PIPE_WAIT => {
                self.get(handle, 0, |o| matches!(o, Object::Pipes).then_some(()))?;
                let mut data = [0u8; WAIT_HEAD + 2 * 256];
                let data = data.get_mut(..input_length).filter(|data| data.len() >= WAIT_HEAD).ok_or(Status::INVALID_PARAMETER)?;
                user::read_bytes(input, data)?;
                let (head, name) = data.split_at(WAIT_HEAD);
                let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
                let time = (u64::from(number(0)) | u64::from(number(4)) << 32) as i64;
                let name = name.get(..number(8) as usize).filter(|name| name.len() % 2 == 0).ok_or(Status::INVALID_PARAMETER)?;
                let name: Vec<u16> = name.chunks(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect();
                let timeout = match (head[12], time) {
                    (0, _) => None,
                    (_, i64::MIN) => Some(u64::MAX),
                    (_, ..0) => Some(time.unsigned_abs()),
                    _ => return Err(Status::INVALID_PARAMETER),
                };
                pipe::wait_free(&name, timeout, &*self.who()?)?;
            }
            _ => {
                // Erst zählt, ob dort überhaupt eine Datei ist, dann der Auftrag.
                self.get(handle, 0, |o| matches!(o, Object::File(_) | Object::Share(_) | Object::Pipe(_) | Object::Pipes | Object::Console(_) | Object::Null
                    | Object::Afd(_) | Object::Socket(_)).then_some(()))?;
                return Err(Status::INVALID_DEVICE_REQUEST);
            }
        }
        write(result, [0u64, used as u64])?;
        Ok(status)
    }
}
fn zeroed(length: usize) -> Result<Vec<u8>, Status> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length).map_err(|_| Status::NO_MEMORY)?;
    bytes.resize(length, 0);
    Ok(bytes)
}
/// Was hinter `pipe\` steht
fn pipe_name(path: &[u16]) -> Option<&[u16]> {
    let (folder, name) = path.split_at_checked(5)?;
    folder.iter().zip(*b"PIPE\\").all(|(&c, wanted)| fat::name::upper(c) == wanted.into()).then_some(name)
}

/// Ganze Seiten von `start` bis zum Ende des gewünschten Bereichs.
impl Call<'_> {
    fn get_socket(&self, handle: u64, access: u32) -> Result<Arc<network::Socket>, Status> {
        self.get(handle, access, |o| if let Object::Socket(s) = o { Some(s.0.clone()) } else { None })
    }
    fn socket(&self, number: u32) -> Outcome {
        let first = self.argument(1)?;
        match number {
            NyuCreateSocket => {
                let kind = self.argument(2)? as u32;
                if kind & !(SOCKET_STREAM | SOCKET_SIX) != 0 {
                    return Err(Status::INVALID_PARAMETER);
                }
                check_memory()?;
                self.give_socket(first, network::Socket::new(self.process(), kind & SOCKET_STREAM != 0, kind & SOCKET_SIX != 0)?)
            }
            NyuControlSocket => {
                let [_, action, address, value] = self.arguments()?;
                let address = if address == 0 { SocketAddress::default() } else { read(address)? };
                self.get_socket(first, FILE_WRITE_DATA)?.control(self.process(), action as u32, address, value as u32)?;
                DONE
            }
            NyuAcceptSocket => {
                let [_, target, from] = self.arguments()?;
                let listener = self.get_socket(first, FILE_READ_DATA)?;
                write(from, SocketAddress::default())?;
                check_memory()?;
                let (socket, address) = listener.accept()?;
                self.give_socket(target, socket)?;
                write(from, address)?;
                DONE
            }
            NyuSendSocket => {
                let [_, data, length, to, sent] = self.arguments()?;
                let socket = self.get_socket(first, FILE_WRITE_DATA)?;
                let to = if to == 0 { None } else { Some(read(to)?) };
                // Mehr nimmt eine Verbindung auf einmal nicht, und ein UDP-Paket ist nie so groß.
                let length = (length as u32 as usize).min(PIECE);
                check_memory()?;
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(length).map_err(|_| Status::NO_MEMORY)?;
                bytes.resize(length, 0);
                if length > 0 {
                    user::read_bytes(data, &mut bytes)?;
                }
                write(sent, 0u32)?;
                write(sent, socket.send(self.process(), &bytes, to)? as u32)?;
                DONE
            }
            NyuReceiveSocket => {
                let [_, data, room, keep, from, length] = self.arguments()?;
                let socket = self.get_socket(first, FILE_READ_DATA)?;
                // Vorab prüfen, Abgeholtes wäre sonst verloren.
                write(length, 0u32)?;
                write(from, SocketAddress::default())?;
                let room = (room as u32 as usize).min(PIECE);
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(room).map_err(|_| Status::NO_MEMORY)?;
                bytes.resize(room, 0);
                let (count, address) = socket.receive(&mut bytes, keep as u32 != 0)?;
                if count.min(room) > 0 {
                    user::write_bytes(data, &bytes[..count.min(room)])?;
                }
                write(from, address)?;
                write(length, count as u32)?;
                DONE
            }
            NyuQuerySocket => {
                write(self.argument(2)?, self.get_socket(first, FILE_READ_DATA)?.info()?)?;
                DONE
            }
            NyuPollSockets => {
                let [_, count, timeout] = self.arguments()?;
                let count = count as u32;
                if count == 0 || count > MOST_POLLED {
                    return Err(Status::INVALID_PARAMETER);
                }
                let deadline = if timeout == 0 { FOREVER } else { deadline(read(timeout)?) };
                let place = |i: u32| first.wrapping_add(u64::from(i) * size_of::<SocketPoll>() as u64);
                check_memory()?;
                let (mut sockets, mut entries) = (Vec::new(), Vec::new());
                for i in 0..count {
                    let entry: SocketPoll = read(place(i))?;
                    sockets.push(self.get_socket(entry.socket, FILE_READ_DATA)?);
                    entries.push(entry);
                }
                let ready = network::poll(&sockets, &mut entries, deadline)?;
                for (i, entry) in entries.into_iter().enumerate() {
                    write(place(i as u32), entry)?;
                }
                Ok(if ready == 0 { Status::TIMEOUT } else { Status::SUCCESS })
            }
            NyuWatchSocket => {
                let [_, event, mask] = self.arguments()?;
                let event = if event == 0 { None } else { Some(self.get_event(event, EVENT_MODIFY_STATE)?) };
                self.get_socket(first, FILE_READ_DATA)?.watch(event, mask as u32)?;
                DONE
            }
            NyuReadSocketEvents => {
                let [_, event, target] = self.arguments()?;
                let socket = self.get_socket(first, FILE_READ_DATA)?;
                write(target, [0u32; 2])?;
                // Erst zurücksetzen, sonst ginge verloren, was gerade jetzt geschieht.
                if event != 0 {
                    self.get_event(event, EVENT_MODIFY_STATE)?.reset();
                }
                write(target, socket.happened()?)?;
                DONE
            }
            NyuStartRequest => {
                let [_, request, count] = self.arguments()?;
                let request: SocketRequest = read(request)?;
                let (object, granted) = self.object(first)?;
                let access = match (&object, request.kind) {
                    (Object::Pipe(end), _) if !end.is_background() => return Err(Status::OBJECT_TYPE_MISMATCH),
                    (Object::File(file), _) if !file.background => return Err(Status::OBJECT_TYPE_MISMATCH),
                    (Object::Share(file), _) if !file.background => return Err(Status::OBJECT_TYPE_MISMATCH),
                    (Object::Pipe(_), REQUEST_ACCEPT) => u32::MAX, // Auf einen Client warten darf jeder, der die Pipe anbietet.
                    (Object::Pipe(_) | Object::File(_) | Object::Share(_) | Object::Socket(_), REQUEST_RECEIVE | REQUEST_ACCEPT) => FILE_READ_DATA,
                    (Object::Pipe(_) | Object::File(_) | Object::Share(_), _) => FILE_WRITE_DATA | FILE_APPEND_DATA,
                    (Object::Socket(_), _) => FILE_WRITE_DATA,
                    _ => return Err(Status::OBJECT_TYPE_MISMATCH),
                };
                if granted & access == 0 {
                    return Err(Status::ACCESS_DENIED);
                }
                write(count, 0u32)?;
                if request.overlapped % self.word() != 0 {
                    return Err(Status::DATATYPE_MISALIGNMENT);
                }
                if request.count > MOST_BUFFERS {
                    return Err(Status::INVALID_PARAMETER);
                }
                check_memory()?;
                let mut buffers: Vec<SocketBuffer> = Vec::new();
                buffers.try_reserve_exact(request.count as usize).map_err(|_| Status::NO_MEMORY)?;
                for i in 0..u64::from(request.count) {
                    buffers.push(read(request.buffers.wrapping_add(i * size_of::<SocketBuffer>() as u64))?);
                }
                let port = if request.port == 0 { None } else { Some(self.get_completion(request.port)?) };
                let event = if port.is_some() { 0 } else { self.read_overlapped(request.overlapped)?.1 };
                // Das niedrigste Bit sagt nur, dass nichts an den Port soll.
                let (event, quiet) = (event & !1, event & 1 != 0);
                let event = if event == 0 { None } else { Some(self.get_event(event, EVENT_MODIFY_STATE)?) };
                let is_socket = matches!(object, Object::Socket(_));
                let part = if is_socket && request.kind == REQUEST_TRANSMIT && request.target != 0 {
                    let file = self.get_file(request.target, FILE_READ_DATA)?;
                    if file.is_directory() {
                        return Err(Status::INVALID_DEVICE_REQUEST);
                    }
                    let start = self.read_overlapped(request.overlapped)?.0 as u64;
                    let left = u64::from(file.size()).saturating_sub(start);
                    Some(network::requests::Part { file, start, length: if request.size == 0 { left } else { left.min(request.size) } })
                } else {
                    None
                };
                let target = if is_socket && request.kind == REQUEST_ACCEPT { Some(self.get_socket(request.target, FILE_READ_DATA)?) } else { None };
                self.write_overlapped(request.overlapped, Status::PENDING)?;
                let order = Order { request, buffers, event, quiet, context: request.overlapped, port, target, part };
                let result = match &object {
                    Object::Socket(socket) => socket.0.start(self.process(), self.thread.id, order),
                    Object::Pipe(end) => end.start(self.process(), self.thread.id, &self.face(), order),
                    Object::File(file) => self.start_file(&file.binding, order, |kind, data, length, offset| match kind {
                        REQUEST_RECEIVE => self.read_at(file, data, length, Some(offset)),
                        _ => self.write_at(file, data, length.into(), offset, granted & FILE_WRITE_DATA == 0),
                    }),
                    Object::Share(file) => self.start_file(&file.binding, order, |kind, data, length, offset| match kind {
                        REQUEST_RECEIVE => self.read_share(file, data, length, Some(offset)),
                        _ => self.write_share(file, data, length.into(), offset, granted & FILE_WRITE_DATA == 0),
                    }),
                    _ => Err(Status::OBJECT_TYPE_MISMATCH),
                };
                match result {
                    Ok((status, bytes)) => {
                        write(count, bytes)?;
                        Ok(status)
                    }
                    Err(status) => {
                        self.write_overlapped(request.overlapped, status)?;
                        Err(status)
                    }
                }
            }
            NyuCancelRequest => {
                let [_, overlapped, own] = self.arguments()?;
                if own as u32 == nt::net::CANCEL_THREAD {
                    let thread = self.get_thread(first, THREAD_TERMINATE)?;
                    return if scheduler::call_off(&thread) { DONE } else { Err(Status::NOT_FOUND) };
                }
                let wanted = Some(overlapped).filter(|&overlapped| overlapped != 0);
                let thread = (own as u32 != 0).then_some(self.thread.id);
                match self.get(first, 0, Some)? {
                    Object::Pipe(end) => end.cancel(self.process().id, wanted, thread)?,
                    Object::Afd(device) => network::requests::cancel(device.origin(), self.process().id, wanted, thread)?,
                    // Was eine Datei tut, ist immer schon fertig.
                    Object::File(_) | Object::Share(_) => return Err(Status::NOT_FOUND),
                    _ => self.get_socket(first, SYNCHRONIZE)?.cancel(self.process().id, wanted, thread)?,
                }
                DONE
            }
            NyuBindSocket => {
                let [_, port, key, mode] = self.arguments()?;
                let port = if port == 0 { None } else { Some(self.get_completion(port)?) };
                match self.get(first, 0, Some)? {
                    Object::Pipe(end) if end.is_background() => end.binding.lock().bind(port, key, mode as u32)?,
                    Object::File(file) if file.background => file.binding.lock().bind(port, key, mode as u32)?,
                    Object::Share(file) if file.background => file.binding.lock().bind(port, key, mode as u32)?,
                    Object::Share(_) => return Err(Status::INVALID_PARAMETER),
                    Object::Afd(device) => device.binding.lock().bind(port, key, mode as u32)?,
                    // Gewöhnlich geöffnet, da gibt es nichts zu melden.
                    Object::Pipe(_) => return Err(Status::INVALID_PARAMETER),
                    Object::File(file) if !file.is_directory() || !file.overlapped => return Err(Status::INVALID_PARAMETER),
                    // Ohne Port und Regel ist es die Frage, ob der Kernel die Aufträge erledigt. Bei Ordnern tut er es nicht.
                    Object::File(file) if port.is_some() || mode != 0 => file.binding.lock().bind(port, key, mode as u32)?,
                    _ => self.get_socket(first, SYNCHRONIZE)?.bind_port(port, key, mode as u32)?,
                }
                DONE
            }
            NyuWaitRequest => {
                let [_, timeout] = self.arguments()?;
                let deadline = if timeout == 0 { FOREVER } else { deadline(read(timeout)?) };
                let ready = || Ok(read::<u64>(first)? as u32 != Status::PENDING.0);
                Ok(if delivery::wait(self.process().id, first, deadline, ready)? { Status::SUCCESS } else { Status::TIMEOUT })
            }
            _ => Err(Status::INVALID_SYSTEM_SERVICE),
        }
    }
    fn give_socket(&self, target: u64, socket: network::Socket) -> Outcome {
        self.give(self.process(), target, Object::Socket(Arc::new(network::Opened(Arc::new(socket)))), SYNCHRONIZE | FILE_READ_DATA | FILE_WRITE_DATA)
    }
}

fn pages(start: u64, base: u64, size: u64) -> Result<u64, Status> {
    let end = base.checked_add(size).filter(|&end| end <= user::END);
    Ok(end.ok_or(Status::INVALID_PARAMETER)?.next_multiple_of(PAGE) - start)
}

/// Der Name einer Bibliothek unter `KNOWN_LIBRARIES`
fn known_library(attributes: u64, buffer: &mut [u16; MAX_PATH]) -> Result<Option<&[u16]>, Status> {
    let [length, root, name, flags, ..]: [u64; 6] = read(attributes)?;
    if length as u32 != 48 || root != 0 || name == 0 || flags as u32 & !OBJ_CASE_INSENSITIVE != 0 {
        return Ok(None); // Darüber urteilt `object_name`.
    }
    let text = read_text(name, buffer)?;
    let starts = text.len() > KNOWN_LIBRARIES.len() && text.iter().zip(KNOWN_LIBRARIES.bytes()).all(|(&c, wanted)| c == wanted.into());
    if !starts {
        return Ok(None);
    }
    let name = &text[KNOWN_LIBRARIES.len()..];
    let ending = name.len().checked_sub(4).map(|at| &name[at..]);
    let is_library = ending.is_some_and(|ending| ending.iter().zip(*b".dll").all(|(&c, wanted)| c == wanted.into() || c | 0x20 == wanted.into()));
    if !is_library || name.iter().any(|&c| matches!(u8::try_from(c), Ok(b'\\' | b'/' | b':'))) {
        return Err(Status::OBJECT_NAME_NOT_FOUND);
    }
    Ok(Some(name))
}

impl Call<'_> {
    /// Name eines Objekts hinter dem gemeinsamen Ordner, falls es einen hat, und die Merkmale. Leer: der Ordner selbst
    fn object_name<'a>(&self, attributes: u64, buffer: &'a mut [u16; MAX_PATH]) -> Result<(Option<&'a [u16]>, u32), Status> {
        const SEPARATOR: u16 = b'\\' as u16;
        if attributes == 0 {
            return Ok((None, 0));
        }
        let [length, root, name, flags, _security, _quality]: [u64; 6] = read(attributes)?;
        let flags = flags as u32;
        if length as u32 != 48 {
            return Err(Status::INVALID_PARAMETER);
        }
        if flags & !(OBJ_CASE_INSENSITIVE | OBJ_INHERIT | OBJ_OPENIF) != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        if name == 0 {
            return if root == 0 { Ok((None, flags)) } else { Err(Status::OBJECT_NAME_INVALID) };
        }
        let name = if root != 0 {
            // Ein Handle auf einen Ordner sagt nur, wo es losgeht. Was man dort darf, entscheidet `check_folder` wie sonst auch.
            let folder = self.get(root, 0, |o| if let Object::Folder(folder) = o { Some(folder) } else { None })?;
            let start = folder.path.len();
            let (front, back) = buffer.split_at_mut_checked(start).ok_or(Status::NAME_TOO_LONG)?;
            front.copy_from_slice(&folder.path);
            let length = read_text(name, back)?.len();
            if length == 0 {
                // Ohne Namen heißt auch hier ohne Namen.
                return Ok((None, flags));
            }
            if back[0] == SEPARATOR {
                return Err(Status::OBJECT_PATH_SYNTAX_BAD);
            }
            &buffer[..start + length]
        } else {
            let text = read_text(name, buffer)?;
            // Die eigene Sitzung trägt die Nummer des Kontos am Schreibtisch, als die erste zählt sie auch.
            let session = |number: u32| SESSION_NAMES.map(|[front, back]| alloc::format!("{front}{number}{back}"));
            let starts = [String::from(SHARED_NAMES)].into_iter().chain(session(1)).chain(session(self.process().program.seat));
            let begins = |start: &str| text.iter().map(|&c| u32::from(c)).chain([u32::from(SEPARATOR)]).zip(start.bytes()).filter(|&(c, wanted)| c == wanted.into()).count() == start.len();
            let start = { starts }.find(|start| begins(start)).ok_or(Status::OBJECT_PATH_SYNTAX_BAD)?;
            // `\BaseNamedObjects` geht auch ohne Strich am Ende.
            &text[start.len().min(text.len())..]
        };
        if name.last() == Some(&SEPARATOR) {
            return Err(Status::OBJECT_NAME_INVALID);
        }
        Ok((Some(name), flags))
    }
}

/// Merkmale beim Öffnen einer Datei
fn check_file_flags(flags: u32) -> Result<(), Status> {
    const KNOWN: u32 = 0x1ff2; // OBJ_VALID_ATTRIBUTES
    match flags {
        _ if flags & !KNOWN != 0 => Err(Status::INVALID_PARAMETER),
        _ if flags & !(OBJ_CASE_INSENSITIVE | OBJ_INHERIT | OBJ_DONT_REPARSE) != 0 => Err(Status::NOT_SUPPORTED),
        _ => Ok(()),
    }
}

/// Für Objekte ohne Namen. Liefert die Merkmale.
fn check_unnamed(attributes: u64) -> Result<u32, Status> {
    if attributes != 0 {
        let [length, root, name, flags, _security, _quality]: [u64; 6] = read(attributes)?;
        if length as u32 != 48 {
            return Err(Status::INVALID_PARAMETER);
        }
        if root != 0 || name != 0 || flags as u32 & !(OBJ_CASE_INSENSITIVE | OBJ_INHERIT) != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        return Ok(flags as u32);
    }
    Ok(0)
}

fn protection_of(rights: Rights) -> u32 {
    match rights {
        Rights::Read => PAGE_READONLY,
        Rights::Write => PAGE_READWRITE,
        Rights::Execute => PAGE_EXECUTE_READ,
        Rights::Both => PAGE_EXECUTE_READWRITE,
        Rights::Nothing => PAGE_NOACCESS,
        Rights::Guard => PAGE_READWRITE | PAGE_GUARD,
    }
}

/// `.` and `..`
const DOTS: u64 = 2;
/// Wo der Name steht, wenn ein Ordner so aufgelistet wird
fn name_start(class: u32) -> Result<usize, Status> {
    Ok(match class {
        FILE_NAMES_INFORMATION => 12,
        FILE_DIRECTORY_INFORMATION => 64,
        FILE_FULL_DIRECTORY_INFORMATION => 68,
        FILE_ID_FULL_DIRECTORY_INFORMATION => 80,
        FILE_BOTH_DIRECTORY_INFORMATION => 94,
        FILE_ID_BOTH_DIRECTORY_INFORMATION => 104,
        _ => return Err(Status::INVALID_INFO_CLASS),
    })
}
/// Was vor dem Namen steht. Die ersten 64 Bytes sind überall gleich und schon da. Erweiterte Merkmale und kurze Namen gibt es hier nicht.
fn list_head(class: u32, head: &mut [u8; 104], number: u64) -> &[u8] {
    match class {
        FILE_NAMES_INFORMATION => head.copy_within(60..64, 8),
        FILE_ID_FULL_DIRECTORY_INFORMATION => head[72..80].copy_from_slice(&number.to_le_bytes()),
        FILE_ID_BOTH_DIRECTORY_INFORMATION => head[96..104].copy_from_slice(&number.to_le_bytes()),
        _ => {}
    }
    &head[..name_start(class).unwrap_or(64)]
}

/// Somebody wants to hear of the first access. Here that is only possible for memory one may write to.
const PAGE_GUARD: u32 = 0x100;
const WARNING: u32 = PAGE_READWRITE | PAGE_GUARD;
fn rights(protection: u32) -> Result<Rights, Status> {
    let protection = match protection & !PAGE_TARGETS_INVALID {
        runs @ (PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE) => runs,
        _ => protection,
    };
    match protection {
        PAGE_NOACCESS => Ok(Rights::Nothing),
        PAGE_READONLY => Ok(Rights::Read),
        PAGE_READWRITE => Ok(Rights::Write),
        PAGE_EXECUTE | PAGE_EXECUTE_READ => Ok(Rights::Execute),
        PAGE_EXECUTE_READWRITE => Ok(Rights::Both),
        WARNING => Ok(Rights::Guard),
        _ => Err(Status::INVALID_PAGE_PROTECTION),
    }
}

/// NT-Zeitangabe in 100 ns: negativ = ab jetzt, sonst Datum und Uhrzeit.
fn deadline(time: i64) -> u64 {
    let wait = match time {
        ..0 => time.unsigned_abs(),
        _ => (time as u64).saturating_sub(SystemTime::now().0),
    };
    time::now().saturating_add(wait.saturating_mul(100))
}

/// Länge ohne ein am Ende abgeschnittenes UTF-8-Zeichen.
fn whole_characters(bytes: &[u8]) -> usize {
    match core::str::from_utf8(bytes) {
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        _ => bytes.len(),
    }
}

/// Liest einen Text dieser Länge in Bytes.
fn read_units(address: u64, length: u64) -> Result<Vec<u16>, Status> {
    let count = length as usize / 2;
    let mut units = Vec::new();
    if length % 2 != 0 {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    {
        // Nur nacheinander, sonst prüfen viele Threads zugleich und nehmen danach doch die Reserve.
        static ONE: scheduler::Mutex<()> = scheduler::Mutex::new(());
        let _one = ONE.lock();
        process::check_room(length as usize)?;
        // Zwei mehr, damit das Ende noch Platz hat.
        units.try_reserve_exact(count + 2).map_err(|_| Status::NO_MEMORY)?;
    }
    units.resize(count, 0);
    if count > 0 {
        user::read_bytes(address, unsafe { core::slice::from_raw_parts_mut(units.as_mut_ptr().cast(), 2 * count) })?;
    }
    Ok(units)
}

/// Liest eine UNICODE_STRING: Länge in Bytes, dann Zeiger auf den Text.
fn read_text(address: u64, buffer: &mut [u16]) -> Result<&mut [u16], Status> {
    let [lengths, text]: [u64; 2] = read(address)?;
    let length = usize::from(lengths as u16);
    if length % 2 != 0 {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    let units = buffer.get_mut(..length / 2).ok_or(Status::NAME_TOO_LONG)?;
    if length > 0 {
        let bytes = unsafe { core::slice::from_raw_parts_mut(units.as_mut_ptr().cast(), length) };
        user::read_bytes(text, bytes)?;
    }
    Ok(units)
}
/// Liest eine Liste von MEM_EXTENDED_PARAMETER. Daraus zählen nur die Grenzen für die Adresse, und wer keine nennt, bekommt `None`.
/// Speicherknoten gibt es nur einen. `stepped`: Darf auch die Ausrichtung dabeistehen?
fn read_reach(list: u64, count: u32, stepped: bool) -> Result<Option<Reach>, Status> {
    const REACH: u64 = 1;
    const NODE: u64 = 2;
    const LAST: u64 = 6;
    if (list == 0) != (count == 0) || count > 2 {
        return Err(Status::INVALID_PARAMETER);
    }
    let (mut reach, mut seen) = (None, 0u64);
    for i in 0..u64::from(count) {
        let [kind, value]: [u64; 2] = read(list.checked_add(16 * i).ok_or(Status::ACCESS_VIOLATION)?)?;
        if kind > LAST && !stepped {
            return Err(Status::ACCESS_VIOLATION); // That is what Windows says about views.
        }
        if !matches!(kind, REACH | NODE) || seen & 1 << kind != 0 || kind == NODE && value as u32 != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        seen |= 1 << kind;
        if kind == NODE {
            continue;
        }
        let [low, last, step]: [u64; 3] = read(value)?;
        let high = if last == 0 { user::END } else { last.checked_add(1).ok_or(Status::INVALID_PARAMETER)? };
        let fine = low % GRANULARITY == 0 && high % PAGE == 0 && low < high && high <= user::END
            && (step == 0 || stepped && step.is_power_of_two() && step >= GRANULARITY);
        if !fine {
            return Err(Status::INVALID_PARAMETER);
        }
        reach = Some(Reach { low, high, step: step.max(GRANULARITY) }).filter(|_| [low, last, step] != [0; 3]);
    }
    Ok(reach)
}
/// So heißt ein Laufwerk als Gerät. Bei Windows zählt die Nummer die Datenträger, hier den Buchstaben: C ist 3.
const VOLUME: &str = r"\Device\HarddiskVolume";
/// Macht aus `\??\C:\Datei` und `\Device\HarddiskVolume3\Datei` dasselbe: `C:\Datei`.
fn on_drive(path: &mut [u16]) -> Option<&[u16]> {
    if path.starts_with(&[b'\\', b'?', b'?', b'\\'].map(u16::from)) {
        return Some(&path[4..]);
    }
    // The device that swallows everything, for `/dev/null` in Git Bash
    const NULL: &str = r"\Device\Null";
    if path.len() == NULL.len() && path.iter().zip(NULL.bytes()).all(|(&unit, c)| u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&c))) {
        path[..3].copy_from_slice(&b"NUL".map(u16::from));
        return Some(&path[..3]);
    }
    // Der Ort aller Pipes als Gerät: `\Device\NamedPipe\name` ist `PIPE\name`.
    const PIPES: &str = r"\Device\NamedPipe\";
    let end = PIPES.len().min(path.len());
    if end + 1 >= PIPES.len() && path.iter().zip(PIPES.bytes()).all(|(&unit, c)| u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&c))) {
        path[end - 5..end].copy_from_slice(&b"PIPE\\".map(u16::from));
        return Some(&path[end - 5..]);
    }
    let same = path.len() > VOLUME.len() && path.iter().zip(VOLUME.bytes()).all(|(&unit, c)| u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&c)));
    if !same {
        return None;
    }
    let digits = path[VOLUME.len()..].iter().take_while(|&&unit| unit != u16::from(b'\\')).count();
    let mut number = 0;
    for &unit in &path[VOLUME.len()..VOLUME.len() + digits.min(3)] {
        number = 10 * number + char::from_u32(unit.into())?.to_digit(10)?;
    }
    if !(1..=26).contains(&number) || digits > 2 {
        return None;
    }
    let rest = VOLUME.len() + digits;
    path[rest - 2..rest].copy_from_slice(&[number as u16 + 64, b':'.into()]);
    Some(&path[rest - 2..])
}
/// Fenstertitel. Steuerzeichen haben darin nichts verloren.
fn read_title(address: u64) -> Result<String, Status> {
    let mut buffer = [0u16; 256];
    let units = read_text(address, &mut buffer)?;
    Ok(char::decode_utf16(units.iter().copied()).map(|c| c.unwrap_or('\u{fffd}'))
        .map(|c| if c.is_control() { ' ' } else { c }).collect())
}
fn read_sides(address: u64) -> Result<[i32; 4], Status> {
    Ok(read::<[u32; 4]>(address)?.map(|side| side as i32))
}

/// Text aus einem Programm ohne Steuerzeichen.
struct Printable<'a>(&'a [u8]);
impl core::fmt::Display for Printable<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        for part in self.0.utf8_chunks() {
            let mut chars = part.valid().chars().peekable();
            while let Some(c) = chars.next() {
                // Windows-Zeilenende: Das `\n` allein reicht.
                let doubled = c == '\r' && chars.peek() == Some(&'\n');
                if matches!(c, '\n' | '\t' | '\r' | '\u{8}' | '\u{c}') && !doubled || !c.is_control() {
                    f.write_char(c)?;
                }
            }
            if !part.invalid().is_empty() {
                f.write_char('?')?;
            }
        }
        Ok(())
    }
}

/// Die Befehlszeile ohne den Namen des Programms am Anfang
fn after_name(line: &str) -> &str {
    let line = line.trim_start();
    match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map_or("", |(_, rest)| rest),
        None => line.split_once([' ', '\t']).map_or("", |(_, rest)| rest),
    }
}

/// FILE_ALL_INFORMATION up to the name. Extended attributes and a special alignment do not exist.
fn all_of(times: [u64; 4], attributes: u32, sizes: [u64; 2], [deleted, directory]: [bool; 2], [number, access, position, mode]: [u64; 4]) -> [u64; 12] {
    let [created, accessed, written, changed] = times;
    [created, accessed, written, changed, attributes.into(), sizes[0], sizes[1], 1 | u64::from(deleted) << 32 | u64::from(directory) << 40, number, access << 32, position, mode]
}
/// Writes the length of a name and behind it as much of it as there is room for. Says how many bytes that were.
fn write_name(target: u64, room: usize, name: &[u16]) -> Result<usize, Status> {
    write(target, 2 * name.len() as u32)?;
    let count = name.len().min((room - 4) / 2);
    for (i, &unit) in name.iter().take(count).enumerate() {
        write(target.wrapping_add(4 + 2 * i as u64), unit)?;
    }
    Ok(4 + 2 * count)
}
