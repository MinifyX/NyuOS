// SPDX-License-Identifier: GPL-2.0-or-later
//! Geräte und Dienste, die Browser beim Laden verlangen, die es bei uns aber noch nicht gibt: Grafikkarten, Eingabegeräte,
//! Anmeldung an Domänen, Vorlesehilfen. Alles sagt ehrlich ab. Echt sind nur die Funktionen ganz unten.
use super::NOT_SUPPORTED;
use alloc::{format, string::String, vec::Vec};
use base::text::{from_utf16, slice};
use client::{ntdll::*, set_last_error};
use core::ptr::null_mut;

const E_NOT_IMPLEMENTED: u32 = 0x8000_4001;
const NO_HANDLE: u64 = u64::MAX;
const BAD_DEVICE: u32 = 2; // MMSYSERR_BADDEVICEID
refuse! {
    // cfgmgr32, setupapi, hid
    NOT_SUPPORTED => u32 = 0x20 => CM_Get_Device_IDW(4) CM_Get_Device_Interface_List_SizeW(4) CM_Get_Device_Interface_ListW(5) CM_Register_Notification(4)
        CM_Get_DevNode_PropertyW(6) CM_Get_Device_Interface_PropertyW(6) CM_Get_Parent(3) CM_Locate_DevNodeW(3)
        CM_Get_Child(3) CM_Get_Sibling(3) CM_Get_DevNode_Status(4) CM_Get_DevNode_Registry_PropertyW(6) CM_Get_Device_ID_ListW(4) CM_Get_Device_ID_List_SizeW(3) CM_Open_DevNode_Key(6)
        CM_Unregister_Notification(1);
    NOT_SUPPORTED => u64 = NO_HANDLE => SetupDiGetClassDevsW(4) SetupDiGetClassDevsA(4) SetupDiCreateDeviceInfoList(2) SetupDiOpenDevRegKey(6);
    NOT_SUPPORTED => i32 = 0 => SetupDiDestroyDeviceInfoList(1) SetupDiOpenDeviceInfoW(5) SetupDiOpenDeviceInterfaceW(4) SetupDiEnumDeviceInfo(3) SetupDiEnumDeviceInterfaces(5) SetupDiGetDeviceInterfaceDetailW(6)
        SetupDiGetDevicePropertyW(8) SetupDiGetDeviceRegistryPropertyW(7);
    NOT_SUPPORTED => u8 = 0 => HidD_FreePreparsedData(1) HidD_GetPreparsedData(2) HidD_GetAttributes(2) HidD_GetProductString(3) HidD_GetManufacturerString(3) HidD_GetSerialNumberString(3);
    NOT_SUPPORTED => u32 = 0xc011_0001 => HidP_GetCaps(2) HidP_GetButtonCaps(4) HidP_GetLinkCollectionNodes(3) HidP_GetScaledUsageValue(8)
        HidP_GetUsages(8) HidP_GetUsageValue(8) HidP_GetUsagesEx(7) HidP_GetValueCaps(4);
    NOT_SUPPORTED => u32 = 0 => HidP_MaxUsageListLength(3);
    // xinput, dinput8: no driver for game controllers yet, so none is connected.
    0 => u32 = 1167 => XInputGetState(2) XInputSetState(2) XInputGetCapabilities(3) XInputGetBatteryInformation(3) XInputGetKeystroke(3) XInputGetAudioDeviceIds(5)
        XInputGetDSoundAudioDeviceGuids(3);
    0 => () = () => XInputEnable(1);
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => DirectInput8Create(5);
    // qwave: the network does not put one connection before another.
    NOT_SUPPORTED => i32 = 0 => QOSCreateHandle(2) QOSCloseHandle(1) QOSAddSocketToFlow(6) QOSRemoveSocketFromFlow(4) QOSSetFlow(7) QOSQueryFlow(7);
    // Anweisungen aus einer .inf-Datei. Sie richten fast immer Treiber ein, und einen Rückgabewert gibt es nicht.
    NOT_SUPPORTED => () = () => InstallHinfSectionW(4) InstallHinfSectionA(4);
    // ktmw32: Änderungen an Dateien, die nur zusammen gelten
    NOT_SUPPORTED => u64 = NO_HANDLE => CreateTransaction(7);
    6 => i32 = 0 => CommitTransaction(1) RollbackTransaction(1);
    // propsys, oleacc, uiautomationcore
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => PSCreateMemoryPropertyStore(2) CreateStdAccessibleObject(4)
        UiaGetReservedMixedAttributeValue(1) UiaGetReservedNotSupportedValue(1) UiaHostProviderFromHwnd(2) UiaRaiseAutomationEvent(2)
        UiaRaiseAutomationPropertyChangedEvent(10) UiaDisconnectAllProviders(0) UiaDisconnectProvider(1) UiaRaiseStructureChangedEvent(4) UiaRaiseNotificationEvent(5)
        AccessibleChildren(5) AccessibleObjectFromWindow(4) WindowFromAccessibleObject(2) InitPropVariantFromStringVector(3) PSGetPropertyKeyFromName(2)
        PSFormatForDisplayAlloc(4) PSGetPropertyDescriptionListFromString(3);
    NOT_SUPPORTED => u64 = 0 => LresultFromObject(3) UiaReturnRawElementProvider(4);
    // No name of a property or event is known yet.
    0 => i32 = 0 => UiaClientsAreListening(0) UiaLookupId(2);
    // d3d11, d3dcompiler, d3d12: Fremde Programme kommen noch nicht an die Grafikkarte. Was ohne sie geht, steht in `surfaces.rs`.
    NOT_SUPPORTED => u32 = 0x887a_0004 => D3D11CreateDeviceAndSwapChain(12) D3D12CreateDevice(4) D3D11On12CreateDevice(10);
    NOT_SUPPORTED => u32 = 0x8000_4002 => CreateDirect3D11DeviceFromDXGIDevice(2) CreateDirect3D11SurfaceFromDXGISurface(2);
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => D3D12SerializeRootSignature(4);
    // dcomp: die neueren Fassungen
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => DCompositionCreateDevice2(3) DCompositionCreateDevice3(3) DCompositionCreateSurfaceHandle(3);
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => D3DCompile(11);
    // tbs: kein Sicherheitschip
    NOT_SUPPORTED => u32 = 0x8028_400f => Tbsi_GetDeviceInfo(2) Tbsi_Get_TCG_Log_Ex(3) Tbsip_Submit_Command(7);
    // dhcpcsvc, dnsapi, netapi32
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => DhcpCApiInitialize(1) DsRoleGetPrimaryDomainInformation(3) DhcpRequestParams(11) DnsQuery_A(6) DnsQuery_W(6) NetUserGetInfo(4) NetGetJoinInformation(3) NetShareEnum(7)
        NetWkstaGetInfo(3) NetWkstaUserGetInfo(3);
    // dnsapi: Geräte im Heimnetz, die sich selbst ansagen (mDNS)
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => DnsServiceBrowse(2) DnsServiceBrowseCancel(1) DnsServiceRegister(2) DnsServiceDeRegister(2);
    NOT_SUPPORTED => u64 = 0 => DnsServiceConstructInstance(10);
    0 => () = () => DnsServiceFreeInstance(1);
    // rasapi32: Einwahl und VPN
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => RasDeleteEntryW(2) RasEnumConnectionsW(3) RasGetConnectStatusW(2) RasGetErrorStringW(3) RasHangUpW(1) RasValidateEntryNameW(2)
        RasConnectionNotificationW(3) RasDialW(6) RasGetCredentialsW(3) RasSetCredentialsW(4) RasSetEntryPropertiesW(6);
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => NetGetAadJoinInformation(2);
    0 => () = () => DsRoleFreeMemory(1) NetFreeAadJoinInformation(1);
    0 => u32 = 0 => NetApiBufferFree(1) DnsFree(2);
    // webservices: XML und SOAP. Vivaldi braucht die Namen nur, um zu starten.
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => WsCreateError(3) WsCreateReader(4) WsGetErrorProperty(4) WsGetErrorString(3) WsGetReaderNode(3) WsReadNode(2) WsSetInput(6);
    0 => () = () => WsFreeError(1);
    // credui
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => CredUIPromptForWindowsCredentialsW(9) CredUIPromptForCredentialsW(10) SspiPromptForCredentialsW(8);
    // dbghelp: Namen zu Adressen
    NOT_SUPPORTED => i32 = 0 => SymInitializeW(3) SymFromAddr(5) SymGetLineFromAddr64(5) SymGetModuleInfo64(4) EnumerateLoadedModules64(3) SymCleanup(1) MiniDumpWriteDump(7)
        SymInitialize(3) SymGetSearchPathW(3) SymSetSearchPathW(2) SymFromAddrW(5) SymGetLineFromAddrW64(5) StackWalk64(9);
    NOT_SUPPORTED => u64 = 0 => SymFunctionTableAccess64(3);
    NOT_SUPPORTED => nt::Full = 0 => SymGetModuleBase64(3);
    NOT_SUPPORTED => nt::Full = 0 => SymLoadModule64(7);
    0 => u32 = 0 => SymSetOptions(1) SymGetOptions(0);
    NOT_SUPPORTED => i32 = 0 => SymSrvGetFileIndexInfo(3);
    // pdh: Leistungswerte mitzählen. Der Status sagt, dass es den Dienst dafür auf dem Rechner nicht gibt.
    0 => u32 = 0x8000_07d0 => PdhOpenQueryW(3) PdhOpenQueryA(3);
    0 => u32 = 0x8000_07d0 => PdhEnumObjectsW(6) PdhEnumObjectItemsW(9);
    0 => u32 = 0xc000_0bbc => PdhGetCounterInfoW(4) PdhGetFormattedCounterArrayW(5) PdhAddEnglishCounterW(4) PdhRemoveCounter(1) PdhCloseQuery(1) PdhCollectQueryData(1) PdhGetFormattedCounterValue(4);
    // rpcrt4: wer hinter einem Aufruf steckt. Aufrufe von anderen Programmen gibt es noch nicht.
    0 => u32 = 1725 => I_RpcOpenClientProcess(3);
    // rpcrt4: Stellvertreter für Objekte in anderen Programmen, die aus einer eigenen Bibliothek kommen (MIDL). Anmelden geht noch nicht.
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => CStdStubBuffer_Connect(2) CStdStubBuffer_Invoke(3) CStdStubBuffer_QueryInterface(3)
        CStdStubBuffer_DebugServerQueryInterface(2) IUnknown_QueryInterface_Proxy(3) NdrDllGetClassObject(6) NdrDllRegisterProxy(3)
        NdrDllUnregisterProxy(3) NdrStubCall2(4);
    0 => u64 = 0 => CStdStubBuffer_IsIIDSupported(2);
    0 => u32 = 0 => CStdStubBuffer_AddRef(1) CStdStubBuffer_CountRefs(1) IUnknown_AddRef_Proxy(1) IUnknown_Release_Proxy(1) NdrCStdStubBuffer_Release(2)
        NdrCStdStubBuffer2_Release(2) NdrDllCanUnloadNow(1);
    0 => () = () => CStdStubBuffer_Disconnect(1) CStdStubBuffer_DebugServerRelease(2) NdrStubForwardingFunction(4);
    // dwmapi, uxtheme, msimg32, wtsapi32
    NOT_SUPPORTED => u32 = super::NO_COMPOSITION => DwmFlush(0) DwmGetCompositionTimingInfo(2) DwmInvalidateIconicBitmaps(1) DwmSetIconicLivePreviewBitmap(4)
        DwmSetIconicThumbnail(3);
    NOT_SUPPORTED => i32 = 0 => BeginPanningFeedback(1) EndPanningFeedback(2) UpdatePanningFeedback(4) WTSRegisterSessionNotification(2)
        WTSUnRegisterSessionNotification(1);
    // userenv: Gruppenrichtlinien gibt es noch nicht, also auch keine, die man festhalten könnte.
    NOT_SUPPORTED => u64 = 0 => EnterCriticalPolicySection(1);
    NOT_SUPPORTED => i32 = 0 => UnloadUserProfile(2);
    6 => i32 = 0 => LeaveCriticalPolicySection(1);
    // powrprof, das Ergebnis ist ein NTSTATUS. Bei der Bauart des Rechners heißt 0 „unbekannt“.
    NOT_SUPPORTED => u32 = 0xc000_00bb => CallNtPowerInformation(5);
    0 => u32 = 0 => PowerDeterminePlatformRoleEx(1);
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => PowerGetActiveScheme(2) PowerReadACValue(7) PowerReadDCValue(7);
    // bthprops: Bluetooth gibt es noch nicht, also auch kein Funkteil. ERROR_NO_MORE_ITEMS
    259 => u64 = 0 => BluetoothFindFirstDevice(2) BluetoothFindFirstRadio(2);
    6 => i32 = 0 => BluetoothFindDeviceClose(1) BluetoothFindNextDevice(2) BluetoothFindRadioClose(1);
    NOT_SUPPORTED => i32 = 0 => BluetoothEnableDiscovery(2) BluetoothEnableIncomingConnections(2) BluetoothIsConnectable(1);
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => BluetoothGetRadioInfo(2) BluetoothSdpGetAttributeValue(4) BluetoothSdpGetContainerElementData(4);
    // cryptui: Fenster für Zertifikate
    NOT_SUPPORTED => i32 = 0 => CryptUIDlgCertMgr(1) CryptUIDlgViewCertificateW(2);
    // tdh: what is in the entries of a trace. Nobody writes traces, so there is none to ask about.
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => TdhGetEventInformation(5);
    // esent: die Datenbank von Windows. JET_errFeatureNotAvailable
    NOT_SUPPORTED => i32 = -1001 => JetAttachDatabase2W(4) JetBeginSessionW(4) JetCloseTable(2) JetCreateInstanceW(2) JetGetTableColumnInfoW(6) JetInit(1)
        JetMove(4) JetOpenDatabaseW(5) JetOpenTableW(7) JetRetrieveColumn(8) JetSetSystemParameterW(5) JetTerm(1)
        JetCloseDatabase(3) JetDetachDatabase2W(3) JetEndSession(2) JetGetSystemParameterW(6);
    // mf, mfplat, mfreadwrite, mmdevapi: Bilder und Töne umrechnen, Kamera und Ton
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => MFCreateDeviceSource(2) MFEnumDeviceSources(3) MFCreateAlignedMemoryBuffer(3) MFCreateAsyncResult(4)
        MFCreateAttributes(2) MFCreateDXGIDeviceManager(2) MFCreateDXGISurfaceBuffer(5) MFCreateEventQueue(1) MFCreateMediaBufferWrapper(4)
        MFCreateMediaEvent(5) MFCreateMediaType(1) MFCreateMemoryBuffer(2) MFCreatePresentationDescriptor(3) MFCreateSample(1)
        MFCreateStreamDescriptor(4) MFCreateWaveFormatExFromMFMediaType(4) MFFrameRateToAverageTimePerFrame(3) MFInitMediaTypeFromWaveFormatEx(3)
        MFLockDXGIDeviceManager(2) MFUnlockDXGIDeviceManager(0) MFSerializeAttributesToStream(3) MFStartup(2) MFShutdown(0)
        MFCreateSourceReaderFromMediaSource(3) ActivateAudioInterfaceAsync(5) MFCreateSensorGroup(2);
    // ndfapi: die Netzwerkdiagnose
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => NdfCloseIncident(1) NdfCreateWebIncident(2) NdfExecuteDiagnosis(2);
    // wevtapi: Ereignisse lesen. Unsere haben einen anderen Aufbau, siehe Admin Center.
    NOT_SUPPORTED => u64 = 0 => EvtCreateRenderContext(3) EvtQuery(4) EvtCreateBookmark(1) EvtOpenChannelConfig(3) EvtOpenChannelEnum(2)
        EvtOpenLog(3) EvtOpenPublisherEnum(2) EvtOpenPublisherMetadata(5) EvtSubscribe(8);
    6 => u64 = 0 => EvtNextEventMetadata(2) EvtOpenEventMetadataEnum(2);
    6 => i32 = 0 => EvtClose(1) EvtNext(6) EvtRender(7) EvtFormatMessage(9) EvtGetChannelConfigProperty(6) EvtGetEventMetadataProperty(6) EvtGetLogInfo(5)
        EvtGetObjectArrayProperty(7) EvtGetObjectArraySize(2) EvtGetPublisherMetadataProperty(6) EvtNextChannelPath(4) EvtNextPublisherId(4) EvtUpdateBookmark(2);
    // wer: Berichte über Abstürze gehen nirgendwohin.
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => WerReportCreate(4) WerReportAddDump(7) WerReportAddFile(4) WerReportSetParameter(4) WerReportSubmit(4)
        WerReportCloseHandle(1);
    // wtsapi32: Den Ausweis eines Benutzers bekommt auch unter Windows nur ein Dienst mit dem Recht dazu. ERROR_PRIVILEGE_NOT_HELD
    1314 => i32 = 0 => WTSQueryUserToken(2);
    // powrprof: Niemand meldet, wenn sich die Energieeinstellungen ändern.
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => PowerSettingRegisterNotification(4) PowerSettingUnregisterNotification(1);
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => PowerRegisterForEffectivePowerModeNotifications(4) PowerUnregisterFromEffectivePowerModeNotifications(1);
    // winusb: Geräte öffnet kein Programm selbst, darum ist auch kein Handle gültig.
    NOT_SUPPORTED => i32 = 0 => WinUsb_Initialize(2);
    6 => i32 = 0 => WinUsb_Free(1) WinUsb_GetAssociatedInterface(3) WinUsb_GetOverlappedResult(4) WinUsb_ReadPipe(6) WinUsb_ResetPipe(2)
        WinUsb_SetCurrentAlternateSetting(2) WinUsb_WritePipe(6);
    // winmm: Geräte, die man mit Worten steuert, etwa ein CD-Laufwerk. MCIERR_DEVICE_NOT_INSTALLED
    NOT_SUPPORTED => u32 = 306 => mciSendCommandA(4) mciSendCommandW(4);
    // winmm: MIDI gibt es noch nicht, Ton steht in `sound`.
    0 => u32 = 0 => midiInGetNumDevs(0) midiOutGetNumDevs(0);
    NOT_SUPPORTED => u32 = BAD_DEVICE => midiInAddBuffer(3) midiInClose(1) midiInGetDevCapsW(3) midiInMessage(4) midiInOpen(5) midiInPrepareHeader(3)
        midiInReset(1) midiInStart(1) midiInStop(1) midiInUnprepareHeader(3) midiOutClose(1) midiOutGetDevCapsW(3) midiOutLongMsg(3) midiOutMessage(4)
        midiOutOpen(5) midiOutPrepareHeader(3) midiOutReset(1) midiOutShortMsg(2) midiOutUnprepareHeader(3);
    // winscard: nobody looks after smart card readers, as when the service for them is off. SCARD_E_NO_SERVICE, and then no handle is a valid one.
    0 => u32 = 0x8010_001d => SCardEstablishContext(4);
    0 => u32 = 6 => SCardReleaseContext(1) SCardIsValidContext(1) SCardListReadersA(4) SCardListReadersW(4) SCardConnectA(6) SCardConnectW(6)
        SCardDisconnect(2) SCardReconnect(5) SCardBeginTransaction(1) SCardEndTransaction(2) SCardTransmit(7) SCardControl(7) SCardCancel(1)
        SCardGetStatusChangeA(4) SCardGetStatusChangeW(4) SCardStatusA(7) SCardStatusW(7) SCardGetAttrib(4) SCardFreeMemory(2);
    // dsound: recording. Programs can use waveIn or WASAPI for that.
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => DirectSoundCaptureCreate(3) DirectSoundCaptureCreate8(3) DirectSoundCaptureEnumerateA(2)
        DirectSoundCaptureEnumerateW(2) DirectSoundFullDuplexCreate(10);
    // xmllite: libarchive wants the name to load at all, but reads XML only in .xar archives.
    NOT_SUPPORTED => u32 = E_NOT_IMPLEMENTED => CreateXmlReader(3) CreateXmlWriter(3);
}
/// SCARD_IO_REQUEST: the protocol and the size of this header
#[no_mangle]
pub static g_rgSCardT0Pci: [u32; 2] = [1, 8];
#[no_mangle]
pub static g_rgSCardT1Pci: [u32; 2] = [2, 8];
#[no_mangle]
pub static g_rgSCardRawPci: [u32; 2] = [0x1_0000, 8];

