use std::mem::{ManuallyDrop, size_of};
use std::path::PathBuf;

use anyhow::Result;
use windows::Win32::Foundation::{
    BOOL, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC,
    E_NOTIMPL, GlobalFree, HANDLE, HGLOBAL, HWND, POINT, S_OK, TRUE,
};
use windows::Win32::System::Com::{
    DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject, IDataObject_Impl,
    IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, DoDragDrop, IDropSource,
    IDropSource_Impl, OleInitialize,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP, SHCreateStdEnumFmtEtc};
use windows::core::{HRESULT, implement, w};

fn preferred_drop_effect_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }
}

/// Serializes `paths` into a Win32 `DROPFILES` (`CF_HDROP`) wide-string byte buffer.
pub fn build_hdrop_bytes(paths: &[PathBuf]) -> Vec<u8> {
    let mut wide_chars: Vec<u16> = Vec::new();
    for p in paths {
        let s = p.as_os_str().to_string_lossy();
        wide_chars.extend(s.encode_utf16());
        wide_chars.push(0);
    }
    wide_chars.push(0); // double-null terminator

    let header = DROPFILES {
        pFiles: size_of::<DROPFILES>() as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: BOOL(0),
        fWide: TRUE,
    };

    let mut out = Vec::with_capacity(size_of::<DROPFILES>() + wide_chars.len() * 2);
    let hdr_bytes = unsafe {
        std::slice::from_raw_parts((&header as *const DROPFILES).cast::<u8>(), size_of::<DROPFILES>())
    };
    out.extend_from_slice(hdr_bytes);
    for ch in wide_chars {
        out.extend_from_slice(&ch.to_le_bytes());
    }
    out
}

fn alloc_hglobal_bytes(bytes: &[u8]) -> windows::core::Result<HGLOBAL> {
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len())?;
        let ptr = GlobalLock(hmem).cast::<u8>();
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return Err(windows::core::Error::from_win32());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(hmem);
        Ok(hmem)
    }
}

/// Places selected files onto the Windows OS clipboard as `CF_HDROP` + `Preferred DropEffect`
/// so users can paste (`Ctrl+V`) directly into Windows Explorer, WhatsApp, Discord, Chrome, etc.
pub fn copy_files_to_os_clipboard(paths: &[PathBuf], is_cut: bool) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let hdrop_bytes = build_hdrop_bytes(paths);
    let hdrop_h = alloc_hglobal_bytes(&hdrop_bytes)?;
    let effect_val: u32 = if is_cut {
        DROPEFFECT_MOVE.0
    } else {
        DROPEFFECT_COPY.0
    };
    let effect_h = match alloc_hglobal_bytes(&effect_val.to_le_bytes()) {
        Ok(h) => h,
        Err(e) => {
            unsafe {
                let _ = GlobalFree(hdrop_h);
            }
            return Err(e.into());
        }
    };
    let pref_fmt = preferred_drop_effect_format();

    unsafe {
        if let Err(err) = OpenClipboard(HWND::default()) {
            let _ = GlobalFree(hdrop_h);
            let _ = GlobalFree(effect_h);
            return Err(err.into());
        }
        let res = (|| -> Result<()> {
            EmptyClipboard()?;
            if let Err(err) = SetClipboardData(CF_HDROP.0 as u32, HANDLE(hdrop_h.0)) {
                let _ = GlobalFree(hdrop_h);
                let _ = GlobalFree(effect_h);
                return Err(err.into());
            }
            if pref_fmt != 0 {
                if SetClipboardData(pref_fmt, HANDLE(effect_h.0)).is_err() {
                    let _ = GlobalFree(effect_h);
                }
            } else {
                let _ = GlobalFree(effect_h);
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        res
    }
}

/// Reads `CF_HDROP` file paths (and cut/copy `Preferred DropEffect`) from the Windows OS clipboard.
pub fn read_files_from_os_clipboard() -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_err() {
            return None;
        }
        OpenClipboard(HWND::default()).ok()?;

        let mut paths = Vec::new();
        let mut is_cut = false;

        if let Ok(handle) = GetClipboardData(CF_HDROP.0 as u32) {
            let hdrop = HDROP(handle.0);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; len as usize + 1];
                    let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if copied > 0 {
                        let s = String::from_utf16_lossy(&buf[..copied as usize]);
                        paths.push(PathBuf::from(s));
                    }
                }
            }
        }

        let pref_fmt = preferred_drop_effect_format();
        if pref_fmt != 0 && IsClipboardFormatAvailable(pref_fmt).is_ok() {
            if let Ok(eff_h) = GetClipboardData(pref_fmt) {
                let hglob = HGLOBAL(eff_h.0);
                if GlobalSize(hglob) >= 4 {
                    let ptr = GlobalLock(hglob).cast::<u8>();
                    if !ptr.is_null() {
                        let bytes = std::slice::from_raw_parts(ptr, 4);
                        let eff = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                        is_cut = (eff & DROPEFFECT_MOVE.0) != 0 && (eff & DROPEFFECT_COPY.0) == 0;
                        let _ = GlobalUnlock(hglob);
                    }
                }
            }
        }

        let _ = CloseClipboard();
        if paths.is_empty() {
            None
        } else {
            Some((paths, is_cut))
        }
    }
}

