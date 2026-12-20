use std::collections::HashSet;
use std::ffi::c_void;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use anyhow::{Context, Result};
use flume::{Receiver, Sender};
use moka::sync::Cache;
use parking_lot::Mutex;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};
use windows::Win32::Foundation::{E_ABORT, HINSTANCE, HWND, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HDC, HGDIOBJ,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_RENAMEONCOLLISION, FOF_SILENT,
    FOS_FILEMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, FileOperation, IFileOpenDialog,
    IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    IShellItemImageFactory, SEE_MASK_INVOKEIDLIST, SHCreateItemFromParsingName, SHELLEXECUTEINFOW,
    SIGDN_FILESYSPATH, SIIGBF, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HRESULT, Interface, PCWSTR, implement};

/// Decoded RGBA8 icon or thumbnail bitmap ready for GPU atlas upload.
#[derive(Debug, Clone)]
pub struct ThumbnailBitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ThumbnailKey {
    pub path: PathBuf,
    pub size: u32,
}

/// Asynchronous lazy thumbnail & shell icon service backed by `IShellItemImageFactory`
/// on a dedicated STA COM worker pool and a bounded `moka` cache.
pub struct ThumbnailService {
    cache: Cache<ThumbnailKey, Arc<ThumbnailBitmap>>,
    in_flight: Arc<Mutex<HashSet<ThumbnailKey>>>,
    tx: Sender<(ThumbnailKey, Option<Arc<dyn Fn() + Send + Sync>>)>,
}

impl ThumbnailService {
    #[must_use]
    pub fn new(max_entries: u64) -> Self {
        let cache: Cache<ThumbnailKey, Arc<ThumbnailBitmap>> = Cache::builder()
            .max_capacity(max_entries)
            .build();
        let in_flight: Arc<Mutex<HashSet<ThumbnailKey>>> = Arc::new(Mutex::new(HashSet::new()));
        let (tx, rx) = flume::bounded::<(ThumbnailKey, Option<Arc<dyn Fn() + Send + Sync>>)>(512);

        for idx in 0..2 {
            let rx_c = rx.clone();
            let cache_c = cache.clone();
            let flight_c = Arc::clone(&in_flight);
            let _ = thread::Builder::new()
                .name(format!("wynx-thumb-sta-{idx}"))
                .spawn(move || thumbnail_sta_loop(rx_c, cache_c, flight_c));
        }

        Self {
            cache,
            in_flight,
            tx,
        }
    }

    /// Returns a cached bitmap immediately if ready, or schedules background extraction
    /// and invokes `on_ready` when decoded.
    pub fn get_or_request(
        &self,
        path: &Path,
        size: u32,
        on_ready: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Option<Arc<ThumbnailBitmap>> {
        let key = ThumbnailKey {
            path: path.to_path_buf(),
            size,
        };
        if let Some(hit) = self.cache.get(&key) {
            return Some(hit);
        }

        let mut guard = self.in_flight.lock();
        if guard.contains(&key) {
            return None;
        }
        guard.insert(key.clone());
        drop(guard);

        if self.tx.try_send((key.clone(), on_ready)).is_err() {
            self.in_flight.lock().remove(&key);
        }
        None
    }
}

fn thumbnail_sta_loop(
    rx: Receiver<(ThumbnailKey, Option<Arc<dyn Fn() + Send + Sync>>)>,
    cache: Cache<ThumbnailKey, Arc<ThumbnailBitmap>>,
    in_flight: Arc<Mutex<HashSet<ThumbnailKey>>>,
) {
    let co_init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let need_uninit = co_init.is_ok();

    while let Ok((key, on_ready)) = rx.recv() {
        if cache.get(&key).is_none() {
            match extract_shell_thumbnail(&key.path, key.size) {
                Ok(bmp) => {
                    cache.insert(key.clone(), Arc::new(bmp));
                    if let Some(cb) = on_ready {
                        cb();
                    }
                }
                Err(err) => {
                    debug!(path = %key.path.display(), error = %err, "Thumbnail extraction skipped");
                }
            }
        }
        in_flight.lock().remove(&key);
    }

    if need_uninit {
        unsafe { CoUninitialize() };
    }
}

struct OwnedHbitmap(windows::Win32::Graphics::Gdi::HBITMAP);
impl Drop for OwnedHbitmap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

struct OwnedDc(HDC);
impl Drop for OwnedDc {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

fn extract_shell_thumbnail(path: &Path, size: u32) -> Result<ThumbnailBitmap> {
    extract_shell_thumbnail_with_flags(path, size, SIIGBF_RESIZETOFIT)
}

fn extract_shell_thumbnail_with_flags(
    path: &Path,
    size: u32,
    flags: SIIGBF,
) -> Result<ThumbnailBitmap> {
    let wide = to_wide_z(path);
    let item: IShellItem =
        unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }
            .with_context(|| format!("SHCreateItemFromParsingName failed for {}", path.display()))?;
    let factory: IShellItemImageFactory = item.cast()?;
    let hbmp = unsafe {
        factory.GetImage(
            SIZE {
                cx: size as i32,
                cy: size as i32,
            },
            flags,
        )
    }?;
    let _bmp_guard = OwnedHbitmap(hbmp);