// Hier steckt ein Wert ganz im Aufruf, mit 32 Bit braucht er mehr Wörter als mit 64.
const NARROW: bool = size_of::<usize>() == 4;
#[bridge::export]
pub extern "system" fn MFTEnumEx(_: nt::Values<{ if NARROW { 9 } else { 6 } }>) -> u32 {
    E_NOT_IMPLEMENTED
}
#[bridge::export]
pub extern "system" fn WinUsb_ControlTransfer(_: nt::Values<{ if NARROW { 7 } else { 6 } }>) -> i32 {
    set_last_error(6);
    0
}
/// Die Uhr von mfplat, in Schritten von 100 ns
#[bridge::export]
pub extern "system" fn MFGetSystemTime() -> nt::Full {
    unsafe { client::kernel32::GetTickCount64() as nt::Full * 10_000 }
}

// ---- winmm: die Uhr ----
#[bridge::export]
pub extern "system" fn timeGetTime() -> u32 {
    unsafe { client::kernel32::GetTickCount64() as u32 }
}
const FINEST: u32 = 1;
const COARSEST: u32 = 1_000_000;
/// Der Kernel weckt immer auf die Millisekunde genau, umstellen muss er dafür nichts.
fn period(milliseconds: u32) -> u32 {
    if (FINEST..=COARSEST).contains(&milliseconds) { 0 } else { 97 } // TIMERR_NOCANDO
}
#[bridge::export]
pub extern "system" fn timeBeginPeriod(milliseconds: u32) -> u32 {
    period(milliseconds)
}
#[bridge::export]
pub extern "system" fn timeEndPeriod(milliseconds: u32) -> u32 {
    period(milliseconds)
}
#[bridge::export]
pub unsafe extern "system" fn timeGetDevCaps(caps: *mut [u32; 2], size: u32) -> u32 {
    if caps.is_null() || size < 8 {
        return 97;
    }
    caps.write([FINEST, COARSEST]);
    0
}