#[implement(IDropSource)]
struct WynxDropSource;

impl IDropSource_Impl for WynxDropSource_Impl {
    fn QueryContinueDrag(
        &self,
        fescapepressed: BOOL,
        grfkeystate: MODIFIERKEYS_FLAGS,
    ) -> HRESULT {
        if fescapepressed.as_bool() {
            DRAGDROP_S_CANCEL
        } else if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[implement(IDataObject)]
struct WynxDataObject {
    hdrop_bytes: Vec<u8>,
    pref_fmt: u16,
    preferred_effect: u32,
}

impl WynxDataObject {
    fn supports_format(&self, fmt: &FORMATETC) -> bool {
        (fmt.tymed & (TYMED_HGLOBAL.0 as u32)) != 0
            && fmt.dwAspect == DVASPECT_CONTENT.0
            && (fmt.cfFormat == CF_HDROP.0 || (self.pref_fmt != 0 && fmt.cfFormat == self.pref_fmt))
    }
}

impl IDataObject_Impl for WynxDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        if pformatetcin.is_null() {
            return Err(windows::core::Error::from(DV_E_FORMATETC));
        }
        let fmt = unsafe { &*pformatetcin };
        if !self.supports_format(fmt) {
            return Err(windows::core::Error::from(DV_E_FORMATETC));
        }

        let hglob = if fmt.cfFormat == CF_HDROP.0 {
            alloc_hglobal_bytes(&self.hdrop_bytes)?
        } else {
            alloc_hglobal_bytes(&self.preferred_effect.to_le_bytes())?
        };

        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: hglob },
            pUnkForRelease: ManuallyDrop::new(None),
        })
    }

    fn GetDataHere(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *mut STGMEDIUM,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        if pformatetc.is_null() {
            return DV_E_FORMATETC;
        }
        let fmt = unsafe { &*pformatetc };
        if self.supports_format(fmt) {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        if !pformatetcout.is_null() {
            unsafe {
                (*pformatetcout).ptd = std::ptr::null_mut();
            }
        }
        E_NOTIMPL
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: BOOL,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, dwdirection: u32) -> windows::core::Result<IEnumFORMATETC> {
        if dwdirection != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        let mut formats = vec![FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        }];
        if self.pref_fmt != 0 {
            formats.push(FORMATETC {
                cfFormat: self.pref_fmt,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            });
        }
        unsafe { SHCreateStdEnumFmtEtc(&formats) }
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: Option<&IAdviseSink>,
    ) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn DUnadvise(&self, _dwconnection: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

/// Initiates a native Windows OLE `DoDragDrop` session carrying `CF_HDROP` so the user
/// can drag files out of WynxExp directly into WhatsApp, Chrome, Discord, Explorer, or Desktop.
/// Returns the resulting Win32 `DROPEFFECT` bitmask (`DROPEFFECT_COPY.0`, `DROPEFFECT_MOVE.0`, or `0`).
pub fn start_external_file_drag(paths: &[PathBuf]) -> u32 {
    let real_paths: Vec<PathBuf> = paths.iter().filter(|p| p.exists()).cloned().collect();
    if real_paths.is_empty() {
        return 0;
    }

    unsafe {
        let _ = OleInitialize(None);
        let pref_fmt = preferred_drop_effect_format() as u16;
        let data_obj: IDataObject = WynxDataObject {
            hdrop_bytes: build_hdrop_bytes(&real_paths),
            pref_fmt,
            preferred_effect: DROPEFFECT_COPY.0,
        }
        .into();
        let drop_src: IDropSource = WynxDropSource.into();
        let mut out_effect = DROPEFFECT(0);
        let _ = DoDragDrop(
            &data_obj,
            &drop_src,
            DROPEFFECT_COPY | DROPEFFECT_MOVE,
            &mut out_effect,
        );
        out_effect.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdrop_buffer_has_valid_dropfiles_header_and_double_null() {
        let paths = vec![PathBuf::from(r"C:\Temp\a.txt"), PathBuf::from(r"C:\Temp\b.png")];
        let bytes = build_hdrop_bytes(&paths);
        assert!(bytes.len() > size_of::<DROPFILES>() + 10);
        let p_files = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        assert_eq!(p_files, size_of::<DROPFILES>() as u32);
        // Must end with two UTF-16 nulls (4 zero bytes).
        assert_eq!(&bytes[bytes.len() - 4..], &[0, 0, 0, 0]);
    }
}
