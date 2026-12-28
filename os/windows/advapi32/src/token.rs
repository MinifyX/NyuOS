// SPDX-License-Identifier: GPL-2.0-or-later
//! Tokens: verdoppeln, einschränken und damit handeln
use crate::*;
use core::ptr::null;
use nt::{access::*, Attributes, CURRENT_PROCESS, CURRENT_THREAD, THREAD_IMPERSONATION_TOKEN, TOKEN_GROUPS, TOKEN_RESTRICTED_SIDS, TOKEN_USER, TOKEN_IMPERSONATION_LEVEL, TOKEN_TYPE};

const INVALID_PARAMETER: u32 = 87;
const NO_IMPERSONATION_TOKEN: u32 = 1309;
const PRIMARY: u32 = 1;
const ACTING: u32 = 2;
/// Unter dieser Stufe weist ein Token nur aus.
const IMPERSONATE: u32 = 2;

#[bridge::export]
pub unsafe extern "system" fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32 {
    done(NtOpenProcessToken(process, access, token))
}
#[bridge::export]
pub unsafe extern "system" fn OpenThreadToken(thread: u64, access: u32, as_self: i32, token: *mut u64) -> i32 {
    done(NtOpenThreadToken(thread, access, (as_self != 0).into(), token))
}
#[bridge::export]
pub unsafe extern "system" fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32 {
    #[cfg(target_arch = "x86")]
    if narrow::has_pointers(class) {
        return done(narrow::query(token, class, buffer, length, needed));
    }
    done(NtQueryInformationToken(token, class, buffer, length, needed))
}
#[bridge::export]
pub unsafe extern "system" fn AccessCheck(descriptor: *const u8, token: u64, access: u32, mapping: *const [u32; 4], privileges: *mut u8, length: *mut u32,
    granted: *mut u32, allowed: *mut i32) -> i32 {
    let mut result = nt::Status::SUCCESS;
    let descriptor = client::for_kernel(descriptor as u64, &mut [0; 5]) as *const u8;
    let status = NtAccessCheck(descriptor, token, access, mapping, privileges, length, granted, &mut result);
    if done(status) == 0 {
        return 0;
    }
    allowed.write(done(result));
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetTokenInformation(token: u64, class: u32, buffer: *const u8, length: u32) -> i32 {
    #[cfg(target_arch = "x86")]
    if class == nt::TOKEN_INTEGRITY && length >= 8 {
        let own = buffer.cast::<[u32; 2]>().read_unaligned().map(u64::from);
        return done(NtSetInformationToken(token, class, own.as_ptr().cast(), length + 8));
    }
    #[cfg(target_arch = "x86")]
    if class == nt::TOKEN_DEFAULT_DACL && length >= 4 {
        let own = u64::from(buffer.cast::<u32>().read_unaligned());
        return done(NtSetInformationToken(token, class, (&raw const own).cast(), 8));
    }
    done(NtSetInformationToken(token, class, buffer, length))
}
#[bridge::export]
pub unsafe extern "system" fn DuplicateTokenEx(token: u64, access: u32, security: *const [nt::Word; 3], level: u32, kind: u32, new: *mut u64) -> i32 {
    // SECURITY_QUALITY_OF_SERVICE: Größe, Stufe, zwei Schalter
    let quality = [12u32, level, 0];
    let mut attributes = Attributes::unnamed(!security.is_null() && (*security)[2] as u32 != 0);
    attributes.quality = quality.as_ptr() as u64;
    done(NtDuplicateToken(token, access, &attributes, 0, kind, new))
}
#[bridge::export]
pub unsafe extern "system" fn DuplicateToken(token: u64, level: u32, new: *mut u64) -> i32 {
    DuplicateTokenEx(token, TOKEN_IMPERSONATE | TOKEN_QUERY, null(), level, ACTING, new)
}
#[bridge::export]
pub unsafe extern "system" fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: *const [nt::Word; 2], drop: u32,
    dropped: *const [u32; 3], limit: u32, limiting: *const [nt::Word; 2], new: *mut u64) -> i32 {
    // Der Kernel will die Anzahl davor.
    let list = |count: u32, all: *const [nt::Word; 2]| {
        let mut list = alloc::vec![u64::from(count)];
        (0..count as usize).for_each(|i| list.extend(all.add(i).read_unaligned().map(u64::from)));
        list
    };
    if [(deny, denied.is_null()), (drop, dropped.is_null()), (limit, limiting.is_null())].iter().any(|&(count, missing)| count != 0 && missing) {
        return fail(INVALID_PARAMETER);
    }
    let (deny, limit) = (list(deny, denied), list(limit, limiting));
    let mut gone = alloc::vec![drop];
    (0..drop as usize).for_each(|i| gone.extend(dropped.add(i).read_unaligned()));
    done(NtFilterToken(token, flags, deny.as_ptr(), gone.as_ptr(), limit.as_ptr(), new))
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadToken(thread: *const u64, token: u64) -> i32 {
    let thread = if thread.is_null() { CURRENT_THREAD } else { thread.read() };
    done(NtSetInformationThread(thread, THREAD_IMPERSONATION_TOKEN, (&raw const token).cast(), 8))
}
#[bridge::export]
pub unsafe extern "system" fn RevertToSelf() -> i32 {
    SetThreadToken(null(), 0)
}
/// Zahl aus einem Token
unsafe fn number(token: u64, class: u32) -> Result<u32, Status> {
    let (mut value, mut needed) = (0u32, 0);
    match NtQueryInformationToken(token, class, (&raw mut value).cast(), 4, &mut needed) {
        Status::SUCCESS => Ok(value),
        status => Err(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn ImpersonateLoggedOnUser(token: u64) -> i32 {
    match number(token, TOKEN_TYPE) {
        Ok(PRIMARY) => {
            let mut acting = 0;
            if DuplicateToken(token, IMPERSONATE, &mut acting) == 0 {
                return 0;
            }
            let answer = SetThreadToken(null(), acting);
            NtClose(acting);
            answer
        }
        Ok(_) => SetThreadToken(null(), token),
        Err(status) => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn ImpersonateAnonymousToken(thread: u64) -> i32 {
    done(NtImpersonateAnonymousToken(thread))
}
#[bridge::export]
pub unsafe extern "system" fn ImpersonateSelf(level: u32) -> i32 {
    let (mut own, mut acting) = (0, 0);
    if OpenProcessToken(CURRENT_PROCESS, TOKEN_DUPLICATE, &mut own) == 0 {
        return 0;
    }
    let made = DuplicateTokenEx(own, TOKEN_IMPERSONATE, null(), level, ACTING, &mut acting);
    NtClose(own);
    if made == 0 {
        return 0;
    }
    let answer = SetThreadToken(null(), acting);
    NtClose(acting);
    answer
}
/// Alle Einträge einer Liste: Kennung und Merkmale
unsafe fn entries(token: u64, class: u32) -> Result<Vec<(Vec<u8>, u32)>, Status> {
    let (mut data, mut needed) = (alloc::vec![0u64; 128], 0);
    loop {
        match NtQueryInformationToken(token, class, data.as_mut_ptr().cast(), 8 * data.len() as u32, &mut needed) {
            Status::SUCCESS => break,
            Status::BUFFER_TOO_SMALL => data.resize(needed as usize / 8 + 1, 0),
            status => return Err(status),
        }
    }
    let (count, list) = if class == TOKEN_USER { (1, &data[..]) } else { (data[0] as u32 as usize, &data[1..]) };
    Ok(list.chunks_exact(2).take(count).map(|entry| (crate::security::bytes(entry[0] as *const u8).to_vec(), entry[1] as u32)).collect())
}
#[bridge::export]
pub unsafe extern "system" fn IsTokenRestricted(token: u64) -> i32 {
    match entries(token, TOKEN_RESTRICTED_SIDS) {
        Ok(limits) => (!limits.is_empty()).into(),
        Err(status) => done(status),
    }
}
/// Hätte dieses Token Zugriff auf etwas, das nur diesem Konto oder dieser Gruppe gehört? 0 steht für das eigene, sonst muss
/// es wie bei Windows eines zum Vertreten sein.
#[bridge::export]
pub unsafe extern "system" fn CheckTokenMembership(token: u64, sid: *const u8, member: *mut i32) -> i32 {
    const DENY_ONLY: u32 = 0x10;
    member.write(0);
    let mut own = 0;
    if token == 0 {
        let mut status = NtOpenThreadToken(CURRENT_THREAD, TOKEN_QUERY, 1, &mut own);
        if status == Status::NO_TOKEN {
            status = NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, &mut own);
        }
        if status != Status::SUCCESS {
            return done(status);
        }
    } else if let Err(status) = number(token, TOKEN_IMPERSONATION_LEVEL) {
        match status {
            Status::INVALID_INFO_CLASS if matches!(token, nt::CURRENT_PROCESS_TOKEN | nt::EFFECTIVE_TOKEN) => {}
            Status::INVALID_INFO_CLASS => return fail(NO_IMPERSONATION_TOKEN),
            _ => return done(status),
        }
    }
    let token = if token == 0 { own } else { token };
    let wanted = crate::security::bytes(sid);
    let find = || -> Result<bool, Status> {
        let has = |class| entries(token, class).map(|all| all.iter().any(|(sid, flags)| flags & DENY_ONLY == 0 && sid[..] == *wanted));
        let limits = entries(token, TOKEN_RESTRICTED_SIDS)?;
        Ok((has(TOKEN_USER)? || has(TOKEN_GROUPS)?) && (limits.is_empty() || limits.iter().any(|(sid, _)| sid[..] == *wanted)))
    };
    let found = find();
    if own != 0 {
        NtClose(own);
    }
    match found {
        Ok(found) => {
            member.write(found.into());
            1
        }
        Err(status) => done(status),
    }
}
/// Ab jetzt handelt der Thread im Namen dessen am anderen Ende. Geht es nicht, bleibt alles, wie es war.
#[bridge::export]
pub unsafe extern "system" fn ImpersonateNamedPipeClient(pipe: u64) -> i32 {
    done(NtFsControlFile(pipe, 0, 0, 0, &mut [0; 2], nt::pipe::FSCTL_PIPE_IMPERSONATE, core::ptr::null(), 0, core::ptr::null_mut(), 0))
}

/// Antworten mit Zeigern darin: Der Kernel baut sie immer mit 64 Bit.
#[cfg(target_arch = "x86")]
mod narrow {
    use super::*;
    use nt::{TOKEN_APP_CONTAINER_SID, TOKEN_CAPABILITIES, TOKEN_INTEGRITY, TOKEN_OWNER, TOKEN_PRIMARY_GROUP};

    /// Listen von Kennungen mit der Anzahl davor
    fn is_list(class: u32) -> bool {
        matches!(class, TOKEN_GROUPS | TOKEN_RESTRICTED_SIDS | TOKEN_CAPABILITIES | nt::TOKEN_LOGON_SID)
    }
    /// Eine Kennung mit Merkmalen
    fn is_pair(class: u32) -> bool {
        matches!(class, TOKEN_USER | TOKEN_INTEGRITY)
    }
    pub fn has_pointers(class: u32) -> bool {
        is_list(class) || is_pair(class) || matches!(class, TOKEN_OWNER | TOKEN_PRIMARY_GROUP | TOKEN_APP_CONTAINER_SID | nt::TOKEN_DEFAULT_DACL)
    }
    pub unsafe fn query(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> Status {
        let (mut long, mut size) = (Vec::<u64>::new(), 0);
        // Zwischen zwei Fragen kann es mehr werden.
        loop {
            match NtQueryInformationToken(token, class, long.as_mut_ptr().cast(), 8 * long.len() as u32, &mut size) {
                Status::SUCCESS => break,
                Status::BUFFER_TOO_SMALL if size as usize > 8 * long.len() => long = alloc::vec![0u64; size.div_ceil(8) as usize],
                status => return status,
            }
        }
        let count = if is_list(class) { long[0] as usize } else { 1 };
        // Je Eintrag die Kennung und, wo es sie gibt, die Merkmale
        let entry = |i: usize| match (is_list(class), is_pair(class)) {
            (true, _) => [long[1 + 2 * i], long[2 + 2 * i]],
            (_, true) => [long[0], long[1]],
            _ => [long[0], 0],
        };
        let words = if is_list(class) { 1 + 2 * count } else if is_pair(class) { 2 } else { 1 };
        let (mut head, mut sids) = (Vec::with_capacity(words), Vec::new());
        if is_list(class) {
            head.push(count as u32);
        }
        for [sid, flags] in (0..count).map(entry) {
            let sid = sid as *const u8;
            head.push(if sid.is_null() { 0 } else { buffer as u32 + (4 * words + sids.len()) as u32 });
            if !sid.is_null() {
                // Eine Zugriffsliste nennt ihre Größe selbst.
                let size = if class == nt::TOKEN_DEFAULT_DACL { sid.add(2).cast::<u16>().read().into() } else { 8 + 4 * usize::from(sid.add(1).read()) };
                sids.extend_from_slice(core::slice::from_raw_parts(sid, size));
            }
            if head.len() < words {
                head.push(flags as u32);
            }
        }
        let whole = 4 * words + sids.len();
        needed.write(whole as u32);
        if (length as usize) < whole {
            return Status::BUFFER_TOO_SMALL;
        }
        core::ptr::copy_nonoverlapping(head.as_ptr().cast(), buffer, 4 * words);
        core::ptr::copy_nonoverlapping(sids.as_ptr(), buffer.add(4 * words), sids.len());
        Status::SUCCESS
    }
}