// ---- bcryptprimitives ----
/// Sichere Zufallszahlen vom Kernel. Hier rechnet jeder fest damit, dass es klappt, darum endet das Programm sonst.
#[bridge::export]
pub unsafe extern "system" fn ProcessPrng(buffer: *mut u8, size: usize) -> i32 {
    for at in (0..size).step_by(256) {
        let status = NtQuerySystemInformation(nt::SYSTEM_RANDOM, buffer.add(at), (size - at).min(256) as u32, null_mut());
        assert!(status == nt::Status::SUCCESS, "Zufallszahlen: {status:?}");
    }
    1
}

// ---- rpcrt4: UUIDs als Text ----
type Uuid = [u8; 16];
pub fn show(id: &Uuid) -> String {
    let mut text = format!("{:08x}-{:04x}-{:04x}-", u32::from_le_bytes([id[0], id[1], id[2], id[3]]), u16::from_le_bytes([id[4], id[5]]), u16::from_le_bytes([id[6], id[7]]));
    for (i, byte) in id[8..].iter().enumerate() {
        text += &format!("{}{byte:02x}", if i == 2 { "-" } else { "" });
    }
    text
}
pub fn parse(text: &str) -> Option<Uuid> {
    let bytes = text.as_bytes();
    if bytes.len() != 36 || [8, 13, 18, 23].iter().any(|&at| bytes[at] != b'-') {
        return None;
    }
    let digits: Vec<u8> = bytes.iter().enumerate().filter(|(at, _)| ![8, 13, 18, 23].contains(at))
        .map(|(_, &c)| char::from(c).to_digit(16).map(|digit| digit as u8)).collect::<Option<_>>()?;
    let mut id = [0; 16];
    // Die ersten drei Teile stehen im Speicher verkehrt herum.
    let places = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    digits.chunks_exact(2).zip(places).for_each(|(pair, at)| id[at] = pair[0] << 4 | pair[1]);
    Some(id)
}
unsafe fn give<T: Copy + Default>(units: &[T], text: *mut *mut T) -> u32 {
    let block = RtlAllocateHeap(client::heap(), 0, size_of_val(units) + size_of::<T>()).cast::<T>();
    if block.is_null() {
        return 14;
    }
    core::ptr::copy_nonoverlapping(units.as_ptr(), block, units.len());
    block.add(units.len()).write(T::default());
    text.write(block);
    0
}
unsafe fn free<T>(text: *mut *mut T) -> u32 {
    if !text.is_null() && !(*text).is_null() {
        RtlFreeHeap(client::heap(), 0, (*text).cast());
        text.write(null_mut());
    }
    0
}
unsafe fn known(id: *const Uuid) -> Uuid {
    if id.is_null() { [0; 16] } else { id.read_unaligned() }
}
#[bridge::export]
pub unsafe extern "system" fn NdrOleAllocate(size: usize) -> *mut u8 {
    RtlAllocateHeap(client::heap(), 0, size)
}
#[bridge::export]
pub unsafe extern "system" fn NdrOleFree(block: *mut u8) {
    if !block.is_null() {
        RtlFreeHeap(client::heap(), 0, block);
    }
}
/// Zufällig, Fassung 4 nach RFC 9562
#[bridge::export]
pub unsafe extern "system" fn UuidCreate(id: *mut Uuid) -> u32 {
    let mut new = [0; 16];
    ProcessPrng(new.as_mut_ptr(), 16);
    new[7] = new[7] & 0x0f | 0x40;
    new[8] = new[8] & 0x3f | 0x80;
    id.write_unaligned(new);
    0
}
#[bridge::export]
pub unsafe extern "system" fn UuidToStringW(id: *const Uuid, text: *mut *mut u16) -> u32 {
    give(&show(&known(id)).encode_utf16().collect::<Vec<_>>(), text)
}
#[bridge::export]
pub unsafe extern "system" fn UuidToStringA(id: *const Uuid, text: *mut *mut u8) -> u32 {
    give(show(&known(id)).as_bytes(), text)
}
#[bridge::export]
pub unsafe extern "system" fn UuidFromStringW(text: *const u16, id: *mut Uuid) -> u32 {
    let found = if text.is_null() { Some([0; 16]) } else { parse(&from_utf16(slice(text)).collect::<String>()) };
    let Some(found) = found else { return 1705 }; // RPC_S_INVALID_STRING_UUID
    id.write_unaligned(found);
    0
}
#[bridge::export]
pub unsafe extern "system" fn UuidFromStringA(text: *const u8, id: *mut Uuid) -> u32 {
    let found = if text.is_null() { Some([0; 16]) } else { core::str::from_utf8(slice(text)).ok().and_then(parse) };
    let Some(found) = found else { return 1705 }; // RPC_S_INVALID_STRING_UUID
    id.write_unaligned(found);
    0
}
#[bridge::export]
pub unsafe extern "system" fn RpcStringFreeW(text: *mut *mut u16) -> u32 {
    free(text)
}
#[bridge::export]
pub unsafe extern "system" fn RpcStringFreeA(text: *mut *mut u8) -> u32 {
    free(text)
}

