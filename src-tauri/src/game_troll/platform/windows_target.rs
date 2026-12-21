use super::{
    Target, any_full_screen, chromium_class, executable_path, forbidden_class, forbidden_name,
    forbidden_product, java_executable,
};
use std::{
    ffi::{OsStr, OsString, c_void},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    sync::OnceLock,
};
use windows::{
    Win32::{
        Foundation::{FILETIME, HANDLE, HWND, POINT, RECT},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::ClientToScreen,
        },
        System::Threading::{
            GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
            TerminateProcess,
        },
        UI::WindowsAndMessaging::{
            GA_ROOT, GetAncestor, GetClassNameW, GetClientRect, GetForegroundWindow,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        },
    },
    core::PWSTR,
};

// Only the two documented query-only token calls are needed from advapi32.
#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: *mut c_void, access: u32, token: *mut *mut c_void) -> i32;
    fn GetTokenInformation(
        token: *mut c_void,
        class: u32,
        info: *mut c_void,
        size: u32,
        written: *mut u32,
    ) -> i32;
}
#[link(name = "version")]
unsafe extern "system" {
    fn GetFileVersionInfoSizeW(path: *const u16, unused: *mut u32) -> u32;
    fn GetFileVersionInfoW(path: *const u16, unused: u32, size: u32, buffer: *mut c_void) -> i32;
    fn VerQueryValueW(
        block: *const c_void,
        path: *const u16,
        result: *mut *mut c_void,
        length: *mut u32,
    ) -> i32;
}

fn ordinary_token(elevated: Option<u32>, ui_access: Option<u32>) -> bool {
    elevated == Some(0) && ui_access == Some(0)
}

fn ordinary_integrity(process: HANDLE) -> Option<u32> {
    const TOKEN_QUERY: u32 = 0x8;
    const TOKEN_ELEVATION_CLASS: u32 = 20;
    const TOKEN_INTEGRITY_LEVEL_CLASS: u32 = 25;
    const TOKEN_UI_ACCESS_CLASS: u32 = 26;
    let mut raw = std::ptr::null_mut();
    // OpenProcessToken initializes the handle only on success. OwnedHandle closes it.
    if unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut raw) } == 0 || raw.is_null() {
        return None;
    }
    let token = unsafe { OwnedHandle::from_raw_handle(raw) };
    let flag = |class| {
        let mut value = 0u32;
        let mut written = 0;
        let ok = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                class,
                (&mut value as *mut u32).cast(),
                4,
                &mut written,
            )
        };
        (ok != 0 && written == 4).then_some(value)
    };
    if !ordinary_token(flag(TOKEN_ELEVATION_CLASS), flag(TOKEN_UI_ACCESS_CLASS)) {
        return None;
    }
    // TOKEN_MANDATORY_LABEL starts with a pointer to a SID inside this same buffer.
    let mut label = [0usize; 32];
    let mut written = 0;
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TOKEN_INTEGRITY_LEVEL_CLASS,
            label.as_mut_ptr().cast(),
            std::mem::size_of_val(&label) as u32,
            &mut written,
        )
    } == 0
    {
        return None;
    }
    let size = usize::try_from(written)
        .ok()?
        .min(std::mem::size_of_val(&label));
    if size < std::mem::size_of::<usize>() + 12 {
        return None;
    }
    let offset = label[0].checked_sub(label.as_ptr() as usize)?;
    if offset.checked_add(12)? > size {
        return None;
    }
    let sid = unsafe { std::slice::from_raw_parts(label.as_ptr().cast::<u8>().add(offset), 12) };
    integrity_rid(sid).filter(|level| *level <= 0x2000)
}

fn integrity_rid(sid: &[u8]) -> Option<u32> {
    // All standard integrity levels have the form S-1-16-RID.
    if sid.get(..8)? != [1, 1, 0, 0, 0, 0, 0, 16] {
        return None;
    }
    Some(u32::from_le_bytes(sid.get(8..12)?.try_into().ok()?))
}

pub(super) fn system_image(path: &Path) -> bool {
    static WINDOWS_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    let root = WINDOWS_DIR.get_or_init(|| {
        std::env::var_os("SystemRoot").and_then(|root| std::fs::canonicalize(root).ok())
    });
    root.as_ref().is_none_or(|root| {
        let root = root.as_os_str().to_string_lossy().to_lowercase();
        path.ancestors()
            .any(|parent| parent.as_os_str().to_string_lossy().to_lowercase() == root)
    })
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

// Pointers returned by VerQueryValueW must refer to the bounded, caller-owned version buffer.
fn version_words<'a>(data: &'a [u32], query: &str, string: bool) -> Result<Option<&'a [u16]>, ()> {
    let path = wide(OsStr::new(query));
    let mut ptr = std::ptr::null_mut();
    let mut len = 0u32;
    if unsafe { VerQueryValueW(data.as_ptr().cast(), path.as_ptr(), &mut ptr, &mut len) } == 0 {
        return Ok(None);
    }
    let bytes = if string {
        (len as usize).checked_mul(2).ok_or(())?
    } else {
        len as usize
    };
    let address = ptr as usize;
    let base = data.as_ptr() as usize;
    if ptr.is_null()
        || !address.is_multiple_of(2)
        || !bytes.is_multiple_of(2)
        || address < base
        || address
            .checked_add(bytes)
            .is_none_or(|end| end > base + std::mem::size_of_val(data))
    {
        return Err(());
    }
    Ok(Some(unsafe {
        std::slice::from_raw_parts(ptr.cast::<u16>(), bytes / 2)
    }))
}

pub(super) fn product_allowed(path: &Path) -> bool {
    is_executable_image(path) && product_info_allowed(path).unwrap_or(false)
}

/// For an unlisted full-screen window only: no product name is needed and Java may host the game,
/// but a file or version resource naming a browser, Discord, OBS or another excluded app is refused.
pub(super) fn loose_product_allowed(path: &Path) -> bool {
    let java = |value: &str| {
        let v = value.trim().to_ascii_lowercase();
        matches!(v.strip_suffix(".exe").unwrap_or(&v), "java" | "javaw")
    };
    let excluded = |value: &str| {
        !java(value) && (value.chars().any(char::is_control) || forbidden_product(value))
    };
    let info_ok = || -> Result<bool, ()> {
        let Some(info) = VersionInfo::read(path)? else {
            return Ok(true);
        };
        let mut blocked = false;
        info.each(
            &[
                "OriginalFilename",
                "InternalName",
                "ProductName",
                "FileDescription",
            ],
            |_, value| blocked |= !value.trim().is_empty() && excluded(value),
        )?;
        Ok(!blocked)
    };
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| java_executable(name) || !forbidden_name(name))
        && !system_image(path)
        && is_executable_image(path)
        && info_ok().unwrap_or(false)
}

fn is_executable_image(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let read = || -> std::io::Result<bool> {
        let mut file = std::fs::File::open(path)?;
        let mut dos = [0u8; 64];
        file.read_exact(&mut dos)?;
        if &dos[..2] != b"MZ" {
            return Ok(false);
        }
        let offset = u64::from(u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]));
        if offset < 64 || offset + 26 > file.metadata()?.len() {
            return Ok(false);
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut header = [0u8; 26];
        file.read_exact(&mut header)?;
        let flags = u16::from_le_bytes([header[22], header[23]]);
        let optional = u16::from_le_bytes([header[20], header[21]]);
        let magic = u16::from_le_bytes([header[24], header[25]]);
        Ok(&header[..4] == b"PE\0\0"
            && flags & 2 != 0
            && flags & 0x2000 == 0
            && optional >= 70
            && matches!(magic, 0x10b | 0x20b))
    };
    read().unwrap_or(false)
}

#[derive(Default)]
struct VersionIdentity {
    named: bool,
    blocked: bool,
}
impl VersionIdentity {
    fn observe(&mut self, field: &str, text: &str) {
        let value = text.trim();
        if value.is_empty() {
            return;
        }
        if value.chars().any(char::is_control) || forbidden_product(value) {
            self.blocked = true;
            return;
        }
        let lower = value.to_ascii_lowercase();
        let name = match field {
            "ProductName" => lower.as_str(),
            "OriginalFilename" if !value.contains(['/', '\\', ':']) => {
                let Some(stem) = lower.strip_suffix(".exe") else {
                    return;
                };
                stem
            }
            _ => return,
        };
        if name.chars().any(char::is_alphanumeric)
            && !matches!(
                name,
                "app"
                    | "application"
                    | "client"
                    | "default"
                    | "executable"
                    | "game"
                    | "main"
                    | "product"
                    | "productname"
                    | "program"
                    | "sample"
                    | "unknown"
                    | "untitled"
            )
        {
            self.named = true;
        }
    }
    fn allowed(&self) -> bool {
        self.named && !self.blocked
    }
}