    let mut bm = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(hbmp.0),
            size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast::<c_void>()),
        )
    };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        anyhow::bail!("GetObjectW returned empty bitmap");
    }

    let width = bm.bmWidth as u32;
    let height = bm.bmHeight as u32;
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32), // Top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let dc = OwnedDc(unsafe { CreateCompatibleDC(HDC::default()) });
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let scanlines = unsafe {
        GetDIBits(
            dc.0,
            hbmp,
            0,
            height,
            Some(pixels.as_mut_ptr().cast::<c_void>()),
            &mut bi,
            DIB_RGB_COLORS,
        )
    };
    if scanlines == 0 {
        anyhow::bail!("GetDIBits failed");
    }

    // Check if alpha channel is completely zero (common for 24-bpp icons wrapped in 32-bpp DIBs).
    let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2); // BGRA -> RGBA
        if !has_alpha {
            px[3] = 255;
        }
    }

    Ok(ThumbnailBitmap {
        width,
        height,
        rgba: pixels,
    })
}

/// Commands dispatched to the single-threaded STA COM Shell worker.
enum ShellComCmd {
    Trash {
        paths: Vec<PathBuf>,
        cancel: CancellationToken,
        on_progress: Arc<dyn Fn(u32, u32) + Send + Sync>,
        reply: oneshot::Sender<Result<()>>,
    },
    CopyOrMove {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        is_move: bool,
        interactive: bool,
        cancel: CancellationToken,
        on_progress: Arc<dyn Fn(u32, u32) + Send + Sync>,
        reply: oneshot::Sender<Result<()>>,
    },
    Rename {
        path: PathBuf,
        new_name: String,
        cancel: CancellationToken,
        reply: oneshot::Sender<Result<()>>,
    },
    Properties {
        path: PathBuf,
        reply: oneshot::Sender<Result<()>>,
    },
}

/// Handle to the dedicated STA COM worker executing `IFileOperation` and Shell dialogs.
pub struct ShellComWorker {
    tx: Sender<ShellComCmd>,
}

impl Default for ShellComWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellComWorker {
    #[must_use]
    pub fn new() -> Self {
        let (tx, rx) = flume::unbounded::<ShellComCmd>();
        let _ = thread::Builder::new()
            .name("wynx-shell-com-sta".into())
            .spawn(move || shell_sta_loop(rx));
        Self { tx }
    }

    pub async fn trash(
        &self,
        paths: Vec<PathBuf>,
        cancel: CancellationToken,
        on_progress: Arc<dyn Fn(u32, u32) + Send + Sync>,
    ) -> Result<()> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ShellComCmd::Trash {
                paths,
                cancel,
                on_progress,
                reply: reply_tx,
            })
            .context("Shell STA worker closed")?;
        reply_rx.await.context("Shell STA worker dropped reply")?
    }

    pub async fn copy_or_move(
        &self,
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        is_move: bool,
        interactive: bool,
        cancel: CancellationToken,
        on_progress: Arc<dyn Fn(u32, u32) + Send + Sync>,
    ) -> Result<()> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ShellComCmd::CopyOrMove {
                sources,
                dest_dir,
                is_move,
                interactive,
                cancel,
                on_progress,
                reply: reply_tx,
            })
            .context("Shell STA worker closed")?;
        reply_rx.await.context("Shell STA worker dropped reply")?
    }

    pub async fn rename(
        &self,
        path: PathBuf,
        new_name: String,
        cancel: CancellationToken,
    ) -> Result<()> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ShellComCmd::Rename {
                path,
                new_name,
                cancel,
                reply: reply_tx,
            })
            .context("Shell STA worker closed")?;
        reply_rx.await.context("Shell STA worker dropped reply")?
    }

    pub async fn open_properties(&self, path: PathBuf) -> Result<()> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ShellComCmd::Properties {
                path,
                reply: reply_tx,
            })
            .context("Shell STA worker closed")?;
        reply_rx.await.context("Shell STA worker dropped reply")?
    }
}

