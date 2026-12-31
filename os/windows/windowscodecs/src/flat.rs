// SPDX-License-Identifier: GPL-2.0-or-later
//! Die einfachen Funktionen. Die meisten rufen nur eine Methode des Objekts auf, das als erster Wert kommt. Es darf auch von woanders sein.
use crate::{color::Context, factory::Factory, source::*, *};
use core::arch::naked_asm;

/// Springt zur Methode mit dieser Nummer, alle Werte bleiben, wo sie sind.
macro_rules! methods {
    ($($number:literal => $($name:ident)*;)*) => { $($(
        #[no_mangle]
        #[unsafe(naked)]
        pub unsafe extern "C" fn $name() {
            #[cfg(target_arch = "x86_64")]
            naked_asm!("mov rax, [rcx]", "jmp [rax + 8 * {number}]", number = const $number);
            #[cfg(target_arch = "x86")]
            naked_asm!("mov eax, [esp + 4]", "mov eax, [eax]", "jmp [eax + 4 * {number}]", number = const $number);
        }
    )*)* };
}
methods! {
    3 => IWICPalette_InitializePredefined_Proxy IWICBitmapSource_GetSize_Proxy IEnumString_Next_WIC_Proxy IWICFastMetadataEncoder_Commit_Proxy
        IWICMetadataQueryReader_GetContainerFormat_Proxy IWICBitmapEncoder_Initialize_Proxy IWICBitmapFrameEncode_Initialize_Proxy;
    4 => IWICPalette_InitializeCustom_Proxy IWICBitmapSource_GetPixelFormat_Proxy IPropertyBag2_Write_Proxy IWICBitmapLock_GetStride_Proxy
        IWICColorContext_InitializeFromMemory_Proxy IWICComponentInfo_GetCLSID_Proxy IWICFastMetadataEncoder_GetMetadataQueryWriter_Proxy
        IWICMetadataQueryReader_GetLocation_Proxy IWICBitmapFrameEncode_SetSize_Proxy IWICImagingFactory_CreateDecoderFromStream_Proxy
        IWICMetadataBlockReader_GetCount_Proxy;
    5 => IWICPalette_InitializeFromBitmap_Proxy IWICBitmapSource_GetResolution_Proxy IEnumString_Reset_WIC_Proxy IWICBitmapLock_GetDataPointer_STA_Proxy
        IWICMetadataQueryReader_GetMetadataByName_Proxy IWICBitmapEncoder_GetEncoderInfo_Proxy IWICBitmapFrameEncode_SetResolution_Proxy
        IWICImagingFactory_CreateDecoderFromFileHandle_Proxy IWICMetadataBlockReader_GetReaderByIndex_Proxy;
    6 => IWICPalette_InitializeFromPalette_Proxy IWICBitmapSource_CopyPalette_Proxy IWICComponentInfo_GetAuthor_Proxy IWICMetadataQueryReader_GetEnumerator_Proxy
        IWICBitmapDecoder_GetDecoderInfo_Proxy IWICImagingFactory_CreateComponentInfo_Proxy;
    7 => IWICPalette_GetType_Proxy IWICBitmapSource_CopyPixels_Proxy IWICMetadataQueryWriter_SetMetadataByName_Proxy IWICBitmapEncoder_SetPalette_Proxy
        IWICBitmapFrameEncode_SetColorContexts_Proxy IWICBitmapDecoder_CopyPalette_Proxy;
    8 => IWICPalette_GetColorCount_Proxy IWICFormatConverter_Initialize_Proxy IWICBitmapScaler_Initialize_Proxy IWICBitmapClipper_Initialize_Proxy
        IWICBitmapFlipRotator_Initialize_Proxy IWICBitmap_Lock_Proxy IWICComponentInfo_GetVersion_Proxy IWICMetadataQueryWriter_RemoveMetadataByName_Proxy
        IWICBitmapEncoder_SetThumbnail_Proxy IWICBitmapDecoder_GetMetadataQueryReader_Proxy IWICBitmapFrameDecode_GetMetadataQueryReader_Proxy
        IWICImagingFactory_CreateEncoder_Proxy;
    9 => IWICPalette_GetColors_Proxy IWICBitmap_SetPalette_Proxy IWICComponentInfo_GetSpecVersion_Proxy IWICBitmapFrameEncode_SetThumbnail_Proxy
        IWICBitmapDecoder_GetPreview_Proxy IWICBitmapFrameDecode_GetColorContexts_Proxy IWICImagingFactory_CreatePalette_Proxy;
    10 => IWICBitmap_SetResolution_Proxy IWICComponentInfo_GetFriendlyName_Proxy IWICBitmapEncoder_CreateNewFrame_Proxy IWICBitmapDecoder_GetColorContexts_Proxy
        IWICBitmapFrameDecode_GetThumbnail_Proxy IWICImagingFactory_CreateFormatConverter_Proxy;
    11 => IWICBitmapCodecInfo_GetContainerFormat_Proxy IWICBitmapEncoder_Commit_Proxy IWICBitmapFrameEncode_WriteSource_Proxy IWICBitmapDecoder_GetThumbnail_Proxy
        IWICImagingFactory_CreateBitmapScaler_Proxy;
    12 => IWICPalette_HasAlpha_Proxy IWICBitmapEncoder_GetMetadataQueryWriter_Proxy IWICBitmapFrameEncode_Commit_Proxy IWICBitmapDecoder_GetFrameCount_Proxy
        IWICImagingFactory_CreateBitmapClipper_Proxy;
    13 => IWICBitmapFrameEncode_GetMetadataQueryWriter_Proxy IWICBitmapDecoder_GetFrame_Proxy IWICPixelFormatInfo_GetBitsPerPixel_Proxy
        IWICImagingFactory_CreateBitmapFlipRotator_Proxy;
    14 => IWICStream_InitializeFromIStream_Proxy IWICBitmapCodecInfo_GetDeviceManufacturer_Proxy IWICPixelFormatInfo_GetChannelCount_Proxy
        IWICImagingFactory_CreateStream_Proxy;
    15 => IWICBitmapCodecInfo_GetDeviceModels_Proxy IWICPixelFormatInfo_GetChannelMask_Proxy;
    16 => IWICStream_InitializeFromMemory_Proxy IWICBitmapCodecInfo_GetMimeTypes_Proxy;
    17 => IWICBitmapCodecInfo_GetFileExtensions_Proxy IWICImagingFactory_CreateBitmap_Proxy;
    18 => IWICBitmapCodecInfo_DoesSupportAnimation_Proxy IWICImagingFactory_CreateBitmapFromSource_Proxy;
    20 => IWICBitmapCodecInfo_DoesSupportLossless_Proxy IWICImagingFactory_CreateBitmapFromMemory_Proxy;
    21 => IWICBitmapCodecInfo_DoesSupportMultiframe_Proxy IWICImagingFactory_CreateBitmapFromHBITMAP_Proxy;
    22 => IWICImagingFactory_CreateBitmapFromHICON_Proxy;
    24 => IWICImagingFactory_CreateFastMetadataEncoderFromDecoder_Proxy;
    25 => IWICImagingFactory_CreateFastMetadataEncoderFromFrameDecode_Proxy;
    26 => IWICImagingFactory_CreateQueryWriter_Proxy;
    27 => IWICImagingFactory_CreateQueryWriterFromReader_Proxy;
    31 => IWICComponentFactory_CreateMetadataWriterFromReader_Proxy;
    33 => IWICComponentFactory_CreateQueryWriterFromBlockWriter_Proxy;
}