struct VersionInfo {
    data: Vec<u32>,
    languages: Vec<(u16, u16)>,
}

impl VersionInfo {
    /// `Ok(None)` when the file has no version resource at all.
    fn read(path: &Path) -> Result<Option<Self>, ()> {
        let file = wide(path.as_os_str());
        let size = unsafe { GetFileVersionInfoSizeW(file.as_ptr(), std::ptr::null_mut()) };
        if size == 0 {
            return Ok(None);
        }
        if size > 4 * 1024 * 1024 {
            return Err(());
        }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        if unsafe { GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
            return Err(());
        }
        let fixed = version_words(&data, r"\", false)?.ok_or(())?;
        if fixed.len() < 26 || fixed[..2] != [0x04bd, 0xfeef] {
            return Err(());
        }
        let mut languages = vec![(0x0409u16, 0x04b0u16), (0x0409, 0x04e4), (0, 0x04b0)];
        if let Some(words) = version_words(&data, r"\VarFileInfo\Translation", false)? {
            if !words.len().is_multiple_of(2) || words.len() > 256 {
                return Err(());
            }
            languages.extend(words.as_chunks::<2>().0.iter().map(|w| (w[0], w[1])));
        }
        languages.sort_unstable();
        languages.dedup();
        Ok(Some(Self { data, languages }))
    }

    fn each(&self, fields: &[&str], mut seen: impl FnMut(&str, &str)) -> Result<(), ()> {
        for (language, cp) in &self.languages {
            for field in fields {
                let query = format!(r"\StringFileInfo\{language:04x}{cp:04x}\{field}");
                if let Some(words) = version_words(&self.data, &query, true)? {
                    let end = words.iter().position(|&w| w == 0).unwrap_or(words.len());
                    let value = String::from_utf16(&words[..end]).map_err(|_| ())?;
                    seen(field, &value);
                }
            }
        }
        Ok(())
    }
}

fn product_info_allowed(path: &Path) -> Result<bool, ()> {
    let Some(info) = VersionInfo::read(path)? else {
        return Ok(false);
    };
    let mut identity = VersionIdentity::default();
    info.each(
        &[
            "OriginalFilename",
            "InternalName",
            "ProductName",
            "FileDescription",
        ],
        |field, value| identity.observe(field, value),
    )?;
    Ok(identity.allowed())
}

/// Display name and publisher from the version resource, for the panel's game list only.
pub(crate) fn game_labels(path: &Path) -> (Option<String>, Option<String>) {
    let mut found: [Option<String>; 3] = Default::default();
    if let Ok(Some(info)) = VersionInfo::read(path) {
        let _ = info.each(
            &["ProductName", "FileDescription", "CompanyName"],
            |field, value| {
                let value = value.trim();
                let slot = match field {
                    "ProductName" => 0,
                    "FileDescription" => 1,
                    _ => 2,
                };
                if found[slot].is_none()
                    && !value.is_empty()
                    && !value.chars().any(char::is_control)
                {
                    found[slot] = Some(value.chars().take(80).collect());
                }
            },
        );
    }
    let [product, description, company] = found;
    (product.or(description), company)
}

/// The shell icon as top-down BGRA pixels. The file is read as a resource image, never run.
pub(crate) fn game_icon(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::{
        Graphics::Gdi::{
            BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
            GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
        },
        UI::{
            Shell::SHDefExtractIconW,
            WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO},
        },
    };
    let file = wide(path.as_os_str());
    let mut icon = HICON(std::ptr::null_mut());
    unsafe {
        SHDefExtractIconW(
            windows::core::PCWSTR(file.as_ptr()),
            0,
            0,
            Some(&mut icon),
            None,
            48,
        )
    }
    .ok()
    .ok()?;
    if icon.is_invalid() {
        return None;
    }
    let mut info = ICONINFO::default();
    let read = unsafe { GetIconInfo(icon, &mut info) };
    let _ = unsafe { DestroyIcon(icon) };
    read.ok()?;
    let pixels = |bitmap: HBITMAP| -> Option<(u32, u32, Vec<u8>)> {
        if bitmap.is_invalid() {
            return None;
        }
        let mut shape = BITMAP::default();
        let size = std::mem::size_of::<BITMAP>() as i32;
        if unsafe {
            GetObjectW(
                bitmap.into(),
                size,
                Some((&mut shape as *mut BITMAP).cast()),
            )
        } != size
        {
            return None;
        }
        let (width, height) = (
            u32::try_from(shape.bmWidth).ok()?,
            u32::try_from(shape.bmHeight).ok()?,
        );
        if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
            return None;
        }
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut out = vec![0u8; (width * height * 4) as usize];
        let dc = unsafe { GetDC(None) };
        let lines = unsafe {
            GetDIBits(
                dc,
                bitmap,
                0,
                height,
                Some(out.as_mut_ptr().cast()),
                &mut header,
                DIB_RGB_COLORS,
            )
        };
        unsafe { ReleaseDC(None, dc) };
        (lines == height as i32).then_some((width, height, out))
    };
    let color = pixels(info.hbmColor);
    let mask = pixels(info.hbmMask);
    unsafe {
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
    }
    let (width, height, mut bgra) = color?;
    // Icons without an alpha channel take their transparency from the AND mask.
    if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        let (_, mask_height, mask) = mask.filter(|(w, _, _)| *w == width)?;
        if mask_height < height {
            return None;
        }
        for (pixel, bit) in bgra
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(mask.as_chunks::<4>().0)
        {
            pixel[3] = if bit[0] == 0 { 255 } else { 0 };
        }
    }
    Some((width, height, bgra))
}

pub(super) fn hwnd(target: &Target) -> HWND {
    HWND(target.hwnd as *mut c_void)
}

fn ordinary_pair(relay: Option<u32>, foreground: Option<u32>) -> bool {
    matches!((relay,foreground),(Some(own),Some(other)) if own<=0x2000 && other<=own)
}

struct ForegroundProcess {
    pid: u32,
    thread: u32,
    started: u64,
    process: OwnedHandle,
}

fn foreground_process(window: HWND) -> Option<ForegroundProcess> {
    if window.0.is_null() {
        return None;
    }
    unsafe {
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(window, Some(&mut pid));
        if thread == 0 || pid == 0 {
            return None;
        }
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let process = OwnedHandle::from_raw_handle(raw.0);
        let handle = HANDLE(process.as_raw_handle());
        if !ordinary_pair(
            ordinary_integrity(GetCurrentProcess()),
            ordinary_integrity(handle),
        ) {
            return None;
        }
        let started = process_started(handle)?;
        Some(ForegroundProcess {
            pid,
            thread,
            started,
            process,
        })
    }
}

fn process_started(handle: HANDLE) -> Option<u64> {
    let (mut birth, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe { GetProcessTimes(handle, &mut birth, &mut exit, &mut kernel, &mut user).ok()? };
    let started = (u64::from(birth.dwHighDateTime) << 32) | u64::from(birth.dwLowDateTime);
    (started != 0).then_some(started)
}

fn process_image(handle: HANDLE, allow_java: bool) -> Option<PathBuf> {
    let mut name = vec![0u16; 32768];
    let mut len = name.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(name.as_mut_ptr()),
            &mut len,
        )
        .ok()?
    };
    let name = OsString::from_wide(name.get(..len as usize)?);
    executable_path(Path::new(&name), allow_java)
}

/// Ends the game like Task Manager's End task, so its own quit prompt cannot keep it open.
/// The opened handle must be the same process (start time, image, ordinary integrity) and the
/// game must still be in front right before the call.
// Test builds never end a real process; the executor tests use a fake device.
#[cfg_attr(test, allow(dead_code))]
pub(super) fn end_process(target: &Target, active: &dyn Fn() -> bool) -> bool {
    unsafe {
        let Ok(raw) = OpenProcess(
            PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            target.pid,
        ) else {
            return false;
        };
        let process = OwnedHandle::from_raw_handle(raw.0);
        let handle = HANDLE(process.as_raw_handle());
        target.pid != std::process::id()
            && process_started(handle) == Some(target.started)
            && process_image(handle, false).as_ref() == Some(&target.exe)
            && ordinary_pair(
                ordinary_integrity(GetCurrentProcess()),
                ordinary_integrity(handle),
            )
            && current_window(target)
            && active()
            && TerminateProcess(handle, 1).is_ok()
    }
}