fn shell_sta_loop(rx: Receiver<ShellComCmd>) {
    let co_init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let need_uninit = co_init.is_ok();

    while let Ok(cmd) = rx.recv() {
        match cmd {
            ShellComCmd::Trash {
                paths,
                cancel,
                on_progress,
                reply,
            } => {
                let _ = reply.send(exec_trash(&paths, cancel, on_progress));
            }
            ShellComCmd::CopyOrMove {
                sources,
                dest_dir,
                is_move,
                interactive,
                cancel,
                on_progress,
                reply,
            } => {
                let _ = reply.send(exec_copy_or_move(
                    &sources,
                    &dest_dir,
                    is_move,
                    interactive,
                    cancel,
                    on_progress,
                ));
            }
            ShellComCmd::Rename {
                path,
                new_name,
                cancel,
                reply,
            } => {
                let _ = reply.send(exec_rename(&path, &new_name, cancel));
            }
            ShellComCmd::Properties { path, reply } => {
                let _ = reply.send(exec_properties(&path));
            }
        }
    }

    if need_uninit {
        unsafe { CoUninitialize() };
    }
}

#[implement(IFileOperationProgressSink)]
struct ComProgressSink {
    cancel: CancellationToken,
    on_progress: Arc<dyn Fn(u32, u32) + Send + Sync>,
}

impl ComProgressSink {
    fn check_cancel(&self) -> windows::core::Result<()> {
        if self.cancel.is_cancelled() {
            Err(windows::core::Error::from(E_ABORT))
        } else {
            Ok(())
        }
    }
}

impl IFileOperationProgressSink_Impl for ComProgressSink_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        self.check_cancel()
    }

    fn FinishOperations(&self, _hrresult: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreRenameItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psznewname: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.check_cancel()
    }

    fn PostRenameItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psznewname: &PCWSTR,
        _hrrename: HRESULT,
        _psinewlycreated: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreMoveItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.check_cancel()
    }

    fn PostMoveItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
        _hrmove: HRESULT,
        _psinewlycreated: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreCopyItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.check_cancel()
    }

    fn PostCopyItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
        _hrcopy: HRESULT,
        _psinewlycreated: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreDeleteItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        self.check_cancel()
    }

    fn PostDeleteItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _hrdelete: HRESULT,
        _psinewlycreated: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreNewItem(
        &self,
        _dwflags: u32,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.check_cancel()
    }

    fn PostNewItem(
        &self,
        _dwflags: u32,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
        _psztemplatename: &PCWSTR,
        _dwfileattributes: u32,
        _hrnew: HRESULT,
        _psinewitem: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn UpdateProgress(&self, iworktotal: u32, iworksofar: u32) -> windows::core::Result<()> {
        (self.on_progress)(iworksofar, iworktotal);
        self.check_cancel()
    }

    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

fn create_shell_item(path: &Path) -> Result<IShellItem> {
    let wide = to_wide_z(path);
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }
        .with_context(|| format!("SHCreateItemFromParsingName failed for {}", path.display()))
}

fn exec_trash(
    paths: &[PathBuf],
    cancel: CancellationToken,
    on_progress: Arc<dyn Fn(u32, u32) + Send + Sync>,
) -> Result<()> {
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }?;
    let sink: IFileOperationProgressSink = ComProgressSink {
        cancel,
        on_progress,
    }
    .into();

    unsafe {
        let cookie = op.Advise(&sink)?;
        op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT)?;
        for path in paths {
            let item = create_shell_item(path)?;
            op.DeleteItem(&item, None)?;
        }
        let res = op.PerformOperations();
        let _ = op.Unadvise(cookie);
        res?;
    }
    Ok(())
}

fn exec_copy_or_move(
    sources: &[PathBuf],
    dest_dir: &Path,
    is_move: bool,
    interactive: bool,
    cancel: CancellationToken,
    on_progress: Arc<dyn Fn(u32, u32) + Send + Sync>,
) -> Result<()> {
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }?;
    let sink: IFileOperationProgressSink = ComProgressSink {
        cancel,
        on_progress,
    }
    .into();
    let dest_item = create_shell_item(dest_dir)?;

    unsafe {
        let cookie = op.Advise(&sink)?;
        let flags = if interactive {
            FOF_ALLOWUNDO
        } else {
            FOF_ALLOWUNDO | FOF_RENAMEONCOLLISION | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT
        };
        op.SetOperationFlags(flags)?;
        for src in sources {
            let item = create_shell_item(src)?;
            if is_move {
                op.MoveItem(&item, &dest_item, PCWSTR::null(), None)?;
            } else {
                op.CopyItem(&item, &dest_item, PCWSTR::null(), None)?;
            }
        }
        let res = op.PerformOperations();
        let _ = op.Unadvise(cookie);
        res?;
    }
    Ok(())
}

