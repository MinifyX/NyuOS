// SPDX-License-Identifier: GPL-2.0-or-later
//! Dieselben Aufrufe wie für Dateien, wenn die Datei auf einer Freigabe liegt, siehe `shares`.
//!
//! Zwischen Netz und Speicher des Programms liegt immer ein eigener Puffer. So hält nie jemand die Verbindung fest, während sein Speicher
//! erst noch aus einer Datei geholt wird.
use super::*;
use crate::shares::{self, File};

/// So viel geht höchstens auf einmal über das Netz.
const MOST: u64 = 1 << 20;

impl Call<'_> {
    pub(super) fn get_share(&self, handle: u64) -> Result<Option<(Arc<File>, u32)>, Status> {
        let (object, granted) = self.object(handle)?;
        Ok(if let Object::Share(file) = object { Some((file, granted)) } else { None })
    }
    pub(super) fn open_share(&self, place: shares::Target, target: u64, result: u64, request: &fat::Request, inherit: bool) -> Outcome {
        let (file, access, action) = File::open(place, request)?;
        write(result, [0u64, action.into()])?;
        self.give_as(self.process(), target, Object::Share(Arc::new(file)), access, inherit)
    }
    pub(super) fn list_share(&self, file: &File, class: u32, [result, buffer, length, single]: [u64; 4], restart: bool) -> Outcome {
        if !file.is_directory() {
            return Err(Status::INVALID_PARAMETER);
        }
        check_memory()?;
        write(result, [0u64; 2])?;
        let (length, start) = (u64::from(length as u32), name_start(class)?);
        let bytes = file.list(restart, |waiting| {
            let (mut bytes, mut last): (Vec<u8>, _) = (Vec::new(), None);
            while let Some(found) = waiting.front() {
                let at = bytes.len().next_multiple_of(8);
                let end = at + start + 2 * found.name.len();
                if end as u64 > length {
                    break;
                }
                bytes.try_reserve(end - bytes.len()).map_err(|_| Status::NO_MEMORY)?;
                bytes.resize(at, 0);
                let (info, mut head) = (&found.info, [0; 104]);
                for (i, part) in [info.times[0], info.times[1], info.times[2], info.times[3], info.size, info.allocated].iter().enumerate() {
                    head[8 + 8 * i..][..8].copy_from_slice(&part.to_le_bytes());
                }
                head[56..60].copy_from_slice(&info.attributes.to_le_bytes());
                head[60..64].copy_from_slice(&(2 * found.name.len() as u32).to_le_bytes());
                // Nummern verrät die Freigabe beim Auflisten nicht.
                bytes.extend_from_slice(list_head(class, &mut head, 0));
                bytes.extend(found.name.iter().flat_map(|unit| unit.to_le_bytes()));
                if let Some(last) = last.replace(at) {
                    bytes[last..last + 4].copy_from_slice(&((at - last) as u32).to_le_bytes());
                }
                waiting.pop_front();
                if single as u8 != 0 {
                    break;
                }
            }
            match bytes.is_empty() {
                true => Err(if waiting.is_empty() { Status::NO_MORE_FILES } else { Status::BUFFER_TOO_SMALL }),
                false => Ok(bytes),
            }
        })?;
        user::write_bytes(buffer, &bytes)?;
        write(result, [0u64, bytes.len() as u64])?;
        DONE
    }
    pub(super) fn read_share(&self, file: &File, buffer: u64, length: u32, offset: Option<i64>) -> Result<u64, Status> {
        if file.is_directory() {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        check_memory()?;
        let mut position = (!file.background).then(|| file.position.lock());
        let start = match (offset, &position) {
            (Some(offset), _) => u64::try_from(offset).map_err(|_| Status::INVALID_PARAMETER)?,
            (None, Some(position)) => **position,
            (None, None) => return Err(Status::INVALID_PARAMETER),
        };
        let (length, mut count) = (u64::from(length), 0);
        while count < length && !self.thread.is_ending() {
            let bytes = match file.read(start.saturating_add(count), (length - count).min(MOST) as u32) {
                // Was schon da ist, geht nicht verloren. Der nächste Aufruf meldet den Fehler.
                Err(_) if count > 0 => break,
                bytes => bytes?,
            };
            if bytes.is_empty() {
                break;
            }
            user::write_with(buffer.wrapping_add(count), &bytes, Fetch::Always)?;
            count += bytes.len() as u64;
        }
        if count == 0 && length != 0 {
            return Err(Status::END_OF_FILE);
        }
        if let Some(position) = &mut position {
            **position = start + count;
        }
        self.process().traffic.add(inspect::READ, count);
        Ok(count)
    }
    pub(super) fn write_share(&self, file: &File, buffer: u64, length: u64, offset: i64, only_append: bool) -> Result<u64, Status> {
        if file.is_directory() {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        check_memory()?;
        let mut position = (!file.background).then(|| file.position.lock());
        let start = match (offset, &position) {
            _ if only_append => file.info()?.size,
            (END_POSITION, _) => file.info()?.size,
            (CURRENT_POSITION, Some(position)) => **position,
            (offset, _) => u64::try_from(offset).map_err(|_| Status::INVALID_PARAMETER)?,
        };
        let mut piece = zeroed(length.min(MOST) as usize)?;
        let mut count = 0;
        while count < length && !self.thread.is_ending() {
            let part = &mut piece[..(length - count).min(MOST) as usize];
            user::read_with(buffer.wrapping_add(count), part, Fetch::Always)?;
            let mut done = 0;
            while done < part.len() {
                done += file.write(start.saturating_add(count + done as u64), &part[done..])? as usize;
            }
            count += done as u64;
        }
        if let Some(position) = &mut position {
            **position = start + count;
        }
        self.process().traffic.add(inspect::WRITE, count);
        Ok(count)
    }
    pub(super) fn query_share(&self, file: &File, granted: u32, [result, buffer]: [u64; 2], length: u32, class: u32) -> Outcome {
        let mut data: Vec<u8> = Vec::new();
        let may = |access: u32| if granted & access == access { Ok(()) } else { Err(Status::ACCESS_DENIED) };
        let mut text = None;
        check_memory()?;
        match class {
            FILE_ACCESS_INFORMATION => data.extend(granted.to_le_bytes()),
            FILE_BASIC_INFORMATION => {
                may(FILE_READ_ATTRIBUTES)?;
                let info = file.info()?;
                info.times.iter().chain(&[info.attributes.into()]).for_each(|part| data.extend(part.to_le_bytes()));
            }
            FILE_STANDARD_INFORMATION => {
                let info = file.info()?;
                let about = 1 | u64::from(file.is_deleted()) << 32 | u64::from(file.is_directory()) << 40;
                [info.allocated, info.size, about].iter().for_each(|part| data.extend(part.to_le_bytes()));
            }
            FILE_INTERNAL_INFORMATION => data.extend(file.number().to_le_bytes()),
            FILE_POSITION_INFORMATION => data.extend(file.position.lock().to_le_bytes()),
            FILE_MODE_INFORMATION => data.extend(file.mode.to_le_bytes()),
            FILE_ALL_INFORMATION => {
                may(FILE_READ_ATTRIBUTES)?;
                let info = file.info()?;
                let position = *file.position.lock();
                let parts = all_of(info.times, info.attributes, [info.allocated, info.size], [file.is_deleted(), file.is_directory()], [file.number(), granted.into(), position, file.mode.into()]);
                parts.iter().for_each(|part| data.extend(part.to_le_bytes()));
                text = Some(file.local_path());
            }
            FILE_NAME_INFORMATION => text = Some(file.local_path()),
            // Statt eines Laufwerks. Dahinter gehört der Name von oben.
            FILE_VOLUME_NAME_INFORMATION => text = Some(r"\??\UNC".encode_utf16().collect()),
            _ => return Err(Status::NOT_IMPLEMENTED),
        }
        let mut status = Status::SUCCESS;
        if let Some(text) = text {
            data.extend((2 * text.len() as u32).to_le_bytes());
            data.extend(text.iter().flat_map(|unit| unit.to_le_bytes()));
            if length >= if class == FILE_ALL_INFORMATION { 104 } else { 8 } && (length as usize) < data.len() {
                // Der Anfang steht trotzdem da, und wie lang es ganz wäre.
                data.truncate(length as usize & !1);
                status = Status::BUFFER_OVERFLOW;
            }
        }
        if (length as usize) < data.len() {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        user::write_bytes(buffer, &data)?;
        write(result, [u64::from(status.0), data.len() as u64])?;
        if status == Status::SUCCESS { DONE } else { Err(status) }
    }
    /// Die Länge für `class` hat der Aufrufer geprüft.
    pub(super) fn set_share(&self, file: &File, granted: u32, [result, buffer]: [u64; 2], length: u32, class: u32) -> Outcome {
        let may = |access: u32| if granted & access == access { Ok(()) } else { Err(Status::ACCESS_DENIED) };
        let size = || u64::try_from(read::<i64>(buffer)?).map_err(|_| Status::INVALID_PARAMETER);
        check_memory()?;
        match class {
            FILE_POSITION_INFORMATION => *file.position.lock() = size()?,
            FILE_BASIC_INFORMATION => {
                may(FILE_WRITE_ATTRIBUTES)?;
                let [created, accessed, written, changed, attributes]: [u64; 5] = read(buffer)?;
                // 0 und -1 heißen: so lassen.
                file.change([created, accessed, written, changed].map(|time| if time > i64::MAX as u64 { 0 } else { time }), attributes as u32)?;
            }
            FILE_DISPOSITION_INFORMATION => {
                may(DELETE)?;
                let mut delete = [0u8];
                user::read_bytes(buffer, &mut delete)?;
                file.set_delete(delete[0] != 0)?;
            }
            FILE_RENAME_INFORMATION => {
                may(DELETE)?;
                let [replace, root]: [u64; 2] = read(buffer)?;
                let size: u32 = read(buffer.wrapping_add(16))?;
                if root != 0 {
                    return Err(Status::NOT_SUPPORTED);
                }
                if size % 2 != 0 || size > length - 20 {
                    return Err(Status::INVALID_PARAMETER);
                }
                let mut path = vec![0u16; MAX_PATH];
                let path = path.get_mut(..size as usize / 2).ok_or(Status::NAME_TOO_LONG)?;
                read_units(buffer.wrapping_add(20), size.into())?.iter().zip(&mut *path).for_each(|(unit, to)| *to = *unit);
                let path = on_drive(path).ok_or(Status::OBJECT_PATH_SYNTAX_BAD)?;
                let to = shares::target(path, &*self.who()?).ok_or(Status::NOT_SAME_DEVICE)??;
                file.rename(to, replace as u8 != 0)?;
            }
            FILE_END_OF_FILE_INFORMATION | FILE_ALLOCATION_INFORMATION => {
                may(FILE_WRITE_DATA)?;
                let new = size()?;
                // Platz im Voraus belegen wäre nur schneller, verkleinern muss wirken.
                if class == FILE_END_OF_FILE_INFORMATION || new < file.info()?.size {
                    file.set_size(new)?;
                }
            }
            _ => return Err(Status::NOT_IMPLEMENTED),
        }
        write(result, [0u64; 2])?;
        DONE
    }
    /// Angaben über das Laufwerk, `None` bei einer unbekannten Klasse
    pub(super) fn share_volume(&self, file: &File, class: u32) -> Result<Option<Vec<u8>>, Status> {
        const REMOTE: u64 = 0x10; // FILE_REMOTE_DEVICE
        let mut data = Vec::new();
        match class {
            FILE_FS_DEVICE_INFORMATION => data.extend((u64::from(FILE_DEVICE_DISK) | REMOTE << 32).to_le_bytes()),
            FILE_FS_SIZE_INFORMATION => {
                let (all, free, sectors, bytes) = file.space()?;
                [all, free, u64::from(sectors) | u64::from(bytes) << 32].iter().for_each(|part| data.extend(part.to_le_bytes()));
            }
            FILE_FS_FULL_SIZE_INFORMATION => {
                let (all, free, sectors, bytes) = file.space()?;
                [all, free, free, u64::from(sectors) | u64::from(bytes) << 32].iter().for_each(|part| data.extend(part.to_le_bytes()));
            }
            FILE_FS_VOLUME_INFORMATION => {
                let (serial, mut label) = file.label()?;
                label.truncate(100);
                data.extend([0; 8]);
                data.extend(serial.to_le_bytes());
                data.extend((2 * label.len() as u32).to_le_bytes());
                data.extend([0; 2]);
                data.extend(label.into_iter().flat_map(u16::to_le_bytes));
            }
            FILE_FS_ATTRIBUTE_INFORMATION => {
                // Behält Groß- und Kleinschreibung, kennt Unicode. Große Dateien gehen, deshalb heißt es nicht FAT32.
                data.extend(6u32.to_le_bytes());
                data.extend(255u32.to_le_bytes());
                data.extend(8u32.to_le_bytes());
                data.extend("NTFS".encode_utf16().flat_map(u16::to_le_bytes));
            }
            _ => return Ok(None),
        }
        Ok(Some(data))
    }
    pub(super) fn lock_share(&self, file: &File, start: u64, length: u64, alone: bool, at_once: bool) -> Outcome {
        loop {
            // Der Server würde auch warten, aber dann käme solange niemand sonst an ihn heran.
            match file.lock_part(start, length, Some(alone)) {
                Err(Status::LOCK_NOT_GRANTED | Status::FILE_LOCK_CONFLICT) if !at_once && !self.thread.is_ending() => scheduler::sleep_until(time::now() + 100 * time::MILLISECOND),
                result => return result.and(DONE),
            }
        }
    }

    /// Siehe `NyuChangeShare`.
    pub(super) fn change_share(&self) -> Outcome {
        self.may_change(NO_PARAMETERS)?;
        let [action, letter, address, text, units] = self.arguments()?;
        if units > 2048 {
            return Err(Status::INVALID_PARAMETER);
        }
        check_memory()?;
        let address = if address == 0 { None } else { Some(read::<SocketAddress>(address)?) };
        let mut wide = read_units(text, 2 * units)?;
        // Einmal groß genug, damit beim Wachsen kein Stück vom Kennwort liegen bleibt.
        let mut plain = Vec::with_capacity(3 * wide.len());
        let mut all = true;
        for c in char::decode_utf16(wide.iter().copied()) {
            all &= c.is_ok();
            plain.extend(c.unwrap_or(' ').encode_utf8(&mut [0; 4]).as_bytes());
        }
        let plain = krypto::Secret::from(plain);
        krypto::wipe(&mut wide);
        let text = core::str::from_utf8(&plain).ok().filter(|_| all).ok_or(Status::INVALID_PARAMETER)?;
        shares::change(self.process(), &*self.who()?, action as u32, letter as u32, address, text)?;
        DONE
    }
    /// Siehe `NyuQueryShares`.
    pub(super) fn query_shares(&self) -> Outcome {
        let [server, units, buffer, length, needed] = self.arguments()?;
        if units > 255 {
            return Err(Status::INVALID_PARAMETER);
        }
        write(needed, 0u32)?;
        check_memory()?;
        let server = if units == 0 { Vec::new() } else { read_units(server, 2 * units)? };
        let server = String::from_utf16(&server).map_err(|_| Status::OBJECT_NAME_INVALID)?;
        let text = shares::query(&*self.who()?, &server)?;
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        write(needed, bytes.len() as u32)?;
        if bytes.len() > length as u32 as usize {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        // Ohne Inhalt braucht es auch keinen Platz dafür.
        if !bytes.is_empty() {
            user::write_bytes(buffer, &bytes)?;
        }
        DONE
    }
}
