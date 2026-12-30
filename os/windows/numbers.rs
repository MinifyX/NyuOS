// SPDX-License-Identifier: GPL-2.0-or-later
// Funktionen, die Programme über ihre Nummer aufrufen, dahinter die Bytes, die ihre Werte mit 32 Bit brauchen. Die Nummern stehen in den
// Importbibliotheken von MinGW und des Windows-SDK. Eingebunden in `version.rs` und im Lader: Der Linker nummeriert auch alles
// andere durch, diese Nummern bedeuten aber nichts und gelten deshalb nicht.
/// Räumt der Aufrufer auf, steht die Zahl der Bytes nicht im Namen.
const CDECL: u32 = u32::MAX;
const NUMBERS: &[(&str, &[(&str, u32, u32)])] = &[
    ("cabinet", &[
        ("FDICreate", 20, CDECL), ("FDIIsCabinet", 21, CDECL), ("FDICopy", 22, CDECL), ("FDIDestroy", 23, CDECL),
    ]),
    ("comctl32", &[
        ("InitCommonControls", 17, 0), ("TaskDialog", 344, 32), ("TaskDialogIndirect", 345, 16), ("LoadIconMetric", 380, 16), ("LoadIconWithScaleDown", 381, 20),
        ("SetWindowSubclass", 410, 16), ("GetWindowSubclass", 411, 16), ("RemoveWindowSubclass", 412, 12), ("DefSubclassProc", 413, 16),
    ]),
    ("oleaut32", &[
        ("SysAllocString", 2, 4), ("SysReAllocString", 3, 8), ("SysAllocStringLen", 4, 8), ("SysReAllocStringLen", 5, 12), ("SysFreeString", 6, 4),
        ("SysStringLen", 7, 4), ("VariantInit", 8, 4), ("VariantClear", 9, 4), ("VariantCopy", 10, 8), ("SysStringByteLen", 149, 4),
        ("SysAllocStringByteLen", 150, 8), ("GetErrorInfo", 200, 8), ("SetErrorInfo", 201, 8), ("OleCreatePictureIndirect", 419, 16),
        ("OleLoadPicturePath", 424, 24), ("SetOaNoCache", 327, 0), ("SafeArrayCreate", 15, 12), ("SafeArrayDestroy", 16, 4),
        ("SafeArrayGetDim", 17, 4), ("SafeArrayGetElemsize", 18, 4), ("SafeArrayGetUBound", 19, 12), ("SafeArrayGetLBound", 20, 12),
        ("SafeArrayLock", 21, 4), ("SafeArrayUnlock", 22, 4), ("SafeArrayAccessData", 23, 8), ("SafeArrayUnaccessData", 24, 4),
        ("SafeArrayGetElement", 25, 12), ("SafeArrayPutElement", 26, 12), ("SafeArrayCopy", 27, 8), ("SafeArrayDestroyDescriptor", 38, 4),
        ("SafeArrayDestroyData", 39, 4), ("SafeArrayRedim", 40, 8), ("SafeArrayGetVartype", 77, 8), ("SafeArrayPtrOfIndex", 148, 12),
        ("SafeArrayCreateVector", 411, 12), ("LoadTypeLib", 161, 8), ("SystemTimeToVariantTime", 184, 8), ("VariantTimeToSystemTime", 185, 12),
        ("VariantChangeType", 12, 16), ("VariantChangeTypeEx", 147, 20), ("LoadRegTypeLib", 162, 20), ("VarUI4FromStr", 277, 16),
        ("VarBstrCat", 313, 12), ("VarBstrCmp", 314, 16), ("OleCreateFontIndirect", 420, 12), ("OleLoadPicture", 418, 20), ("OleCreatePropertyFrame", 417, 44),
        ("GetActiveObject", 35, 12), ("DispGetIDsOfNames", 29, 16), ("CreateStdDispatch", 32, 16), ("VarBstrFromCy", 113, 20),
    ]),
    ("shell32", &[
        ("SHCreateDirectory", 165, 8), ("SHChangeNotifyRegister", 2, 24), ("SHChangeNotifyDeregister", 4, 4), ("SHChangeNotification_Lock", 644, 16), ("SHChangeNotification_Unlock", 645, 4), ("IsUserAnAdmin", 680, 0), ("SHCloneSpecialIDList", 89, 12), ("ILFree", 155, 4), ("ILCreateFromPathW", 190, 4),
    ]),
    ("shlwapi", &[
        ("SHCreateMemStream", 12, 8), ("GetAcceptLanguagesA", 14, 8), ("GetAcceptLanguagesW", 15, 8), ("ConnectToConnectionPoint", 168, 24), ("IUnknown_GetWindow", 172, 8), ("QISearch", 219, 16), ("IsOS", 437, 4), ("IStream_Reset", 213, 4),
    ]),
    ("sysmisc", &[
        ("D2D1CreateFactory", 1, 16), ("ActivateAudioInterfaceAsync", 17, 20), ("D3D12CreateDevice", 101, 16),
        // wldap32
        ("ldap_sslinit", 217, CDECL), ("ldap_set_option", 211, CDECL), ("ldap_simple_bind_s", 60, CDECL), ("ldap_bind_s", 45, CDECL), ("ldap_unbind_s", 46, CDECL),
        ("ldap_search_s", 50, CDECL), ("ldap_msgfree", 41, CDECL), ("ldap_err2string", 22, CDECL), ("ldap_first_entry", 26, CDECL), ("ldap_next_entry", 27, CDECL),
        ("ldap_first_attribute", 32, CDECL), ("ldap_next_attribute", 33, CDECL), ("ldap_get_dn", 30, CDECL), ("ldap_memfree", 200, CDECL), ("ldap_get_values_len", 35, CDECL),
        ("ldap_value_free_len", 79, CDECL), ("ber_free", 301, CDECL),
    ]),
    ("ws2_32", &[
        ("accept", 1, 12), ("bind", 2, 12), ("closesocket", 3, 4), ("connect", 4, 12), ("getpeername", 5, 12), ("getsockname", 6, 12),
        ("getsockopt", 7, 20), ("htonl", 8, 4), ("htons", 9, 4), ("ioctlsocket", 10, 12), ("inet_addr", 11, 4), ("inet_ntoa", 12, 4),
        ("listen", 13, 8), ("ntohl", 14, 4), ("ntohs", 15, 4), ("recv", 16, 16), ("recvfrom", 17, 24), ("select", 18, 20), ("send", 19, 16),
        ("sendto", 20, 24), ("setsockopt", 21, 20), ("shutdown", 22, 8), ("socket", 23, 12), ("gethostbyaddr", 51, 12), ("gethostbyname", 52, 4),
        ("getprotobyname", 53, 4), ("getprotobynumber", 54, 4), ("getservbyname", 55, 8), ("getservbyport", 56, 8), ("gethostname", 57, 8),
        ("WSAAsyncSelect", 101, 16), ("WSAAsyncGetHostByAddr", 102, 28), ("WSAAsyncGetHostByName", 103, 20), ("WSAAsyncGetProtoByNumber", 104, 20),
        ("WSAAsyncGetProtoByName", 105, 20), ("WSAAsyncGetServByPort", 106, 24), ("WSAAsyncGetServByName", 107, 24),
        ("WSACancelAsyncRequest", 108, 4), ("WSASetBlockingHook", 109, 4), ("WSAUnhookBlockingHook", 110, 0), ("WSACancelBlockingCall", 113, 0),
        ("WSAIsBlocking", 114, 0), ("WSAGetLastError", 111, 0), ("WSASetLastError", 112, 4), ("WSAStartup", 115, 8), ("WSACleanup", 116, 0),
        ("__WSAFDIsSet", 151, 8),
    ]),
    // Leitet alles nach `ws2_32` weiter. Dort sind 10 bis 12 andere Funktionen.
    ("wsock32", &[
        ("accept", 1, 12), ("bind", 2, 12), ("closesocket", 3, 4), ("connect", 4, 12), ("getpeername", 5, 12), ("getsockname", 6, 12),
        ("getsockopt", 7, 20), ("htonl", 8, 4), ("htons", 9, 4), ("inet_addr", 10, 4), ("inet_ntoa", 11, 4), ("ioctlsocket", 12, 12),
        ("listen", 13, 8), ("ntohl", 14, 4), ("ntohs", 15, 4), ("recv", 16, 16), ("recvfrom", 17, 24), ("select", 18, 20), ("send", 19, 16),
        ("sendto", 20, 24), ("setsockopt", 21, 20), ("shutdown", 22, 8), ("socket", 23, 12), ("gethostbyaddr", 51, 12),
        ("gethostbyname", 52, 4), ("getprotobyname", 53, 4), ("getprotobynumber", 54, 4), ("getservbyname", 55, 8), ("getservbyport", 56, 8),
        ("gethostname", 57, 8), ("WSAAsyncSelect", 101, 16), ("WSAAsyncGetHostByAddr", 102, 28), ("WSAAsyncGetHostByName", 103, 20),
        ("WSAAsyncGetProtoByNumber", 104, 20), ("WSAAsyncGetProtoByName", 105, 20), ("WSAAsyncGetServByPort", 106, 24),
        ("WSAAsyncGetServByName", 107, 24), ("WSACancelAsyncRequest", 108, 4), ("WSASetBlockingHook", 109, 4),
        ("WSAUnhookBlockingHook", 110, 0), ("WSAGetLastError", 111, 0), ("WSASetLastError", 112, 4), ("WSACancelBlockingCall", 113, 0),
        ("WSAIsBlocking", 114, 0), ("WSAStartup", 115, 8), ("WSACleanup", 116, 0), ("__WSAFDIsSet", 151, 8), ("WSARecvEx", 1107, 16),
        ("GetAddressByNameA", 1109, 40), ("GetAddressByNameW", 1110, 40), ("EnumProtocolsA", 1111, 12), ("EnumProtocolsW", 1112, 12),
        ("GetTypeByNameA", 1113, 8), ("GetTypeByNameW", 1114, 8), ("GetNameByTypeA", 1115, 12), ("GetNameByTypeW", 1116, 12),
        ("SetServiceA", 1117, 24), ("SetServiceW", 1118, 24), ("GetServiceA", 1119, 28), ("GetServiceW", 1120, 28),
        ("TransmitFile", 1140, 28), ("AcceptEx", 1141, 32), ("GetAcceptExSockaddrs", 1142, 32),
    ]),
];