// ---- propsys ----
/// Art und Inhalt eines PROPVARIANT, soweit es ein Text ist
unsafe fn text_in<'a>(value: *const u16) -> Option<&'a [u16]> {
    const BSTR: u16 = 8;
    const WIDE: u16 = 31;
    let pointer = value.add(4).cast::<*const u16>().read_unaligned();
    (matches!(*value, BSTR | WIDE) && !pointer.is_null()).then(|| slice(pointer))
}
#[bridge::export]
pub unsafe extern "system" fn PropVariantToString(value: *const u16, buffer: *mut u16, size: u32) -> u32 {
    if size == 0 {
        return 0x8007_0057;
    }
    buffer.write(0);
    let text = match *value {
        0 => &[],
        _ => match text_in(value) {
            Some(text) => text,
            None => return E_NOT_IMPLEMENTED, // Zahlen und Zeiten kommen hier noch nicht vor.
        },
    };
    let fits = text.len().min(size as usize - 1);
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, fits);
    buffer.add(fits).write(0);
    if fits < text.len() { 0x8007_007a } else { 0 }
}
/// Gleich sind zwei Werte derselben Art mit demselben Inhalt. Umgerechnet wird nicht.
#[bridge::export]
pub unsafe extern "system" fn VariantCompare(one: *const u16, two: *const u16) -> i32 {
    if *one != *two {
        return if *one < *two { -1 } else { 1 };
    }
    let order = match (text_in(one), text_in(two)) {
        (Some(one), Some(two)) => one.cmp(two),
        _ => {
            let long = match *one {
                0 | 1 => 0,
                16 | 17 => 1,
                2 | 11 | 18 => 2,
                3 | 4 | 10 | 19 | 22 | 23 => 4,
                _ => 8,
            };
            let part = |value: *const u16| core::slice::from_raw_parts(value.add(4).cast::<u8>(), long);
            part(one).iter().rev().cmp(part(two).iter().rev())
        }
    };
    order as i32
}