fn exec_rename(path: &Path, new_name: &str, cancel: CancellationToken) -> Result<()> {
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }?;
    let sink: IFileOperationProgressSink = ComProgressSink {
        cancel,
        on_progress: Arc::new(|_, _| {}),
    }
    .into();
    let item = create_shell_item(path)?;
    let mut name_w: Vec<u16> = new_name.encode_utf16().collect();
    name_w.push(0);

    unsafe {
        let cookie = op.Advise(&sink)?;
        op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOERRORUI | FOF_SILENT)?;
        op.RenameItem(&item, PCWSTR(name_w.as_ptr()), None)?;
        let res = op.PerformOperations();
        let _ = op.Unadvise(cookie);
        res?;
    }
    Ok(())
}

fn exec_properties(path: &Path) -> Result<()> {
    let verb_w: Vec<u16> = "properties".encode_utf16().chain(std::iter::once(0)).collect();
    let file_w = to_wide_z(path);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        hwnd: HWND::default(),
        lpVerb: PCWSTR(verb_w.as_ptr()),
        lpFile: PCWSTR(file_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        hInstApp: HINSTANCE::default(),
        ..Default::default()
    };

    if let Err(err) = unsafe { ShellExecuteExW(&mut info) } {
        warn!(path = %path.display(), error = %err, "ShellExecuteExW properties failed");
        return Err(err.into());
    }
    Ok(())
}

fn to_wide_z(path: &Path) -> Vec<u16> {
    let mut w: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
    w.push(0);
    w
}

fn str_to_wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Decodes a custom wallpaper/image file (PNG/JPG/WEBP/BMP) into RGBA8 pixels using Windows Shell imaging.
pub fn decode_image_rgba(path: &Path, max_dim: u32) -> Result<ThumbnailBitmap> {
    let need_uninit = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let res = extract_shell_thumbnail_with_flags(
        path,
        max_dim.clamp(256, 3840),
        SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK,
    );
    if need_uninit {
        unsafe { CoUninitialize() };
    }
    res
}

/// Opens a native Windows File Open dialog filtered to wallpaper image formats.
pub fn pick_background_image_dialog(owner_hwnd: Option<isize>) -> Option<PathBuf> {
    open_shell_dialog(
        owner_hwnd,
        "Choose Background Image",
        false,
        Some(("Images (*.png, *.jpg, *.webp, *.bmp)", "*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif")),
    )
}

/// Opens a native Windows folder picker dialog (used for extracting archives to custom folders).
pub fn pick_folder_dialog(owner_hwnd: Option<isize>, title: &str) -> Option<PathBuf> {
    open_shell_dialog(owner_hwnd, title, true, None)
}

fn open_shell_dialog(
    owner_hwnd: Option<isize>,
    title: &str,
    pick_folders: bool,
    filter: Option<(&str, &str)>,
) -> Option<PathBuf> {
    let need_uninit = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let result = (|| -> Result<Option<PathBuf>> {
        let dialog: IFileOpenDialog = unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL) }?;
        let title_w = str_to_wide_z(title);
        unsafe {
            let mut opts = dialog.GetOptions()? | FOS_FILEMUSTEXIST;
            if pick_folders {
                opts |= FOS_PICKFOLDERS;
            }
            dialog.SetOptions(opts)?;
            if let Some((fname, fspec)) = filter {
                let filter_name = str_to_wide_z(fname);
                let filter_spec = str_to_wide_z(fspec);
                let filters = [COMDLG_FILTERSPEC {
                    pszName: PCWSTR(filter_name.as_ptr()),
                    pszSpec: PCWSTR(filter_spec.as_ptr()),
                }];
                dialog.SetFileTypes(&filters)?;
            }
            dialog.SetTitle(PCWSTR(title_w.as_ptr()))?;
            let hwnd = owner_hwnd.map_or(HWND::default(), |h| HWND(h as *mut c_void));
            if dialog.Show(hwnd).is_err() {
                return Ok(None);
            }
            let item = dialog.GetResult()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let chosen = pwstr.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(pwstr.0.cast()));
            Ok(chosen)
        }
    })();
    if need_uninit {
        unsafe { CoUninitialize() };
    }
    result.ok().flatten()
}