// Capability can be evaluated while the panel is in front. Authorization to target a
// game is a separate, stricter check in foreground().
#[cfg(not(test))]
pub(super) fn ordinary_input_foreground() -> Option<(isize, u32, u32, u64)> {
    unsafe {
        let window = GetForegroundWindow();
        let process = foreground_process(window)?;
        let mut pid = 0;
        if GetForegroundWindow() != window
            || GetWindowThreadProcessId(window, Some(&mut pid)) != process.thread
            || pid != process.pid
        {
            return None;
        }
        Some((
            window.0 as isize,
            process.pid,
            process.thread,
            process.started,
        ))
    }
}

pub(super) fn foreground() -> Option<Target> {
    // Query-only handle. No memory read, focus change, input hook or injection.
    unsafe {
        let w = GetForegroundWindow();
        if w.0.is_null()
            || GetAncestor(w, GA_ROOT) != w
            || !IsWindowVisible(w).as_bool()
            || IsIconic(w).as_bool()
        {
            return None;
        }
        let mut cloak = 0u32;
        DwmGetWindowAttribute(w, DWMWA_CLOAKED, (&mut cloak as *mut u32).cast(), 4).ok()?;
        if cloak != 0 {
            return None;
        }
        let class = window_class(w)?;
        let any = any_full_screen();
        let relaxed = any && chromium_class(&class);
        if forbidden_class(&class) && !relaxed {
            return None;
        }
        let process = foreground_process(w)?;
        let pid = process.pid;
        let started = process.started;
        if pid == std::process::id() {
            return None;
        }
        let exe = process_image(HANDLE(process.process.as_raw_handle()), any)?;
        let java = java_executable(exe.file_name()?.to_str()?);
        let mut last_pid = 0;
        if GetForegroundWindow() != w
            || GetWindowThreadProcessId(w, Some(&mut last_pid)) != process.thread
            || last_pid != pid
        {
            return None;
        }
        let target = Target {
            full_screen_only: false,
            hwnd: w.0 as isize,
            pid,
            started,
            exe,
        };
        // Neither exception applies to a windowed app.
        (!(relaxed || java) || fills_monitor(&target)).then_some(target)
    }
}

pub(super) fn current_window(target: &Target) -> bool {
    (!target.full_screen_only || fills_monitor(target)) && window_in_front(target)
}

pub(super) fn window_in_front(target: &Target) -> bool {
    let mut pid = 0;
    unsafe {
        GetForegroundWindow() == hwnd(target)
            && GetWindowThreadProcessId(hwnd(target), Some(&mut pid)) != 0
            && pid == target.pid
    }
}

// A top-level game HWND is insufficient: Windows delivers keys to its focused child and
// may route mouse input through capture. Read the foreground input queue without joining it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct InputRoute {
    focus: isize,
    pub(super) focus_thread: u32,
    capture: isize,
    capture_thread: u32,
}

fn gui_handles(
    root: isize,
    info: &windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO,
) -> Option<(isize, isize)> {
    use windows::Win32::UI::WindowsAndMessaging::GUI_CARETBLINKING;
    if root == 0
        || info.hwndActive.0 as isize != root
        || info.hwndFocus.0.is_null()
        || !info.hwndMenuOwner.0.is_null()
        || !info.hwndMoveSize.0.is_null()
        || info.flags.0 & !GUI_CARETBLINKING.0 != 0
    {
        return None;
    }
    Some((info.hwndFocus.0 as isize, info.hwndCapture.0 as isize))
}

fn route_from(
    root: isize,
    thread: u32,
    mut queue: impl FnMut(u32) -> Option<windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO>,
    mut game_thread: impl FnMut(isize) -> Option<u32>,
) -> Option<InputRoute> {
    let (focus, capture) = gui_handles(root, &queue(thread)?)?;
    let focus_thread = game_thread(focus)?;
    if focus_thread != thread && gui_handles(root, &queue(focus_thread)?) != Some((focus, capture))
    {
        return None;
    }
    Some(InputRoute {
        focus,
        focus_thread,
        capture,
        capture_thread: if capture == 0 {
            0
        } else {
            game_thread(capture)?
        },
    })
}

struct WindowNode {
    parent: isize,
    pid: u32,
    thread: u32,
    allowed_class: bool,
}

fn child_thread(
    root: isize,
    pid: u32,
    child: isize,
    mut node: impl FnMut(isize) -> Option<WindowNode>,
) -> Option<u32> {
    let mut id = child;
    let mut child_thread = None;
    for _ in 0..32 {
        if id == 0 || root == 0 || pid == 0 {
            return None;
        }
        let info = node(id)?;
        if info.pid != pid || info.thread == 0 || !info.allowed_class {
            return None;
        }
        child_thread.get_or_insert(info.thread);
        if id == root {
            return child_thread;
        }
        id = info.parent;
    }
    None
}

#[cfg(not(test))]
fn game_child_thread(root: isize, pid: u32, child: isize) -> Option<u32> {
    use windows::Win32::UI::WindowsAndMessaging::GA_PARENT;
    child_thread(root, pid, child, |id| unsafe {
        let w = HWND(id as *mut c_void);
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(w, Some(&mut pid));
        let class = window_class(w)?;
        Some(WindowNode {
            parent: if id == root {
                0
            } else {
                GetAncestor(w, GA_PARENT).0 as isize
            },
            pid,
            thread,
            allowed_class: !forbidden_class(&class)
                || (any_full_screen() && chromium_class(&class)),
        })
    })
}

fn window_class(window: HWND) -> Option<String> {
    let mut class = [0u16; 256];
    let length = usize::try_from(unsafe { GetClassNameW(window, &mut class) }).ok()?;
    if length == 0 || length >= class.len() - 1 {
        return None;
    }
    String::from_utf16(&class[..length]).ok()
}

#[cfg(not(test))]
fn gui_info(thread: u32) -> Option<windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO> {
    use windows::Win32::UI::WindowsAndMessaging::{GUITHREADINFO, GetGUIThreadInfo};
    if thread == 0 {
        return None;
    }
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(thread, &mut info) }.ok()?;
    Some(info)
}

#[cfg(not(test))]
pub(super) fn input_route(root: isize, pid: u32, thread: u32) -> Option<InputRoute> {
    route_from(root, thread, gui_info, |child| {
        game_child_thread(root, pid, child)
    })
}

#[cfg(not(test))]
impl InputRoute {
    pub(super) fn current(self, root: isize, pid: u32, thread: u32) -> bool {
        let handles_match = |thread| {
            gui_info(thread).and_then(|info| gui_handles(root, &info))
                == Some((self.focus, self.capture))
        };
        let still_child = |window, thread| unsafe {
            let window = HWND(window as *mut c_void);
            let mut owner = 0;
            GetWindowThreadProcessId(window, Some(&mut owner)) == thread
                && owner == pid
                && GetAncestor(window, GA_ROOT).0 as isize == root
        };
        handles_match(thread)
            && (self.focus_thread == thread || handles_match(self.focus_thread))
            && still_child(self.focus, self.focus_thread)
            && (self.capture == 0 || still_child(self.capture, self.capture_thread))
    }
}

pub(super) fn bounds(target: &Target) -> Option<(i32, i32, u32, u32)> {
    unsafe {
        let w = hwnd(target);
        let mut pid = 0;
        if GetForegroundWindow() != w
            || GetWindowThreadProcessId(w, Some(&mut pid)) == 0
            || pid != target.pid
        {
            return None;
        }
        let mut rect = RECT::default();
        GetClientRect(w, &mut rect).ok()?;
        let mut position = POINT {
            x: rect.left,
            y: rect.top,
        };
        if !ClientToScreen(w, &mut position).as_bool() {
            return None;
        }
        let width = u32::try_from(rect.right.checked_sub(rect.left)?).ok()?;
        let height = u32::try_from(rect.bottom.checked_sub(rect.top)?).ok()?;
        (width > 0 && height > 0).then_some((position.x, position.y, width, height))
    }
}

/// The game's client area covers its whole monitor (exclusive or borderless full screen).
pub(super) fn fills_monitor(target: &Target) -> bool {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow,
    };
    let Some((x, y, w, h)) = bounds(target) else {
        return false;
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let monitor = unsafe { MonitorFromWindow(hwnd(target), MONITOR_DEFAULTTONULL) };
    if monitor.is_invalid() || !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return false;
    }
    covers_monitor((x, y, w, h), info.rcMonitor)
}

fn covers_monitor((x, y, w, h): (i32, i32, u32, u32), m: RECT) -> bool {
    // Allow one physical pixel of rounding per edge, including on negative-origin monitors.
    x.abs_diff(m.left) <= 1
        && y.abs_diff(m.top) <= 1
        && (i64::from(x) + i64::from(w)).abs_diff(i64::from(m.right)) <= 1
        && (i64::from(y) + i64::from(h)).abs_diff(i64::from(m.bottom)) <= 1
}

