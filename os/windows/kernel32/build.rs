// SPDX-License-Identifier: GPL-2.0-or-later
//! Funktionen, die unter anderem Namen schon in der `ntdll` stehen.
const SAME: &[&str] = &["RtlCaptureContext", "RtlRestoreContext", "RtlLookupFunctionEntry",
    "RtlVirtualUnwind", "RtlUnwindEx", "RtlUnwind", "RtlAddFunctionTable", "RtlDeleteFunctionTable",
    "RtlPcToFileHeader", "VerSetConditionMask", "RtlCaptureStackBackTrace", "RtlCompareMemory"];
const OTHER: &[(&str, &str)] = &[
    ("InitializeCriticalSection", "RtlInitializeCriticalSection"),
    ("EnterCriticalSection", "RtlEnterCriticalSection"),
    ("TryEnterCriticalSection", "RtlTryEnterCriticalSection"),
    ("LeaveCriticalSection", "RtlLeaveCriticalSection"),
    ("DeleteCriticalSection", "RtlDeleteCriticalSection"),
    ("InitializeSRWLock", "RtlInitializeSRWLock"),
    ("AcquireSRWLockExclusive", "RtlAcquireSRWLockExclusive"),
    ("AcquireSRWLockShared", "RtlAcquireSRWLockShared"),
    ("ReleaseSRWLockExclusive", "RtlReleaseSRWLockExclusive"),
    ("ReleaseSRWLockShared", "RtlReleaseSRWLockShared"),
    ("TryAcquireSRWLockExclusive", "RtlTryAcquireSRWLockExclusive"),
    ("TryAcquireSRWLockShared", "RtlTryAcquireSRWLockShared"),
    ("InitializeConditionVariable", "RtlInitializeConditionVariable"),
    ("WakeConditionVariable", "RtlWakeConditionVariable"),
    ("WakeAllConditionVariable", "RtlWakeAllConditionVariable"),
    ("WakeByAddressSingle", "RtlWakeAddressSingle"),
    ("WakeByAddressAll", "RtlWakeAddressAll"),
    ("InitializeSListHead", "RtlInitializeSListHead"),
    ("InterlockedPushEntrySList", "RtlInterlockedPushEntrySList"),
    ("InterlockedPopEntrySList", "RtlInterlockedPopEntrySList"),
    ("InterlockedFlushSList", "RtlInterlockedFlushSList"),
    ("InterlockedPushListSListEx", "RtlInterlockedPushListSListEx"),
    ("QueryDepthSList", "RtlQueryDepthSList"),
    ("HeapAlloc", "RtlAllocateHeap"),
    ("HeapReAlloc", "RtlReAllocateHeap"),
    ("HeapFree", "RtlFreeHeap"),
    ("HeapSize", "RtlSizeHeap"),
    ("ExitThread", "RtlExitUserThread"),
    ("ExitProcess", "RtlExitUserProcess"),
    ("SetUnhandledExceptionFilter", "RtlSetUnhandledExceptionFilter"),
    ("AddVectoredExceptionHandler", "RtlAddVectoredExceptionHandler"),
    ("RemoveVectoredExceptionHandler", "RtlRemoveVectoredExceptionHandler"),
    ("AddVectoredContinueHandler", "RtlAddVectoredContinueHandler"),
    ("RemoveVectoredContinueHandler", "RtlRemoveVectoredContinueHandler"),
];

/// Rechte des eigenen Programms. Gesucht werden sie auch hier, seit Windows 7 liegen sie bei beiden.
const RIGHTS: &[&str] = &["OpenProcessToken", "OpenThreadToken", "SetThreadToken"];

/// Container an- und abmelden. Gesucht wird das in der `kernelbase`, die bei uns hier steckt, die Profile liegen aber in `sysmisc`.
const CONTAINERS: &[&str] = &["AppContainerRegisterSid", "AppContainerUnregisterSid", "AppContainerLookupMoniker", "AppContainerFreeMemory"];

include!("../version.rs");

fn main() {
    version();
    println!("cargo:rustc-link-arg=/NOENTRY");
    let same = SAME.iter().map(|name| (name, name));
    for (name, target) in same.chain(OTHER.iter().map(|(name, target)| (name, target))) {
        println!("cargo:rustc-link-arg=/EXPORT:{name}=ntdll.{target}");
    }
    for name in CONTAINERS {
        println!("cargo:rustc-link-arg=/EXPORT:{name}=sysmisc.{name}");
    }
    for name in RIGHTS {
        println!("cargo:rustc-link-arg=/EXPORT:{name}=advapi32.{name}");
    }
}
