use super::{Target, executable_path, forbidden_class, forbidden_product};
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
            PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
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
    for class in [TOKEN_ELEVATION_CLASS, TOKEN_UI_ACCESS_CLASS] {
        let mut value = 0u32;
        let mut written = 0;
        if unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                class,
                (&mut value as *mut u32).cast(),
                4,
                &mut written,
            )
        } == 0
            || written != 4
            || value != 0
        {
            return None;
        }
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

fn product_info_allowed(path: &Path) -> Result<bool, ()> {
    let file = wide(path.as_os_str());
    let size = unsafe { GetFileVersionInfoSizeW(file.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return Ok(false);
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
    let mut identity = VersionIdentity::default();
    let mut languages = vec![(0x0409u16, 0x04b0u16), (0x0409, 0x04e4), (0, 0x04b0)];
    if let Some(words) = version_words(&data, r"\VarFileInfo\Translation", false)? {
        if !words.len().is_multiple_of(2) || words.len() > 256 {
            return Err(());
        }
        languages.extend(words.as_chunks::<2>().0.iter().map(|w| (w[0], w[1])));
    }
    languages.sort_unstable();
    languages.dedup();
    for (language, cp) in languages {
        for field in [
            "OriginalFilename",
            "InternalName",
            "ProductName",
            "FileDescription",
        ] {
            let query = format!(r"\StringFileInfo\{language:04x}{cp:04x}\{field}");
            if let Some(words) = version_words(&data, &query, true)? {
                let end = words.iter().position(|&w| w == 0).unwrap_or(words.len());
                let value = String::from_utf16(&words[..end]).map_err(|_| ())?;
                identity.observe(field, &value);
            }
        }
    }
    Ok(identity.allowed())
}

pub(super) fn hwnd(target: &Target) -> HWND {
    HWND(target.hwnd as *mut c_void)
}

pub(super) fn foreground() -> Option<Target> {
    // All process handles are query-only. No memory read, focus change, input hook or injection.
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
        let mut class = [0u16; 256];
        let n = GetClassNameW(w, &mut class);
        if n <= 0
            || n as usize >= class.len() - 1
            || forbidden_class(&String::from_utf16(&class[..n as usize]).ok()?)
        {
            return None;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(w, Some(&mut pid)) == 0 || pid == 0 || pid == std::process::id()
        {
            return None;
        }
        let own_integrity = ordinary_integrity(GetCurrentProcess())?;
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let process = OwnedHandle::from_raw_handle(raw.0);
        let handle = HANDLE(process.as_raw_handle());
        if ordinary_integrity(handle)? > own_integrity {
            return None;
        }
        let (mut birth, mut exit, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        GetProcessTimes(handle, &mut birth, &mut exit, &mut kernel, &mut user).ok()?;
        let started = (u64::from(birth.dwHighDateTime) << 32) | u64::from(birth.dwLowDateTime);
        if started == 0 {
            return None;
        }
        let mut name = vec![0u16; 32768];
        let mut len = name.len() as u32;
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(name.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
        let exe = executable_path(Path::new(&OsString::from_wide(name.get(..len as usize)?)))?;
        let mut last_pid = 0;
        if GetForegroundWindow() != w
            || GetWindowThreadProcessId(w, Some(&mut last_pid)) == 0
            || last_pid != pid
        {
            return None;
        }
        Some(Target {
            hwnd: w.0 as isize,
            pid,
            started,
            exe,
        })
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

pub(super) fn visual_possible(target: &Target) -> bool {
    use windows::Win32::UI::Shell::{
        QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
    };
    bounds(target).is_some()
        && unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| {
            !matches!(state, QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
        })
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
            && visual_possible(target)
            && IsWindowVisible(popup).as_bool()
            && !IsIconic(popup).as_bool()
            && DwmGetWindowAttribute(popup, DWMWA_CLOAKED, (&mut cloak as *mut u32).cast(), 4)
                .is_ok()
            && cloak == 0
            && place_owned(popup, target)
    }
}

const TIMER_NAMESPACE: usize = 0x524c0000;
fn timer_tag(id: u64) -> Option<usize> {
    usize::try_from(id)
        .ok()
        .filter(|&n| n > 0)?
        .checked_add(TIMER_NAMESPACE)
}

// A per-window native timer also hides the effect when the WebView never returns its paint ACK.
pub(super) fn arm_hard_hide(popup: HWND, target: &Target, id: u64, seconds: u8) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow, SetPropW, SetTimer};
    let Some(tag) = timer_tag(id) else {
        return false;
    };
    if tag == 0
        || !(1..=5).contains(&seconds)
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
        SetTimer(Some(popup), tag, u32::from(seconds) * 1000, Some(hard_hide)) != 0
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
        let _ = KillTimer(Some(popup), tag);
        let _ = ShowWindow(popup, SW_HIDE);
        let _ = RemovePropW(popup, key);
    }
}

pub(super) fn pointer_allows(target: &Target, dx: i32, dy: i32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, WindowFromPoint};
    let Some((x, y, w, h)) = bounds(target) else {
        return false;
    };
    let mut pointer = POINT::default();
    if unsafe { GetCursorPos(&mut pointer) }.is_err() {
        return false;
    }
    let Some(end) = motion_endpoint((x, y, w, h), (pointer.x, pointer.y), (dx, dy)) else {
        return false;
    };
    [pointer, POINT { x: end.0, y: end.1 }]
        .iter()
        .all(|&point| unsafe {
            let hit = WindowFromPoint(point);
            !hit.0.is_null() && GetAncestor(hit, GA_ROOT) == hwnd(target)
        })
        && unsafe { GetForegroundWindow() } == hwnd(target)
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
}
