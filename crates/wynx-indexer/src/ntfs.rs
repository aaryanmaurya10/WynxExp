use std::ffi::c_void;
use std::mem::size_of;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use anyhow::{Context, Result};
use parking_lot::RwLock;
use tracing::{debug, info, warn};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_HANDLE_EOF, ERROR_JOURNAL_NOT_ACTIVE, GENERIC_READ,
    HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    CREATE_USN_JOURNAL_DATA, FSCTL_CREATE_USN_JOURNAL, FSCTL_ENUM_USN_DATA,
    FSCTL_GET_NTFS_VOLUME_DATA, FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, MFT_ENUM_DATA_V0,
    NTFS_VOLUME_DATA_BUFFER, READ_USN_JOURNAL_DATA_V0, USN_JOURNAL_DATA_V0, USN_REASON_CLOSE,
    USN_REASON_FILE_CREATE, USN_REASON_FILE_DELETE, USN_REASON_RENAME_NEW_NAME,
    USN_REASON_RENAME_OLD_NAME, USN_RECORD_V2,
};
use windows::core::{HRESULT, PCWSTR};
use wynx_core::{FileFlags, VolumeId, VolumeKind};

use crate::arena::{IndexStore, NONE_NODE, NodeId};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;

/// 1 MiB reusable buffer for `FSCTL_ENUM_USN_DATA` / `FSCTL_READ_USN_JOURNAL` batches.
const IOCTL_BUFFER_BYTES: usize = 1024 * 1024;

/// Discovered Windows volume metadata prior to scanning.
#[derive(Debug, Clone)]
pub struct DetectedVolume {
    /// E.g. `"C:\\"`
    pub root: String,
    /// E.g. `"\\\\.\\C:"` (empty for network shares)
    pub device_path: String,
    pub label: String,
    pub kind: VolumeKind,
}

/// RAII wrapper around a Win32 `HANDLE`.
pub struct OwnedHandle(pub HANDLE);

unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && self.0 != HANDLE::default() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Enumerates mounted Windows logical drives (`C:\`, `D:\`, etc.) and classifies their filesystem.
pub fn discover_volumes() -> Result<Vec<DetectedVolume>> {
    let mut buf = vec![0u16; 512];
    let len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) };
    if len == 0 {
        return Err(windows::core::Error::from_win32().into());
    }
    if (len as usize) > buf.len() {
        buf.resize(len as usize + 1, 0);
        unsafe { GetLogicalDriveStringsW(Some(&mut buf)) };
    }

    let mut volumes = Vec::new();
    let mut slice = &buf[..];
    while let Some(nul_pos) = slice.iter().position(|&c| c == 0) {
        if nul_pos == 0 {
            break;
        }
        let drive_w = &slice[..nul_pos];
        let root = String::from_utf16_lossy(drive_w);
        slice = &slice[nul_pos + 1..];

        let mut root_z: Vec<u16> = drive_w.to_vec();
        root_z.push(0);

        let drive_type = unsafe { GetDriveTypeW(PCWSTR(root_z.as_ptr())) };
        if drive_type != DRIVE_FIXED && drive_type != DRIVE_REMOVABLE && drive_type != DRIVE_REMOTE
        {
            continue;
        }

        let mut label_buf = [0u16; 260];
        let mut fs_buf = [0u16; 64];
        let ok = unsafe {
            GetVolumeInformationW(
                PCWSTR(root_z.as_ptr()),
                Some(&mut label_buf),
                None,
                None,
                None,
                Some(&mut fs_buf),
            )
        };

        let (label, fs_name) = if ok.is_ok() {
            (utf16_z_to_string(&label_buf), utf16_z_to_string(&fs_buf))
        } else {
            (String::new(), String::new())
        };

        let kind = if drive_type == DRIVE_REMOTE {
            VolumeKind::Network
        } else {
            match fs_name.to_ascii_uppercase().as_str() {
                "NTFS" => VolumeKind::Ntfs,
                "FAT32" => VolumeKind::Fat32,
                "EXFAT" => VolumeKind::ExFat,
                "REFS" => VolumeKind::ReFs,
                _ => VolumeKind::Other,
            }
        };

        let drive_letter = root.chars().next().unwrap_or('C');
        let device_path = if drive_type == DRIVE_REMOTE {
            String::new()
        } else {
            format!(r"\\.\{drive_letter}:")
        };

        volumes.push(DetectedVolume {
            root,
            device_path,
            label,
            kind,
        });
    }

    Ok(volumes)
}

/// Active USN journal coordinates returned after a successful NTFS scan.
#[derive(Debug, Clone)]
pub struct NtfsScanMeta {
    pub volume_id: VolumeId,
    pub device_path: String,
    pub journal_id: u64,
    pub next_usn: i64,
    pub entry_count: usize,
    pub scan_ms: u64,
}

/// Error classifying whether an NTFS scan failed due to missing elevation (allowing fallback).
#[derive(Debug, thiserror::Error)]
pub enum NtfsScanError {
    #[error("access denied opening raw volume {0} (requires Administrator / SeManageVolumePrivilege)")]
    AccessDenied(String),
    #[error("NTFS scan error on {path}: {source}")]
    Other {
        path: String,
        #[source]
        source: anyhow::Error,
    },
}

/// Opens a raw volume handle (`\\.\C:`) for MFT/USN IOCTLs.
pub fn open_volume_handle(device_path: &str) -> Result<OwnedHandle, NtfsScanError> {
    let mut wide: Vec<u16> = device_path.encode_utf16().collect();
    wide.push(0);

    let res = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };

    match res {
        Ok(h) if h != INVALID_HANDLE_VALUE => Ok(OwnedHandle(h)),
        Ok(_) => Err(NtfsScanError::Other {
            path: device_path.to_string(),
            source: anyhow::anyhow!("CreateFileW returned INVALID_HANDLE_VALUE"),
        }),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_ACCESS_DENIED.0) => {
            Err(NtfsScanError::AccessDenied(device_path.to_string()))
        }
        Err(e) => Err(NtfsScanError::Other {
            path: device_path.to_string(),
            source: e.into(),
        }),
    }
}

/// Scans an NTFS volume's MFT directly via `FSCTL_ENUM_USN_DATA` into `store`.
pub fn scan_ntfs_volume(
    vol: &DetectedVolume,
    volume_id: VolumeId,
    store: &mut IndexStore,
) -> Result<NtfsScanMeta, NtfsScanError> {
    let start = Instant::now();
    let handle = open_volume_handle(&vol.device_path)?;

    // Log MFT geometry when available for diagnostics.
    let mut ntfs_data = NTFS_VOLUME_DATA_BUFFER::default();
    let mut bytes_ret = 0u32;
    let geom_ok = unsafe {
        DeviceIoControl(
            handle.0,
            FSCTL_GET_NTFS_VOLUME_DATA,
            None,
            0,
            Some((&mut ntfs_data as *mut NTFS_VOLUME_DATA_BUFFER).cast::<c_void>()),
            size_of::<NTFS_VOLUME_DATA_BUFFER>() as u32,
            Some(&mut bytes_ret),
            None,
        )
    };
    if geom_ok.is_ok() && ntfs_data.BytesPerFileRecordSegment > 0 {
        let est_records =
            ntfs_data.MftValidDataLength / (ntfs_data.BytesPerFileRecordSegment as i64);
        debug!(
            volume = %vol.root,
            est_mft_records = est_records,
            "NTFS volume geometry retrieved"
        );
    }

    // Query or initialize the USN Change Journal so we get a consistent HighUsn watermark.
    let journal = query_or_create_journal(handle.0).map_err(|e| NtfsScanError::Other {
        path: vol.device_path.clone(),
        source: e,
    })?;

    let high_usn = journal.as_ref().map_or(i64::MAX, |j| j.NextUsn);
    let mut enum_data = MFT_ENUM_DATA_V0 {
        StartFileReferenceNumber: 0,
        LowUsn: 0,
        HighUsn: high_usn,
    };

    let mut buffer = vec![0u8; IOCTL_BUFFER_BYTES];
    // Defer parent FRN -> NodeId resolution until all records for this volume are ingested,
    // because MFT enumeration yields records in MFT slot order rather than tree order.
    let mut pending_parents: Vec<(NodeId, u64)> = Vec::with_capacity(131_072);
    let mut name_scratch = String::with_capacity(260);
    let mut count = 0usize;

    loop {
        let mut returned = 0u32;
        let res = unsafe {
            DeviceIoControl(
                handle.0,
                FSCTL_ENUM_USN_DATA,
                Some((&enum_data as *const MFT_ENUM_DATA_V0).cast::<c_void>()),
                size_of::<MFT_ENUM_DATA_V0>() as u32,
                Some(buffer.as_mut_ptr().cast::<c_void>()),
                buffer.len() as u32,
                Some(&mut returned),
                None,
            )
        };

        if let Err(err) = res {
            if err.code() == HRESULT::from_win32(ERROR_HANDLE_EOF.0) {
                break;
            }
            return Err(NtfsScanError::Other {
                path: vol.device_path.clone(),
                source: err.into(),
            });
        }

        let valid_bytes = returned as usize;
        if valid_bytes < size_of::<u64>() {
            break;
        }

        // First 8 bytes contain the next `StartFileReferenceNumber`.
        let next_frn = u64::from_le_bytes(buffer[..8].try_into().unwrap());
        let mut offset = 8usize;

        while offset + size_of::<u32>() <= valid_bytes {
            let rec_len =
                u32::from_le_bytes(buffer[offset..offset + 4].try_into().unwrap()) as usize;
            if rec_len < size_of::<USN_RECORD_V2>() || offset + rec_len > valid_bytes {
                break;
            }

            let major_ver = u16::from_le_bytes(buffer[offset + 4..offset + 6].try_into().unwrap());
            if major_ver == 2 {
                // SAFETY: bounds checked above against `valid_bytes` and `size_of::<USN_RECORD_V2>()`.
                let rec = unsafe { &*(buffer.as_ptr().add(offset).cast::<USN_RECORD_V2>()) };
                let name_off = rec.FileNameOffset as usize;
                let name_len = rec.FileNameLength as usize;

                if name_off + name_len <= rec_len && name_len >= 2 {
                    let utf16_ptr = unsafe { buffer.as_ptr().add(offset + name_off).cast::<u16>() };
                    let utf16_slice = unsafe { std::slice::from_raw_parts(utf16_ptr, name_len / 2) };
                    decode_utf16_into(utf16_slice, &mut name_scratch);

                    let flags = FileFlags::from_win32_attrs(rec.FileAttributes);
                    let node_id = store.alloc_node(
                        volume_id,
                        rec.FileReferenceNumber,
                        NONE_NODE,
                        &name_scratch,
                        flags,
                        0,
                        0,
                    );
                    pending_parents.push((node_id, rec.ParentFileReferenceNumber));
                    count += 1;
                }
            }
            offset += rec_len;
        }

        if next_frn <= enum_data.StartFileReferenceNumber {
            break;
        }
        enum_data.StartFileReferenceNumber = next_frn;
    }

    // Pass 2: resolve every node's parent NodeId now that all FRNs on this volume are mapped.
    let root_node = store.volumes[volume_id as usize].root_node;
    for (node_id, parent_frn) in pending_parents {
        let parent_node = store
            .resolve_frn(volume_id, parent_frn)
            .unwrap_or(root_node);
        store.parent_ids[node_id as usize] = parent_node;
    }

    let scan_ms = start.elapsed().as_millis() as u64;
    let (journal_id, next_usn) = journal.map_or((0, 0), |j| (j.UsnJournalID, j.NextUsn));
    if let Some(v) = store.volumes.get_mut(volume_id as usize) {
        v.info.usn_active = journal_id != 0;
        v.info.last_usn = next_usn;
        v.info.scan_ms = scan_ms;
    }

    info!(
        volume = %vol.root,
        entries = count,
        scan_ms,
        journal_id,
        "NTFS MFT scan complete"
    );

    Ok(NtfsScanMeta {
        volume_id,
        device_path: vol.device_path.clone(),
        journal_id,
        next_usn,
        entry_count: count,
        scan_ms,
    })
}

fn query_or_create_journal(handle: HANDLE) -> Result<Option<USN_JOURNAL_DATA_V0>> {
    let mut journal = USN_JOURNAL_DATA_V0::default();
    let mut bytes_ret = 0u32;
    let res = unsafe {
        DeviceIoControl(
            handle,
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some((&mut journal as *mut USN_JOURNAL_DATA_V0).cast::<c_void>()),
            size_of::<USN_JOURNAL_DATA_V0>() as u32,
            Some(&mut bytes_ret),
            None,
        )
    };

    match res {
        Ok(()) => Ok(Some(journal)),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_JOURNAL_NOT_ACTIVE.0) => {
            let create = CREATE_USN_JOURNAL_DATA {
                MaximumSize: 32 * 1024 * 1024,
                AllocationDelta: 8 * 1024 * 1024,
            };
            let create_res = unsafe {
                DeviceIoControl(
                    handle,
                    FSCTL_CREATE_USN_JOURNAL,
                    Some((&create as *const CREATE_USN_JOURNAL_DATA).cast::<c_void>()),
                    size_of::<CREATE_USN_JOURNAL_DATA>() as u32,
                    None,
                    0,
                    Some(&mut bytes_ret),
                    None,
                )
            };
            if create_res.is_err() {
                return Ok(None);
            }
            let requery = unsafe {
                DeviceIoControl(
                    handle,
                    FSCTL_QUERY_USN_JOURNAL,
                    None,
                    0,
                    Some((&mut journal as *mut USN_JOURNAL_DATA_V0).cast::<c_void>()),
                    size_of::<USN_JOURNAL_DATA_V0>() as u32,
                    Some(&mut bytes_ret),
                    None,
                )
            };
            if requery.is_ok() {
                Ok(Some(journal))
            } else {
                Ok(None)
            }
        }
        Err(e) => Err(e).context("FSCTL_QUERY_USN_JOURNAL failed"),
    }
}

/// Spawns a background OS thread monitoring `FSCTL_READ_USN_JOURNAL` for real-time updates.
pub struct UsnWatcherHandle {
    stop_flag: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl UsnWatcherHandle {
    pub fn spawn(meta: NtfsScanMeta, store: Arc<RwLock<IndexStore>>) -> Result<Self> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let handle = open_volume_handle(&meta.device_path)
            .map_err(|e| anyhow::anyhow!("cannot open USN watcher handle: {e}"))?;

        let thread = thread::Builder::new()
            .name(format!("usn-watch-vol{}", meta.volume_id))
            .spawn(move || {
                run_usn_loop(handle, meta, store, stop_clone);
            })
            .context("failed to spawn USN watcher thread")?;

        Ok(Self {
            stop_flag,
            thread: Some(thread),
        })
    }

    pub fn stop(mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for UsnWatcherHandle {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run_usn_loop(
    handle: OwnedHandle,
    meta: NtfsScanMeta,
    store: Arc<RwLock<IndexStore>>,
    stop: Arc<AtomicBool>,
) {
    let reason_mask = USN_REASON_FILE_CREATE
        | USN_REASON_FILE_DELETE
        | USN_REASON_RENAME_OLD_NAME
        | USN_REASON_RENAME_NEW_NAME
        | USN_REASON_CLOSE;

    let mut read_data = READ_USN_JOURNAL_DATA_V0 {
        StartUsn: meta.next_usn,
        ReasonMask: reason_mask,
        ReturnOnlyOnClose: 0,
        Timeout: 500, // Wake every 500ms if idle so shutdown is responsive.
        BytesToWaitFor: 1,
        UsnJournalID: meta.journal_id,
    };

    let mut buffer = vec![0u8; 256 * 1024];
    let mut name_scratch = String::with_capacity(260);

    while !stop.load(Ordering::Relaxed) {
        let mut returned = 0u32;
        let res = unsafe {
            DeviceIoControl(
                handle.0,
                FSCTL_READ_USN_JOURNAL,
                Some((&read_data as *const READ_USN_JOURNAL_DATA_V0).cast::<c_void>()),
                size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
                Some(buffer.as_mut_ptr().cast::<c_void>()),
                buffer.len() as u32,
                Some(&mut returned),
                None,
            )
        };

        if let Err(err) = res {
            warn!(volume = %meta.device_path, error = %err, "USN journal read interrupted");
            thread::sleep(std::time::Duration::from_secs(1));
            continue;
        }

        let valid_bytes = returned as usize;
        if valid_bytes <= size_of::<i64>() {
            continue;
        }

        let next_usn = i64::from_le_bytes(buffer[..8].try_into().unwrap());
        read_data.StartUsn = next_usn;

        // Batch all parsed records from this buffer under a single short write lock.
        let mut guard = store.write();
        let mut offset = 8usize;
        let mut events_in_batch = 0u64;

        while offset + size_of::<u32>() <= valid_bytes {
            let rec_len =
                u32::from_le_bytes(buffer[offset..offset + 4].try_into().unwrap()) as usize;
            if rec_len < size_of::<USN_RECORD_V2>() || offset + rec_len > valid_bytes {
                break;
            }
            let major_ver = u16::from_le_bytes(buffer[offset + 4..offset + 6].try_into().unwrap());
            if major_ver == 2 {
                let rec = unsafe { &*(buffer.as_ptr().add(offset).cast::<USN_RECORD_V2>()) };
                let reason = rec.Reason;

                if reason & USN_REASON_FILE_DELETE != 0 {
                    guard.remove_by_frn(meta.volume_id, rec.FileReferenceNumber);
                    events_in_batch += 1;
                } else if reason & USN_REASON_RENAME_OLD_NAME != 0 {
                    // Rename-new will re-insert or update under the same FRN; mark dirty on new name.
                    events_in_batch += 1;
                } else if reason & (USN_REASON_FILE_CREATE | USN_REASON_RENAME_NEW_NAME) != 0 {
                    let name_off = rec.FileNameOffset as usize;
                    let name_len = rec.FileNameLength as usize;
                    if name_off + name_len <= rec_len && name_len >= 2 {
                        let utf16_ptr =
                            unsafe { buffer.as_ptr().add(offset + name_off).cast::<u16>() };
                        let utf16_slice =
                            unsafe { std::slice::from_raw_parts(utf16_ptr, name_len / 2) };
                        decode_utf16_into(utf16_slice, &mut name_scratch);
                        let flags = FileFlags::from_win32_attrs(rec.FileAttributes);
                        guard.upsert_usn_entry(
                            meta.volume_id,
                            rec.FileReferenceNumber,
                            rec.ParentFileReferenceNumber,
                            &name_scratch,
                            flags,
                        );
                        events_in_batch += 1;
                    }
                }
            }
            offset += rec_len;
        }

        guard.usn_events_processed += events_in_batch;
        if let Some(v) = guard.volumes.get_mut(meta.volume_id as usize) {
            v.info.last_usn = next_usn;
        }
    }
}

fn decode_utf16_into(utf16: &[u16], out: &mut String) {
    out.clear();
    for ch in std::char::decode_utf16(utf16.iter().copied()) {
        out.push(ch.unwrap_or(char::REPLACEMENT_CHARACTER));
    }
}

fn utf16_z_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}