/// Erste Fassung 0x236, die aus Windows 8 heißt 0x237.
#[bridge::export]
pub unsafe extern "system" fn WICCreateImagingFactory_Proxy(version: u32, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    if !matches!(version, 0x236 | 0x237) {
        return 0x8898_2f0b;
    }
    Ref::new(Factory).give(result)
}
/// Für `ole32`, wenn ein Programm die Klasse über COM will
#[bridge::export]
pub unsafe extern "system" fn NyuImagingFactory(interface: *const Guid, result: *mut u64) -> u32 {
    let mut object = core::ptr::null_mut();
    let status = Ref::new(Factory).query(interface, &mut object);
    result.write(object as u64);
    status
}
#[bridge::export]
pub unsafe extern "system" fn WICCreateColorContext_Proxy(_factory: *mut (), result: *mut *mut ()) -> u32 {
    if result.is_null() { INVALID } else { Ref::new(Context::default()).give(result) }
}
#[bridge::export]
pub unsafe extern "system" fn WICConvertBitmapSource(wanted: *const Guid, source: *mut (), result: *mut *mut ()) -> u32 {
    if wanted.is_null() || source.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    let held = Held::new(source);
    match Any::new(source).and_then(|source| source.id()) {
        Ok(format) if format == *wanted => {
            result.write(held.raw());
            core::mem::forget(held);
            OK
        }
        Ok(_) => {
            let converter = Ref::new(Converter::default());
            let begin: unsafe extern "system" fn(*mut (), *mut (), *const Guid, u32, *mut (), f64, u32) -> u32 = com::method(converter.raw() as u64, 8);
            match begin(converter.raw(), source, wanted, 0, core::ptr::null_mut(), 0.0, 0) {
                OK => converter.give(result),
                error => error,
            }
        }
        Err(error) => error,
    }
}
/// Fragt den Schreiber nach seinem Format und rechnet das Bild darin um, wenn es ein anderes hat.
#[bridge::export]
pub unsafe extern "system" fn WICSetEncoderFormat_Proxy(source: *mut (), _palette: *mut (), frame: *mut (), result: *mut *mut ()) -> u32 {
    if source.is_null() || frame.is_null() || result.is_null() {
        return INVALID;
    }
    let mut format = match Any::new(source).and_then(|source| source.id()) {
        Ok(format) => format,
        Err(error) => return error,
    };
    let status = com::method::<unsafe extern "system" fn(*mut (), *mut Guid) -> u32>(frame as u64, 6)(frame, &mut format);
    if status as i32 >= 0 { WICConvertBitmapSource(&format, source, result) } else { status }
}
#[bridge::export]
pub unsafe extern "system" fn WICCreateBitmapFromSection(width: u32, height: u32, format: *const Guid, section: nt::Word, stride: u32, offset: u32, result: *mut *mut ()) -> u32 {
    const WRITE: u32 = 2;
    const GRANULARITY: u32 = 0x1_0000;
    if format.is_null() || result.is_null() || width == 0 || height == 0 || width.max(height) > i32::MAX as u32 {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    let format = match format::find(&*format) {
        Ok(format) => format,
        Err(error) => return error,
    };
    // Ohne Angabe sind die Zeilen auf vier Bytes gerundet.
    let stride = if stride == 0 { format.row(width).next_multiple_of(4) } else { stride as usize };
    let inside = (offset % GRANULARITY) as usize;
    let Some(bytes) = stride.checked_mul(height as usize).filter(|_| stride >= format.row(width)).and_then(|bytes| bytes.checked_add(inside)) else { return INVALID };
    let view = MapViewOfFile(section as u64, WRITE, 0, offset - inside as u32, bytes as u64);
    if view == 0 {
        return 0x8007_0000 | client::last_error() & 0xffff;
    }
    Bitmap::shared([width, height], format, stride, view, (view as *mut u8).add(inside)).give(result)
}
#[bridge::export]
pub unsafe extern "system" fn WICMapGuidToShortName(id: *const Guid, room: u32, buffer: *mut u16, done: *mut u32) -> u32 {
    if id.is_null() {
        return INVALID;
    }
    let Some((name, _)) = info::short_names().find(|(_, known)| known == &*id) else { return 0x8898_2f40 };
    if !buffer.is_null() && (room as usize) <= name.len() {
        // Es kommt an, was hineinpasst, und die Länge bleibt, wie sie war.
        for (i, letter) in name.encode_utf16().take((room as usize).saturating_sub(1)).chain([0]).take(room as usize).enumerate() {
            buffer.add(i).write(letter);
        }
        return TOO_SMALL;
    }
    text_out(name, room, buffer, done, TOO_SMALL)
}
#[bridge::export]
pub unsafe extern "system" fn WICMapShortNameToGuid(name: *const u16, result: *mut Guid) -> u32 {
    if name.is_null() || result.is_null() {
        return INVALID;
    }
    let name = text(name);
    info::short_names().find(|(known, _)| known.eq_ignore_ascii_case(&name)).map_or(0x8898_2f40, |(_, id)| put(result, id))
}