fn visual_state(
    state: windows::Win32::UI::Shell::QUERY_USER_NOTIFICATION_STATE,
) -> Result<(), &'static str> {
    use windows::Win32::UI::Shell::{QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
    match state {
        QUNS_RUNNING_D3D_FULL_SCREEN => Err("trollExclusiveFullscreen"),
        QUNS_PRESENTATION_MODE => Err("trollUnavailable"),
        _ => Ok(()),
    }
}

pub(super) fn visual_possible(target: &Target) -> Result<(), &'static str> {
    use windows::Win32::UI::Shell::SHQueryUserNotificationState;
    bounds(target).ok_or("trollForeground")?;
    visual_state(unsafe { SHQueryUserNotificationState() }.map_err(|_| "trollUnavailable")?)
}

fn place_owned(popup: HWND, target: &Target) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GetWindow, GetWindowRect, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
        SetWindowPos,
    };
    let Some((x, y, w, h)) = bounds(target) else {
        return false;
    };
    if unsafe { GetWindow(popup, GW_OWNER) }.ok() != Some(hwnd(target)) {
        return false;
    }
    let (Ok(w), Ok(h)) = (i32::try_from(w), i32::try_from(h)) else {
        return false;
    };
    let mut current = RECT::default();
    if unsafe { GetWindowRect(popup, &mut current) }.is_err() {
        return false;
    }
    if (
        current.left,
        current.top,
        current.right - current.left,
        current.bottom - current.top,
    ) == (x, y, w, h)
    {
        return true;
    }
    unsafe {
        SetWindowPos(
            popup,
            None,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        )
    }
    .is_ok()
}

pub(super) fn show_owned(popup: HWND, target: &Target) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SW_SHOWNOACTIVATE, SetWindowLongPtrW, ShowWindow,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };
    if !place_owned(popup, target) {
        return false;
    }
    unsafe {
        // Only Relay's popup is changed. Its owner is never activated, resized, or subclassed.
        let required = (WS_EX_NOACTIVATE
            | WS_EX_TRANSPARENT
            | WS_EX_TOOLWINDOW
            | windows::Win32::UI::WindowsAndMessaging::WS_EX_LAYERED)
            .0 as isize;
        let old = GetWindowLongPtrW(popup, GWL_EXSTYLE);
        if old & windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST.0 as isize != 0 {
            return false;
        }
        SetWindowLongPtrW(popup, GWL_EXSTYLE, old | required);
        if GetWindowLongPtrW(popup, GWL_EXSTYLE) & required != required
            || GetForegroundWindow() != hwnd(target)
        {
            return false;
        }
        let _ = ShowWindow(popup, SW_SHOWNOACTIVATE);
    }
    track_owned(popup, target)
}

pub(super) fn track_owned(popup: HWND, target: &Target) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT,
    };
    unsafe {
        let mut cloak = 0u32;
        let style = GetWindowLongPtrW(popup, GWL_EXSTYLE);
        let required = (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE).0 as isize;
        style & required == required
            && style & WS_EX_TOPMOST.0 as isize == 0
            && visual_possible(target).is_ok()
            && IsWindowVisible(popup).as_bool()
            && !IsIconic(popup).as_bool()
            && DwmGetWindowAttribute(popup, DWMWA_CLOAKED, (&mut cloak as *mut u32).cast(), 4)
                .is_ok()
            && cloak == 0
            && place_owned(popup, target)
    }
}

const TIMER_NAMESPACE: usize = 0x524c0000;
pub(super) fn timer_tag(id: u64) -> Option<usize> {
    usize::try_from(id)
        .ok()
        .filter(|&n| n > 0)?
        .checked_add(TIMER_NAMESPACE)
}

fn hide_delay(now: tokio::time::Instant, deadline: tokio::time::Instant) -> Option<u32> {
    let remaining = deadline.checked_duration_since(now)?;
    // No effect lasts more than 30 seconds.
    if remaining.is_zero() || remaining > std::time::Duration::from_secs(30) {
        return None;
    }
    Some(remaining.as_nanos().div_ceil(1_000_000) as u32)
}

// SetTimer uses relative whole milliseconds. Count from the actual reveal deadline.
pub(super) fn arm_hard_hide(
    popup: HWND,
    target: &Target,
    id: u64,
    deadline: tokio::time::Instant,
) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow, SetPropW, SetTimer};
    let Some(tag) = timer_tag(id) else {
        return false;
    };
    if tag == 0
        || !own_ui_thread(popup)
        || unsafe { GetWindow(popup, GW_OWNER) }.ok() != Some(hwnd(target))
    {
        return false;
    }
    unsafe {
        if SetPropW(
            popup,
            windows::core::w!("Relay.GameEffect.Generation"),
            Some(HANDLE(tag as *mut c_void)),
        )
        .is_err()
        {
            return false;
        }
        let Some(delay) = hide_delay(tokio::time::Instant::now(), deadline) else {
            return false;
        };
        SetTimer(Some(popup), tag, delay, Some(hard_hide)) != 0
    }
}
fn own_ui_thread(popup: HWND) -> bool {
    use windows::Win32::System::Threading::GetCurrentThreadId;
    let mut pid = 0;
    (unsafe { GetWindowThreadProcessId(popup, Some(&mut pid)) == GetCurrentThreadId() })
        && pid == std::process::id()
}
unsafe extern "system" fn hard_hide(popup: HWND, _msg: u32, id: usize, _at: u32) {
    if let Some(generation) = id.checked_sub(TIMER_NAMESPACE) {
        hide_popup(popup, generation as u64);
    }
}

pub(super) fn hide_popup(popup: HWND, id: u64) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetPropW, KillTimer, RemovePropW, SW_HIDE, ShowWindow,
    };
    let Some(tag) = timer_tag(id) else {
        return;
    };
    // Destruction and handle reuse are serialized on this same UI thread. The private
    // property identifies the exact generation, even for an old timer message.
    if tag == 0 || !own_ui_thread(popup) {
        return;
    }
    unsafe {
        let key = windows::core::w!("Relay.GameEffect.Generation");
        if GetPropW(popup, key).0 as usize != tag {
            return;
        }
        super::visual::record_countdown_hide(popup, id);
        let _ = KillTimer(Some(popup), tag);
        let _ = ShowWindow(popup, SW_HIDE);
        let _ = RemovePropW(popup, key);
    }
}

/// Every refused mouse check reports "trollForeground": the log says which one refused.
#[cfg(not(test))]
pub(super) fn noted(ok: bool, reason: impl std::fmt::Display) -> bool {
    if !ok {
        crate::app_log::info(format_args!("Game Troll mouse check refused: {reason}"));
    }
    ok
}

