// SPDX-License-Identifier: GPL-2.0-or-later
//! Was es hier nicht gibt: FTP, Gopher, Wählverbindungen und einen Zwischenspeicher auf der Platte
use crate::errors::*;
use client::set_last_error;

macro_rules! refuse {
    ($($error:expr => $result:ty = $value:expr => $($name:ident($words:literal))*;)*) => { $($(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> $result {
            set_last_error($error);
            $value
        }
    )*)* };
}
refuse! {
    NOT_SUPPORTED => i32 = 0 => FtpGetFileA(7) FtpGetFileW(7) FtpPutFileA(5) FtpPutFileW(5) FtpDeleteFileA(2) FtpDeleteFileW(2) FtpRenameFileA(3) FtpRenameFileW(3)
        FtpCreateDirectoryA(2) FtpCreateDirectoryW(2) FtpRemoveDirectoryA(2) FtpRemoveDirectoryW(2) FtpSetCurrentDirectoryA(2) FtpSetCurrentDirectoryW(2)
        FtpGetCurrentDirectoryA(3) FtpGetCurrentDirectoryW(3) FtpCommandA(6) FtpCommandW(6) InternetFindNextFileA(2) InternetFindNextFileW(2);
    NOT_SUPPORTED => u64 = 0 => FtpOpenFileA(5) FtpOpenFileW(5) FtpFindFirstFileA(5) FtpFindFirstFileW(5) GopherFindFirstFileA(6) GopherFindFirstFileW(6);
    NOT_SUPPORTED => u32 = u32::MAX => FtpGetFileSize(2) InternetSetFilePointer(5);
    NOT_SUPPORTED => i32 = 0 => InternetLockRequestFile(2) InternetUnlockRequestFile(1) InternetAutodialHangup(1);
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => InternetDialA(5) InternetDialW(5) InternetHangUp(2);
    // Der Zwischenspeicher ist immer leer, und hinein kommt nichts.
    FILE_NOT_FOUND => i32 = 0 => GetUrlCacheEntryInfoA(3) GetUrlCacheEntryInfoW(3) GetUrlCacheEntryInfoExA(7) GetUrlCacheEntryInfoExW(7) DeleteUrlCacheEntry(1)
        DeleteUrlCacheEntryA(1) DeleteUrlCacheEntryW(1) RetrieveUrlCacheEntryFileA(4) RetrieveUrlCacheEntryFileW(4) SetUrlCacheEntryInfoA(3) SetUrlCacheEntryInfoW(3);
    FILE_NOT_FOUND => u64 = 0 => RetrieveUrlCacheEntryStreamA(5) RetrieveUrlCacheEntryStreamW(5);
    NO_MORE_ITEMS => u64 = 0 => FindFirstUrlCacheEntryA(3) FindFirstUrlCacheEntryW(3) FindFirstUrlCacheEntryExA(10) FindFirstUrlCacheEntryExW(10) FindFirstUrlCacheGroup(6);
    NO_MORE_ITEMS => i32 = 0 => FindNextUrlCacheEntryA(3) FindNextUrlCacheEntryW(3) FindNextUrlCacheEntryExA(6) FindNextUrlCacheEntryExW(6) FindNextUrlCacheGroup(3);
    INVALID_HANDLE => i32 = 0 => FindCloseUrlCache(1) UnlockUrlCacheEntryStream(2);
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => InternetGetCookieEx2(5);
    0 => () = () => InternetFreeCookies(2);
    NOT_SUPPORTED => i32 = 0 => DeleteUrlCacheContainerW(2) CreateUrlCacheEntryA(5) CreateUrlCacheEntryW(5) CommitUrlCacheEntryA(11) CommitUrlCacheEntryW(11) UnlockUrlCacheEntryFileA(2)
        UnlockUrlCacheEntryFileW(2);
}
