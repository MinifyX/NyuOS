// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Bibliotheken, von denen Programme meist nur wenige Funktionen brauchen: `version`, `uxtheme`,
//! `dwmapi`, `msimg32`, `dbghelp`, `sensapi`,
//! `iphlpapi`, `psapi`, `rstrtmgr`, `userenv` und `winspool.drv`. Der Lader der `ntdll` setzt diese hier für alle ein.
//!
//! Was es noch nicht gibt, lehnt ab. Vor allem gilt nie eine Unterschrift als geprüft.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod adapters;
mod conpty;
mod connections;
mod media;
mod properties;
mod printer;
mod restart;
mod sessions;
mod sound;
mod surfaces;
mod ticks;
mod userenv;
mod version;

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
mod coin;
mod devices;
mod directory;
mod theme;
const NOT_SUPPORTED: u32 = 50;
const NOT_IMPLEMENTED: u32 = 0x8000_4001;
const NO_COMPOSITION: u32 = 0x8026_3001;
refuse! {
    // uxtheme: Es gibt keine Designs zum Austauschen. Programme zeichnen dann mit user32, das ist schon unseres.
    1168 => u64 = 0 => OpenThemeData(2) OpenThemeDataEx(3) OpenThemeDataForDpi(3) BeginBufferedAnimation(8) BeginBufferedPaint(5);
    0 => i32 = 0 => IsThemePartDefined(3) IsAppThemed(0) IsThemeActive(0) IsCompositionActive(0) BufferedPaintRenderAnimation(2)
        IsThemeBackgroundPartiallyTransparent(3);
    NOT_SUPPORTED => u32 = NOT_IMPLEMENTED => BufferedPaintInit(0) BufferedPaintUnInit(0) BufferedPaintStopAllAnimations(1)
        EndBufferedAnimation(2) EndBufferedPaint(2) CloseThemeData(1) DrawThemeBackground(6) DrawThemeBackgroundEx(6) DrawThemeParentBackground(3)
        DrawThemeText(9) DrawThemeTextEx(9) EnableThemeDialogTexture(2) GetThemeBackgroundContentRect(6) GetThemeColor(5) GetThemeFont(6)
        GetThemePartSize(7) GetThemeTransitionDuration(6) SetWindowTheme(3) SetWindowThemeAttribute(4) GetThemeMargins(7) DrawThemeEdge(8)
        GetCurrentThemeName(6) GetThemeBackgroundExtent(6) GetThemeBackgroundRegion(6) GetThemeBool(5) GetThemeDocumentationProperty(4) GetThemeEnumValue(5)
        GetThemeFilename(6) GetThemeInt(5) GetThemePosition(5) GetThemeString(6) GetThemeSysInt(3) GetThemeTextExtent(9) GetThemeTextMetrics(5)
        HitTestThemeBackground(10);
    0 => u32 = 0 => GetThemeSysBool(2);
    // No window has an open theme, see `OpenThemeData`.
    0 => u64 = 0 => GetWindowTheme(1);
    // msdelta: differences between two files in Microsoft's own format, which nobody has described. Nothing here can read them.
    NOT_SUPPORTED => i32 = 0 => ApplyDeltaProvidedB(10) GetDeltaInfoB(4);
    // powrprof: Schlafen kann NyuOS nur über das Startmenü.
    NOT_SUPPORTED => u8 = 0 => SetSuspendState(3);
    // dwmapi: Fenster setzt der Kernel zusammen, daran kann ein Programm nichts einstellen.
    NOT_SUPPORTED => u32 = NO_COMPOSITION => DwmEnableBlurBehindWindow(2) DwmGetColorizationColor(2) DwmSetWindowAttribute(4) DwmGetWindowAttribute(4)
        DwmIsCompositionEnabled(1);
    // dwmapi: no live pictures of other windows, so there is none to take away either.
    NOT_SUPPORTED => u32 = 0x8007_0057 => DwmUnregisterThumbnail(1) DwmUpdateThumbnailProperties(2);
    NOT_SUPPORTED => u32 = NO_COMPOSITION => DwmRegisterThumbnail(3) DwmQueryThumbnailSourceSize(2);
    // Den Rahmen zeichnet und bedient der Kernel, `dwmapi` nimmt keine Nachricht an.
    0 => i32 = 0 => DwmDefWindowProc(5);
    // winspool: Ohne Drucker gibt es auch kein gültiges Handle.
    6 => i32 = 0 => EndDocPrinter(1) EndPagePrinter(1) StartPagePrinter(1) AbortPrinter(1) WritePrinter(4) GetPrinterDriverW(6);
    6 => u32 = 0 => StartDocPrinterA(3) StartDocPrinterW(3);
    // sensapi
    NOT_SUPPORTED => i32 = 0 => IsDestinationReachableW(2);
    // iphlpapi: Die Karte stellt nur das System ein. `ping` und Meldungen bei Änderungen fehlen noch.
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => GetOwnerModuleFromTcpEntry(4) GetTcpStatistics(1) GetTcpStatisticsEx(2) GetUdpStatistics(1)
        GetUdpStatisticsEx(2) GetIpStatistics(1) GetIpStatisticsEx(2) GetIcmpStatistics(1) GetIcmpStatisticsEx(2) SetTcpEntry(1) GetIpNetTable(3)
        GetIpNetTable2(2) FlushIpNetTable(1) CreateIpNetEntry(1) SetIpNetEntry(1) DeleteIpNetEntry(1) SendARP(4) ResolveIpNetEntry2(2) GetInterfaceInfo(2)
        GetIpInterfaceEntry(1) GetIpInterfaceTable(2) GetUnicastIpAddressEntry(1) GetUnicastIpAddressTable(2) GetIpForwardTable2(2)
        CreateIpForwardEntry(1) SetIpForwardEntry(1) DeleteIpForwardEntry(1) SetIfEntry(1) AddIPAddress(5) DeleteIPAddress(1) IpReleaseAddress(1)
        IpRenewAddress(1) NotifyAddrChange(2) NotifyRouteChange(2) NotifyRouteChange2(5) NotifyIpInterfaceChange(5) NotifyUnicastIpAddressChange(5)
        CancelMibChangeNotify2(1);
    NOT_SUPPORTED => i32 = 0 => CancelIPChangeNotify(1) IcmpCloseHandle(1);
    NOT_SUPPORTED => u32 = 0 => IcmpSendEcho(8) IcmpSendEcho2(11) IcmpSendEcho2Ex(12) Icmp6SendEcho2(12) IcmpParseReplies(2) Icmp6ParseReplies(2);
    NOT_SUPPORTED => u64 = u64::MAX => IcmpCreateFile(0) Icmp6CreateFile(0);
}

/// Kopf eines geladenen Programms oder einer Bibliothek
#[bridge::export]
pub unsafe extern "system" fn ImageNtHeader(module: *const u8) -> *const u8 {
    let word = |at: usize| module.add(at).cast::<u16>().read_unaligned();
    if module.is_null() || word(0) != 0x5a4d {
        set_last_error(193);
        return core::ptr::null();
    }
    let header = module.add(0x3c).cast::<u32>().read_unaligned() as usize;
    if header >= 0x1000_0000 || module.add(header).cast::<u32>().read_unaligned() != 0x4550 {
        set_last_error(193);
        return core::ptr::null();
    }
    module.add(header)
}