#[cfg(not(test))]
fn cursor() -> Option<(i32, i32)> {
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MotionProfile {
    Bounded(i32),
    Clip((i32, i32, i32, i32)),
    /// The cursor is clipped inside the game's window, as GTA V does while playing: Windows
    /// stops it at the clip edge, so a move may run past the edge while the camera turns.
    Confined((i32, i32, i32, i32)),
}

/// A non-empty clip rectangle that lies inside the game's window.
fn confined(game: (i32, i32, u32, u32), clip: (i32, i32, i32, i32)) -> bool {
    let (x, y, w, h) = game;
    let (left, top, right, bottom) = clip;
    left < right
        && top < bottom
        && left >= x
        && top >= y
        && i64::from(right) <= i64::from(x) + i64::from(w)
        && i64::from(bottom) <= i64::from(y) + i64::from(h)
}

#[cfg(not(test))]
fn motion_profile(game: (i32, i32, u32, u32)) -> Option<MotionProfile> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClipCursor, SPI_GETMOUSE, SPI_GETMOUSESPEED, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        SystemParametersInfoW,
    };
    let mut speed = 0u32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETMOUSESPEED,
            0,
            Some((&mut speed as *mut u32).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    let mut clip = RECT::default();
    unsafe { GetClipCursor(&mut clip) }.ok()?;
    let clip = (clip.left, clip.top, clip.right, clip.bottom);
    if confined(game, clip) {
        return Some(MotionProfile::Confined(clip));
    }
    if (11..=20).contains(&speed) {
        return Some(MotionProfile::Clip(clip));
    }
    let mut thresholds = [0i32; 3];
    unsafe {
        SystemParametersInfoW(
            SPI_GETMOUSE,
            0,
            Some(thresholds.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    upper_gain(speed, thresholds).map(MotionProfile::Bounded)
}

fn upper_gain(speed: u32, thresholds: [i32; 3]) -> Option<i32> {
    // MOUSEINPUT documents up to 4x from the two acceleration thresholds. Faster-than-
    // neutral slider gains use the current OS confinement rectangle instead of an assumed multiplier.
    if !(1..=10).contains(&speed)
        || thresholds[0] < 0
        || thresholds[1] < 0
        || !(0..=2).contains(&thresholds[2])
    {
        return None;
    }
    Some(if thresholds[2] == 0 { 1 } else { 4 })
}

#[cfg(not(test))]
fn window_at(target: &Target, point: (i32, i32)) -> Option<(isize, u32)> {
    use windows::Win32::UI::WindowsAndMessaging::WindowFromPoint;
    unsafe {
        let w = WindowFromPoint(POINT {
            x: point.0,
            y: point.1,
        });
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(w, Some(&mut pid));
        (thread != 0 && pid == target.pid && GetAncestor(w, GA_ROOT) == hwnd(target))
            .then_some((w.0 as isize, thread))
    }
}

#[cfg(not(test))]
#[derive(Clone, Copy)]
pub(super) struct PointerProof {
    start: (i32, i32),
    origins: Origins,
    rect: (i32, i32, u32, u32),
    hover: (isize, u32),
    profile: Option<MotionProfile>,
}

#[cfg(not(test))]
impl PointerProof {
    fn over(self, target: &Target) -> Result<(), String> {
        let now = cursor().ok_or("the cursor position is unavailable")?;
        if !self.origins.contains(now) {
            return Err(format!(
                "the cursor moved from {:?} to {now:?} between the check and the input",
                self.start
            ));
        }
        if window_at(target, now) != Some(self.hover) {
            return Err("another window came under the cursor".into());
        }
        Ok(())
    }

    fn unchanged(self, target: &Target) -> Result<(), String> {
        if bounds(target) != Some(self.rect)
            || self
                .profile
                .is_some_and(|profile| motion_profile(self.rect) != Some(profile))
        {
            return Err("the game area, mouse speed or cursor clip changed".into());
        }
        if game_child_thread(target.hwnd, target.pid, self.hover.0) != Some(self.hover.1) {
            return Err("the game window under the cursor changed".into());
        }
        self.over(target)
    }

    pub(super) fn current(self, target: &Target) -> bool {
        self.unchanged(target)
            .map_or_else(|reason| self.refuse(reason), |()| true)
    }

    pub(super) fn still_over(self, target: &Target) -> bool {
        self.over(target)
            .map_or_else(|reason| self.refuse(reason), |()| true)
    }

    pub(super) fn moved(self) -> bool {
        self.origins.moved(cursor())
    }

    /// Logs a refusal, except a moved cursor: the input is then checked again from there.
    fn refuse(self, reason: String) -> bool {
        if !self.moved() {
            noted(false, reason);
        }
        false
    }
}

/// A free cursor, as in Minecraft, moves with the player and the game recentres it once a frame,
/// so a pointer check can fail for a moment. Every check runs again from where the cursor is now
/// until one passes or this time runs out.
pub(super) const RECHECK_MS: u64 = 50;

/// Runs `attempt` until it passes, waiting `pause` between tries, and gives up with the last
/// refusal once `limit` has passed.
pub(super) fn until_passes<T, E>(
    limit: std::time::Duration,
    pause: std::time::Duration,
    mut attempt: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    let deadline = std::time::Instant::now() + limit;
    loop {
        match attempt() {
            Err(_) if std::time::Instant::now() < deadline => std::thread::sleep(pause),
            done => return done,
        }
    }
}

#[cfg(not(test))]
pub(super) fn checked_pointer(
    target: &Target,
    dx: i32,
    dy: i32,
    mut widen: bool,
) -> Option<PointerProof> {
    until_passes(
        std::time::Duration::from_millis(RECHECK_MS),
        std::time::Duration::from_millis(2),
        || pointer_once(target, dx, dy, std::mem::replace(&mut widen, true)),
    )
    .map_err(|reason| noted(false, reason))
    .ok()
}

#[cfg(not(test))]
fn pointer_once(target: &Target, dx: i32, dy: i32, widen: bool) -> Result<PointerProof, String> {
    let rect = bounds(target).ok_or("the game window has no size")?;
    let start = cursor().ok_or("the cursor position is unavailable")?;
    let hover = window_at(target, start)
        .ok_or_else(|| format!("the cursor at {start:?} is not over the game"))?;
    if game_child_thread(target.hwnd, target.pid, hover.0) != Some(hover.1) {
        return Err("the cursor is over another game window".into());
    }
    let profile = if dx == 0 && dy == 0 {
        None
    } else {
        Some(motion_profile(rect).ok_or("the mouse speed or cursor clip is unreadable")?)
    };
    let budget = std::time::Instant::now();
    let mut previous = hover;
    let stop = std::cell::Cell::new(None);
    let mut owns = |x: i32, y: i32| {
        if budget.elapsed() > std::time::Duration::from_millis(100) {
            stop.set(Some("checking the path took over 100 ms"));
            return false;
        }
        let Some(hit) = window_at(target, (x, y)) else {
            stop.set(Some("the path crosses another window"));
            return false;
        };
        if hit != previous {
            if game_child_thread(target.hwnd, target.pid, hit.0) != Some(hit.1) {
                stop.set(Some("the path crosses another game window"));
                return false;
            }
            previous = hit;
        }
        true
    };
    let motion = profile.unwrap_or(MotionProfile::Bounded(1));
    let mut check = |drift| checked_origins(rect, start, (dx, dy), motion, drift, &mut owns);
    // Only retries pay for a wider scan. A blocked neighbour still allows a narrower proof.
    let wide = match motion {
        MotionProfile::Confined(_) if widen => check(CONFINED_DRIFT),
        _ => None,
    };
    let Some(origins) = wide.or_else(|| check(1)).or_else(|| check(0)) else {
        return Err(format!(
            "{} (cursor {start:?}, move {dx},{dy}, {:?}, game {rect:?})",
            stop.get().unwrap_or("the path leaves the game area"),
            motion,
        ));
    };
    let proof = PointerProof {
        start,
        origins,
        rect,
        hover,
        profile,
    };
    proof.unchanged(target)?;
    if !current_window(target) {
        return Err("the game window changed".into());
    }
    Ok(proof)
}

#[cfg(not(test))]
pub(super) fn pointer_allows(target: &Target, dx: i32, dy: i32) -> bool {
    checked_pointer(target, dx, dy, false).is_some()
}

#[derive(Clone, Copy)]
struct Origins {
    x: (i32, i32),
    y: (i32, i32),
}

impl Origins {
    fn moved(self, now: Option<(i32, i32)>) -> bool {
        now.is_none_or(|point| !self.contains(point))
    }

    fn contains(self, (x, y): (i32, i32)) -> bool {
        (self.x.0..=self.x.1).contains(&x) && (self.y.0..=self.y.1).contains(&y)
    }
}

const MAX_POINTER_PIXELS: i64 = 16_384;
// A 16k scan took 24 ms on Windows. Limit speculative neighbours, never the required path.
const NEIGHBOUR_PIXELS: i64 = 1_024;
const CONFINED_DRIFT: i32 = 400;

fn checked_origins(
    rect: (i32, i32, u32, u32),
    start: (i32, i32),
    delta: (i32, i32),
    profile: MotionProfile,
    drift: i32,
    mut owns: impl FnMut(i32, i32) -> bool,
) -> Option<Origins> {
    let raw = match profile {
        // Windows holds the cursor inside the clip, so the requested endpoint may lie past its
        // edge: the reachable stretch up to that edge is checked below.
        MotionProfile::Confined(clip) => {
            if !confined(rect, clip) {
                return None;
            }
            start
        }
        _ => motion_endpoint(rect, start, delta)?,
    };
    if !owns(start.0, start.1) || !owns(raw.0, raw.1) {
        return None;
    }
    let end = match profile {
        MotionProfile::Bounded(gain) => {
            if !(1..=4).contains(&gain) {
                return None;
            }
            motion_endpoint(
                rect,
                start,
                (delta.0.checked_mul(gain)?, delta.1.checked_mul(gain)?),
            )?
        }
        MotionProfile::Clip((left, top, right, bottom))
        | MotionProfile::Confined((left, top, right, bottom)) => {
            // A faster slider has no documented independent gain, and a confined cursor may be
            // pushed past the edge. Either way its possible endpoints stop at the existing clip
            // (or desktop) edge in the direction of travel.
            if !(left..right).contains(&start.0) || !(top..bottom).contains(&start.1) {
                return None;
            }
            let edge = |origin: i32, d: i32, low: i32, high: i32| match d.cmp(&0) {
                std::cmp::Ordering::Less => low,
                std::cmp::Ordering::Greater => high - 1,
                std::cmp::Ordering::Equal => origin,
            };
            let end = (
                edge(start.0, delta.0, left, right),
                edge(start.1, delta.1, top, bottom),
            );
            motion_endpoint(rect, end, (0, 0))?
        }
    };
    // Cover every reachable path from the neighbouring starts, including acceleration.
    let mut origins = Origins {
        x: (start.0.saturating_sub(drift), start.0.saturating_add(drift)),
        y: (start.1.saturating_sub(drift), start.1.saturating_add(drift)),
    };
    let mut left = origins.x.0.min(end.0.saturating_sub(drift));
    let mut top = origins.y.0.min(end.1.saturating_sub(drift));
    let mut right = origins.x.1.max(end.0.saturating_add(drift));
    let mut bottom = origins.y.1.max(end.1.saturating_add(drift));
    match profile {
        MotionProfile::Confined((l, t, r, b)) => {
            left = left.max(l);
            top = top.max(t);
            right = right.min(r - 1);
            bottom = bottom.min(b - 1);
            let width = i64::from(r) - i64::from(l);
            let height = i64::from(b) - i64::from(t);
            if drift > 1 && width.saturating_mul(height) <= NEIGHBOUR_PIXELS {
                (left, top, right, bottom) = (l, t, r - 1, b - 1);
            } else if drift > 0 {
                // On long sweeps check just the current row or column. Moving off
                // it requires a fresh proof from the new cursor position.
                let radius = |span: i64| ((NEIGHBOUR_PIXELS / span - 1) / 2) as i32;
                if delta.1 == 0 {
                    let dy = radius(i64::from(right) - i64::from(left) + 1);
                    top = top.max(start.1.saturating_sub(dy));
                    bottom = bottom.min(start.1.saturating_add(dy));
                } else if delta.0 == 0 {
                    let dx = radius(i64::from(bottom) - i64::from(top) + 1);
                    left = left.max(start.0.saturating_sub(dx));
                    right = right.min(start.0.saturating_add(dx));
                }
            }
            // From anywhere in this band the same motion stops at the same clip edge.
            origins = Origins {
                x: (left, right),
                y: (top, bottom),
            };
        }
        MotionProfile::Bounded(_) => {
            motion_endpoint(rect, (left, top), (0, 0))?;
            motion_endpoint(rect, (right, bottom), (0, 0))?;
        }
        MotionProfile::Clip(_) if drift != 0 => return None,
        MotionProfile::Clip(_) => {}
    }
    let width = i64::from(right) - i64::from(left) + 1;
    let height = i64::from(bottom) - i64::from(top) + 1;
    if width.saturating_mul(height) > MAX_POINTER_PIXELS {
        return None;
    }
    for y in top..=bottom {
        for x in left..=right {
            if !owns(x, y) {
                return None;
            }
        }
    }
    Some(origins)
}

fn motion_endpoint(
    rect: (i32, i32, u32, u32),
    cursor: (i32, i32),
    delta: (i32, i32),
) -> Option<(i32, i32)> {
    let (x, y, w, h) = rect;
    let inside = |(px, py): (i32, i32)| {
        px >= x
            && py >= y
            && i64::from(px) < i64::from(x) + i64::from(w)
            && i64::from(py) < i64::from(y) + i64::from(h)
    };
    let next = (
        cursor.0.checked_add(delta.0)?,
        cursor.1.checked_add(delta.1)?,
    );
    (inside(cursor) && inside(next)).then_some(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{GUITHREADINFO, GUITHREADINFO_FLAGS};

    fn motion_envelope(
        rect: (i32, i32, u32, u32),
        start: (i32, i32),
        delta: (i32, i32),
        profile: MotionProfile,
        owns: impl FnMut(i32, i32) -> bool,
    ) -> bool {
        checked_origins(rect, start, delta, profile, 0, owns).is_some()
    }

    #[test]
    fn confined_checks_fit_a_frame_without_skipping_pixels_on_a_new_path() {
        let game = (0, 0, 1040, 480);
        let held = MotionProfile::Confined((16, 16, 1024, 464));
        for (delta, edge) in [
            ((20, 0), (1023, 240)),
            ((-20, 0), (16, 240)),
            ((0, 4), (520, 463)),
            ((0, -4), (520, 16)),
        ] {
            let start = (520, 240);
            let mut visits = 0;
            let area = checked_origins(game, start, delta, held, CONFINED_DRIFT, |_, _| {
                visits += 1;
                true
            })
            .unwrap();
            assert!(visits <= 1024 + 2, "scanned {visits} pixels");
            assert!(area.contains(edge));
            assert!(area.moved(Some((920, 266))));
            let blocked = |x, y| (x, y) != edge;
            assert!(checked_origins(game, start, delta, held, CONFINED_DRIFT, blocked).is_none());
        }
        // The new row must be checked all the way to the clip edge.
        assert!(!motion_envelope(game, (920, 266), (20, 0), held, |x, y| {
            (x, y) != (1000, 266)
        }));
    }

    #[test]
    fn a_confined_cursor_can_cross_the_verified_clip_but_not_an_obstruction() {
        let game = (-1920, 0, 1920, 1080);
        let clip = MotionProfile::Confined((-1460, 200, -1430, 230));
        let check = |blocked| {
            checked_origins(
                game,
                (-1450, 201),
                (-20, 0),
                clip,
                CONFINED_DRIFT,
                |x, y| (x, y) != blocked,
            )
        };
        let area = check((-1430, 200)).unwrap();
        assert!(area.contains((-1431, 227)));
        assert!(area.contains((-1460, 229)));
        assert!(!area.contains((-1430, 200)));
        assert!(!area.contains((-1460, 230)));
        assert!(check((-1440, 213)).is_none());
        assert!(!motion_envelope(
            game,
            (-1450, 201),
            (-20, 0),
            MotionProfile::Confined((-1500, 200, 1, 230)),
            |_, _| true
        ));
        assert!(motion_envelope(
            game,
            (-1450, 201),
            (-20, 0),
            clip,
            |x, _| x != -1440
        ));
    }

    #[test]
    fn a_large_confined_clip_only_accepts_a_verified_strip() {
        let game = (0, 0, 2560, 1440);
        let held = MotionProfile::Confined((0, 0, 2560, 1440));
        for (delta, inside, outside) in [
            ((20, 0), (880, 720), (1280, 721)),
            ((0, -20), (1280, 746), (1281, 720)),
        ] {
            let mut visits = 0;
            let area = checked_origins(game, (1280, 720), delta, held, CONFINED_DRIFT, |_, _| {
                visits += 1;
                true
            })
            .unwrap();
            assert!(visits <= 16_384 + 2);
            assert!(area.contains(inside));
            assert!(!area.contains(outside));
            let blocked = |x, y| (x, y) != inside;
            assert!(
                checked_origins(game, (1280, 720), delta, held, CONFINED_DRIFT, blocked).is_none()
            );
        }
    }

    #[test]
    fn cursor_drift_requires_the_entire_neighbouring_path_to_be_safe() {
        let game = (0, 0, 100, 100);
        let start = (40, 50);
        let held = MotionProfile::Confined((0, 0, 100, 100));
        let band = checked_origins(game, start, (20, 0), held, 1, |_, _| true).unwrap();
        assert!(band.contains((41, 49)));
        assert!(band.contains((99, 51)));
        assert!(!band.contains((100, 50)));
        assert!(!band.contains((38, 50)));
        assert!(!band.contains((40, 52)));
        let bounded = checked_origins(
            game,
            start,
            (20, 0),
            MotionProfile::Bounded(1),
            1,
            |_, _| true,
        )
        .unwrap();
        assert!(!bounded.moved(Some((41, 49))));
        assert!(bounded.moved(Some((42, 49))));
        assert!(bounded.moved(None));
        assert!(!bounded.contains((42, 50)));
        let check = |profile, blocked| {
            checked_origins(game, start, (20, 0), profile, 1, |x, y| (x, y) != blocked).is_some()
        };
        assert!(check(held, (100, 50)));
        assert!(!check(held, (99, 51)));
        assert!(!check(held, (39, 49)));
        assert!(!check(MotionProfile::Bounded(2), (81, 49)));
        assert!(check(MotionProfile::Bounded(2), (82, 49)));
        assert!(!check(MotionProfile::Clip((0, 0, 100, 100)), (100, 50)));
        assert!(
            checked_origins(
                game,
                (79, 50),
                (20, 0),
                MotionProfile::Bounded(1),
                1,
                |_, _| true
            )
            .is_none()
        );
        assert!(motion_envelope(
            game,
            (79, 50),
            (20, 0),
            MotionProfile::Bounded(1),
            |_, _| true
        ));
    }

    const ROOT: isize = 1;
    const GAME: u32 = 77;
    const MAIN_THREAD: u32 = 42;

    fn gui(focus: isize, capture: isize) -> GUITHREADINFO {
        GUITHREADINFO {
            hwndActive: HWND(ROOT as *mut c_void),
            hwndFocus: HWND(focus as *mut c_void),
            hwndCapture: HWND(capture as *mut c_void),
            ..Default::default()
        }
    }

    fn simulated_child(id: isize) -> Option<u32> {
        child_thread(ROOT, GAME, id, |child| {
            let (pid, thread, parent, class) = match child {
                ROOT => (GAME, MAIN_THREAD, 0, "MyGameWindow"),
                2 => (GAME, 84, ROOT, "Qt5QWindowIcon"),
                3 => (GAME, 85, 2, "GameSurface"),
                4 => (GAME + 1, 150, ROOT, "RenderSurface"),
                5 => (GAME, 86, ROOT, "Chrome_RenderWidgetHostHWND"),
                6 => (GAME, 87, 5, "Renderer"),
                7 => (GAME, 88, ROOT, "QtWebEngineView"),
                8 => (GAME, 89, 15, "OtherTopLevel"),
                9 => (GAME, 90, 9, "Cyclic"),
                10 => (GAME, 0, ROOT, "Unidentified"),
                _ => return None,
            };
            Some(WindowNode {
                parent,
                pid,
                thread,
                allowed_class: !forbidden_class(class),
            })
        })
    }

    #[test]
    fn native_hide_uses_the_same_reveal_deadline_even_when_armed_later() {
        use std::time::Duration;
        let start = tokio::time::Instant::now();
        let end = start + Duration::from_secs(5);
        assert_eq!(hide_delay(start, end), Some(5000));
        assert_eq!(
            hide_delay(start + Duration::from_micros(20_500), end),
            Some(4980)
        );
        assert_eq!(hide_delay(end, end), None);
        assert_eq!(hide_delay(end + Duration::from_millis(1), end), None);
        assert_eq!(
            hide_delay(start, start + Duration::from_secs(30)),
            Some(30000)
        );
        assert_eq!(
            hide_delay(start, start + Duration::from_millis(30001)),
            None
        );
    }

    #[test]
    fn focused_and_captured_windows_must_belong_to_an_unambiguous_game_child_chain() {
        let route =
            |state: GUITHREADINFO| route_from(ROOT, MAIN_THREAD, |_| Some(state), simulated_child);
        for bad in [4, 5, 6, 7, 8, 9, 10, 99] {
            assert!(route(gui(bad, 0)).is_none(), "focused child {bad}");
            assert!(route(gui(2, bad)).is_none(), "capturing child {bad}");
        }
        let base = route(gui(2, 0)).unwrap();
        assert_eq!((base.focus, base.focus_thread), (2, 84));
        assert_ne!(route(gui(3, 0)), Some(base));
        assert_ne!(route(gui(2, 3)), Some(base));
        assert_eq!(route(gui(2, 3)).unwrap().capture_thread, 85);
        assert!(route(gui(0, 0)).is_none());
        let mut state = gui(2, 0);
        state.hwndActive = HWND(8 as *mut c_void);
        assert!(route(state).is_none());
    }

    #[test]
    fn menu_capture_move_size_and_unavailable_or_disagreeing_attached_queues_block_input() {
        use windows::Win32::UI::WindowsAndMessaging::{
            GUI_CARETBLINKING, GUI_INMENUMODE, GUI_INMOVESIZE, GUI_POPUPMENUMODE,
            GUI_SYSTEMMENUMODE,
        };
        let route =
            |state: GUITHREADINFO| route_from(ROOT, MAIN_THREAD, |_| Some(state), simulated_child);
        let mut state = gui(2, 0);
        for flags in [
            GUI_INMENUMODE,
            GUI_INMOVESIZE,
            GUI_POPUPMENUMODE,
            GUI_SYSTEMMENUMODE,
            GUITHREADINFO_FLAGS(32),
        ] {
            state.flags = flags;
            assert!(route(state).is_none());
        }
        state.flags = GUI_CARETBLINKING;
        assert!(route(state).is_some());
        state.hwndMenuOwner = state.hwndActive;
        assert!(route(state).is_none());
        state.hwndMenuOwner = HWND::default();
        state.hwndMoveSize = state.hwndFocus;
        assert!(route(state).is_none());

        // The layout belongs to thread 84 that holds the keyboard focus, even though
        // the allowlisted top-level window belongs to thread 42.
        let mut requested = Vec::new();
        let same = route_from(
            ROOT,
            MAIN_THREAD,
            |thread| {
                requested.push(thread);
                Some(gui(2, 0))
            },
            simulated_child,
        )
        .unwrap();
        assert_eq!(requested, [MAIN_THREAD, 84]);
        assert_eq!(same.focus_thread, 84);
        assert!(
            route_from(
                ROOT,
                MAIN_THREAD,
                |thread| (thread == MAIN_THREAD).then(|| gui(2, 0)),
                simulated_child
            )
            .is_none()
        );
        assert!(
            route_from(
                ROOT,
                MAIN_THREAD,
                |thread| Some(if thread == MAIN_THREAD {
                    gui(2, 0)
                } else {
                    gui(3, 0)
                }),
                simulated_child
            )
            .is_none()
        );
        assert!(route_from(ROOT, MAIN_THREAD, |_| None, simulated_child).is_none());
    }

    #[test]
    fn boosted_pointer_speed_uses_the_existing_directional_clip_including_every_owned_pixel() {
        let game = (-1920, -1080, 1920, 1080);
        let cursor = (-960, -540);
        let full = MotionProfile::Clip((-1920, -1080, 0, 0));
        assert!(motion_envelope(game, cursor, (420, 0), full, |_, _| true));
        assert!(motion_envelope(game, cursor, (0, -130), full, |_, _| true));
        assert!(!motion_envelope(game, cursor, (420, 0), full, |x, _| x != -200));
        assert!(!motion_envelope(
            game,
            cursor,
            (420, 0),
            MotionProfile::Clip((-1920, -1080, 1920, 0)),
            |_, _| true
        ));
        let tiny = MotionProfile::Clip((-962, -541, -958, -538));
        assert!(motion_envelope(game, cursor, (-4, 4), tiny, |_, _| true));
        assert!(
            !motion_envelope(game, cursor, (-4, 4), tiny, |x, y| (x, y) != (-964, -536)),
            "the original requested endpoint must also belong to the game"
        );
        assert!(
            !motion_envelope(game, cursor, (-4, 4), full, |_, _| true),
            "oversized diagonal domain fails before scanning a whole desktop"
        );
        assert!(!motion_envelope(
            game,
            cursor,
            (4, 4),
            MotionProfile::Clip((300, 0, 320, 40)),
            |_, _| true
        ));
    }

    #[test]
    fn a_game_holding_the_cursor_in_its_window_keeps_turning_from_the_edge() {
        let game = (0, 0, 2560, 1440);
        let held = MotionProfile::Confined((0, 0, 2560, 1440));
        // Measured in GTA V: the cursor stays where it was pushed, up to the window edge.
        assert!(motion_envelope(
            game,
            (2395, 1172),
            (288, 0),
            held,
            |_, _| true
        ));
        assert!(motion_envelope(
            game,
            (2559, 1172),
            (288, 0),
            held,
            |_, _| true
        ));
        assert!(motion_envelope(game, (0, 700), (0, -600), held, |_, _| {
            true
        }));
        assert!(
            !motion_envelope(game, (2395, 1172), (288, 0), held, |x, _| x != 2500),
            "every pixel up to the edge belongs to the game"
        );
        assert!(!motion_envelope(
            game,
            (2395, 1172),
            (288, 0),
            MotionProfile::Bounded(1),
            |_, _| true
        ));
        assert!(confined(game, (0, 0, 2560, 1440)));
        assert!(confined(game, (100, 100, 200, 200)));
        assert!(
            !confined(game, (0, 0, 5120, 1440)),
            "a desktop-wide clip holds nothing"
        );
        assert!(!confined(game, (-1, 0, 2560, 1440)));
        assert!(!confined(game, (10, 10, 10, 20)), "an empty clip");
    }

    #[test]
    fn accelerated_motion_keeps_the_whole_envelope_on_the_game_on_negative_monitors() {
        let rect = (-2000, -100, 1000, 800);
        assert!(motion_endpoint(rect, (-1100, 0), (30, 0)).is_some());
        assert!(
            !motion_envelope(
                rect,
                (-1100, 0),
                (30, 0),
                MotionProfile::Bounded(4),
                |_, _| true
            ),
            "nominal endpoint fits but acceleration can leave the game"
        );
        assert!(motion_envelope(
            rect,
            (-1500, 0),
            (-45, 0),
            MotionProfile::Bounded(4),
            |_, _| true
        ));
        assert!(
            !motion_envelope(
                rect,
                (-1500, 0),
                (-45, 0),
                MotionProfile::Bounded(4),
                |x, _| x != -1573
            ),
            "an intermediate covered pixel belongs to another window"
        );
        assert!(!motion_envelope(
            rect,
            (-1500, 0),
            (4, -4),
            MotionProfile::Bounded(4),
            |x, y| (x, y) != (-1493, -2)
        ));
        assert!(
            motion_envelope(
                rect,
                (-1001, -100),
                (0, 0),
                MotionProfile::Bounded(1),
                |x, y| (x, y) == (-1001, -100)
            ),
            "wheel checks only the hovered pixel"
        );
        assert!(!motion_envelope(
            (0, 0, u32::MAX, u32::MAX),
            (i32::MAX, 0),
            (1, 0),
            MotionProfile::Bounded(4),
            |_, _| true
        ));
        assert!(!motion_envelope(
            (0, 0, 64000, 64000),
            (20000, 20000),
            (2000, 2000),
            MotionProfile::Bounded(4),
            |_, _| true
        ));
        assert_eq!(upper_gain(10, [6, 10, 0]), Some(1));
        assert_eq!(upper_gain(5, [6, 10, 1]), Some(4));
        assert_eq!(upper_gain(10, [6, 10, 2]), Some(4));
        for speed in [0, 11, 20, 21] {
            assert_eq!(upper_gain(speed, [6, 10, 2]), None);
        }
        assert_eq!(upper_gain(10, [-1, 10, 1]), None);
        assert_eq!(upper_gain(10, [6, 10, 3]), None);
    }

    #[test]
    fn unavailable_elevation_uiaccess_and_unreadable_token_flags_refuse_input() {
        assert!(ordinary_token(Some(0), Some(0)));
        for flags in [
            (Some(1), Some(0)),
            (Some(0), Some(1)),
            (None, Some(0)),
            (Some(0), None),
            (None, None),
        ] {
            assert!(!ordinary_token(flags.0, flags.1));
        }
    }

    #[test]
    fn native_input_capability_requires_two_known_ordinary_tokens_and_no_integrity_ascent() {
        for (relay, foreground, expected) in [
            (Some(0x2000), Some(0x2000), true),
            (Some(0x2000), Some(0x1000), true),
            (Some(0x1000), Some(0x2000), false),
            (Some(0x3000), Some(0x2000), false),
            (Some(0x2000), Some(0x3000), false),
            (None, Some(0x2000), false),
            (Some(0x2000), None, false),
            (None, None, false),
        ] {
            assert_eq!(ordinary_pair(relay, foreground), expected);
        }
    }
    #[test]
    fn version_identity_needs_a_real_product_or_original_filename_and_rejects_self_described_browsers()
     {
        let mut identity = VersionIdentity::default();
        for (field, text) in [
            ("ProductName", "   "),
            ("OriginalFilename", "Application.exe"),
            ("OriginalFilename", "game.dll"),
            ("FileDescription", "Fictional space game"),
            ("InternalName", "project"),
        ] {
            identity.observe(field, text);
        }
        assert!(!identity.allowed());
        identity.observe("ProductName", "Fictional Space Adventure");
        assert!(identity.allowed());
        identity.observe("FileDescription", "Otter Browser");
        assert!(!identity.allowed());
        let mut original = VersionIdentity::default();
        original.observe("OriginalFilename", "MoonRidge.exe");
        assert!(original.allowed());
        original.observe("InternalName", "QtWebEngineProcess");
        assert!(!original.allowed());
    }

    #[test]
    fn picker_rejects_a_pe_without_version_resources_without_ever_running_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Unidentified.exe");
        let mut bytes = [0u8; 256];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
        bytes[64..68].copy_from_slice(b"PE\0\0");
        bytes[84..86].copy_from_slice(&112u16.to_le_bytes());
        bytes[86..88].copy_from_slice(&2u16.to_le_bytes());
        bytes[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        std::fs::write(&path, bytes).unwrap();
        assert!(is_executable_image(&path));
        assert!(!product_allowed(&path));
        assert!(super::super::canonical_game(&path).is_none());
        // An unlisted full-screen game may lack a product name or run on Java, never as a browser.
        assert!(loose_product_allowed(&path));
        for (name, ok) in [
            ("javaw.exe", true),
            ("JAVA.EXE", true),
            ("obs64.exe", false),
            ("python.exe", false),
            ("chrome.exe", false),
            ("Discord.exe", false),
        ] {
            let other = dir.path().join(name);
            std::fs::write(&other, bytes).unwrap();
            assert_eq!(loose_product_allowed(&other), ok, "{name}");
            assert_eq!(executable_path(&other, true).is_some(), ok, "{name}");
            assert!(executable_path(&other, false).is_none());
            assert!(super::super::canonical_game(&other).is_none());
        }
    }
    #[test]
    fn only_a_valid_integrity_sid_yields_a_level_and_malformed_data_fails_closed() {
        assert_eq!(
            integrity_rid(&[1, 1, 0, 0, 0, 0, 0, 16, 0, 32, 0, 0]),
            Some(0x2000)
        );
        assert_eq!(
            integrity_rid(&[1, 1, 0, 0, 0, 0, 0, 16, 0, 48, 0, 0]),
            Some(0x3000)
        );
        assert_eq!(integrity_rid(&[1, 1, 0, 0, 0, 0, 0, 5, 0, 32, 0, 0]), None);
        assert_eq!(integrity_rid(&[1, 1, 0, 0]), None);
    }
    #[test]
    fn fullscreen_tolerates_one_pixel_per_edge_but_not_a_taskbar_or_a_shifted_window() {
        let m = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        assert!(covers_monitor((-1920, 0, 1920, 1080), m));
        assert!(covers_monitor((-1919, -1, 1918, 1082), m));
        assert!(!covers_monitor((-1919, 0, 1921, 1080), m));
        assert!(!covers_monitor((-1920, 0, 1920, 1040), m));
        assert!(!covers_monitor((-1922, 0, 1922, 1080), m));
    }

    #[test]
    fn exclusive_fullscreen_has_a_distinct_visual_refusal() {
        use windows::Win32::UI::Shell::{
            QUNS_ACCEPTS_NOTIFICATIONS, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
        };
        assert_eq!(
            visual_state(QUNS_RUNNING_D3D_FULL_SCREEN),
            Err("trollExclusiveFullscreen")
        );
        assert_eq!(
            visual_state(QUNS_PRESENTATION_MODE),
            Err("trollUnavailable")
        );
        assert_eq!(visual_state(QUNS_ACCEPTS_NOTIFICATIONS), Ok(()));
    }

    #[test]
    fn intended_motion_must_start_and_end_inside_the_same_game_without_cursor_repositioning() {
        let rect = (-2000, 100, 1000, 800);
        assert_eq!(
            motion_endpoint(rect, (-1800, 200), (500, -90)),
            Some((-1300, 110))
        );
        assert_eq!(motion_endpoint(rect, (-1800, 200), (801, 0)), None);
        assert_eq!(motion_endpoint(rect, (100, 200), (-1600, 0)), None);
        assert_eq!(
            motion_endpoint((0, 0, u32::MAX, 500), (i32::MAX, 20), (1, 0)),
            None
        );
    }

    #[test]
    fn a_pointer_check_runs_again_until_the_game_recentres_the_cursor_then_gives_up() {
        use std::time::Duration;
        let tries = std::cell::Cell::new(0);
        let passes_third = until_passes(Duration::from_millis(RECHECK_MS), Duration::ZERO, || {
            tries.set(tries.get() + 1);
            if tries.get() < 3 {
                Err(format!("moved {}", tries.get()))
            } else {
                Ok(tries.get())
            }
        });
        assert_eq!(passes_third, Ok(3));
        tries.set(0);
        let never = until_passes(Duration::from_millis(5), Duration::from_millis(1), || {
            tries.set(tries.get() + 1);
            Err::<(), _>(format!("moved {}", tries.get()))
        });
        assert_eq!(never, Err(format!("moved {}", tries.get())));
        assert!(tries.get() > 1);
    }
}