// ---- userenv ----
/// Der Benutzer hat ein festes Profil auf diesem Rechner.
#[bridge::export]
pub unsafe extern "system" fn GetProfileType(flags: *mut u32) -> i32 {
    if flags.is_null() {
        set_last_error(87);
        return 0;
    }
    flags.write(0);
    1
}
/// Eine Klasse als Wert, die Kopie gibt `PropVariantClear` frei.
#[bridge::export]
pub unsafe extern "system" fn InitPropVariantFromCLSID(class: *const [u8; 16], value: *mut u16) -> u32 {
    const CLASS: u16 = 72;
    const SIZE: usize = 8 + 2 * size_of::<usize>();
    value.cast::<u8>().write_bytes(0, SIZE);
    let copy = RtlAllocateHeap(client::heap(), 0, 16);
    if copy.is_null() {
        return 0x8007_000e;
    }
    core::ptr::copy_nonoverlapping(class.cast(), copy, 16);
    value.write(CLASS);
    value.add(4).cast::<*mut u8>().write_unaligned(copy);
    0
}

// ---- dbghelp ----
/// Aus dem Namen im Programm wird der im Quelltext. Nur die von C++ sehen anders aus, und die zerlegt hier noch niemand, sie bleiben, wie sie sind.
#[bridge::export]
pub unsafe extern "system" fn UnDecorateSymbolName(name: *const u8, to: *mut u8, size: u32, _flags: u32) -> u32 {
    if name.is_null() || to.is_null() || size < 2 {
        set_last_error(87);
        return 0;
    }
    let name = Some(slice(name)).filter(|name| !name.is_empty()).unwrap_or(b" ?? ");
    // So kürzt Windows: Ein Zeichen bleibt neben der 0 noch frei.
    let fits = if name.len() < size as usize { name.len() } else { size as usize - 2 };
    core::ptr::copy_nonoverlapping(name.as_ptr(), to, fits);
    to.add(fits).write(0);
    fits as u32
}
/// Eine der 16 Listen im Kopf einer Programmdatei. `mapped`: Sie ist so geladen, wie sie läuft, und nicht nur gelesen.
#[bridge::export]
pub unsafe extern "system" fn ImageDirectoryEntryToDataEx(base: u64, mapped: u8, entry: u16, size: *mut u32, section: *mut u64) -> u64 {
    if !section.is_null() {
        section.write(0);
    }
    size.write(0);
    let half = |at: u64| (at as *const u16).read_unaligned();
    let word = |at: u64| (at as *const u32).read_unaligned();
    // Die unteren Bits zeigen, dass jemand die Datei nur als Daten geladen hat.
    let (base, mapped) = (base & !3, mapped != 0 && base & 3 == 0);
    if base == 0 || half(base) != 0x5a4d {
        set_last_error(193);
        return 0;
    }
    let head = base + u64::from(word(base + 0x3c));
    let optional = head + 24;
    let lists = optional + if half(optional) == 0x20b { 112 } else { 96 };
    if word(head) != 0x4550 || u32::from(entry) >= word(lists - 4).min(16) {
        set_last_error(87);
        return 0;
    }
    let (place, length) = (word(lists + 8 * u64::from(entry)), word(lists + 8 * u64::from(entry) + 4));
    if place == 0 {
        set_last_error(0);
        return 0;
    }
    size.write(length);
    if mapped || place < word(optional + 60) {
        return base + u64::from(place);
    }
    let sections = optional + u64::from(half(head + 20));
    let found = (0..u64::from(half(head + 6))).map(|at| sections + 40 * at).find(|&at| (word(at + 12)..word(at + 12).saturating_add(word(at + 16))).contains(&place));
    found.map_or(0, |at| base + u64::from(place - word(at + 12)) + u64::from(word(at + 20)))
}
#[bridge::export]
pub unsafe extern "system" fn ImageDirectoryEntryToData(base: u64, mapped: u8, entry: u16, size: *mut u32) -> u64 {
    ImageDirectoryEntryToDataEx(base, mapped, entry, size, null_mut())
}
