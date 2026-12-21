//! Windows input records for the fixed, owner-approved physical key catalogue.
use super::executor::{Dispatch, Input, Key};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    VIRTUAL_KEY,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Scan {
    code: u16,
    extended: bool,
}

fn scan(key: Key) -> Option<Scan> {
    use Key::*;
    // PC Set 1 make codes for physical US QWERTY positions, including the top-row digits.
    const LETTERS: [u16; 26] = [
        0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18,
        0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c,
    ];
    let code = match key {
        Character(c @ b'A'..=b'Z') => LETTERS[usize::from(c - b'A')],
        Character(b'0') => 0x0b,
        Character(c @ b'1'..=b'9') => u16::from(c - b'1') + 2,
        Left => 0x4b,
        Right => 0x4d,
        Up => 0x48,
        Down => 0x50,
        Space => 0x39,
        Shift => 0x2a,
        Control => 0x1d,
        Tab => 0x0f,
        Escape => 0x01,
        Alt => 0x38,
        Character(_) | LeftWin | RightWin => return None,
    };
    Some(Scan {
        code,
        extended: matches!(key, Left | Right | Up | Down),
    })
}

fn key_record(key: Key, up: bool) -> Option<INPUT> {
    let s = scan(key)?;
    let mut flags = KEYEVENTF_SCANCODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if s.extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    Some(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: s.code,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    })
}

struct Records {
    items: [INPUT; 4],
    len: usize,
}
impl Records {
    fn new() -> Self {
        Self {
            items: [INPUT::default(); 4],
            len: 0,
        }
    }
    fn slice(&self) -> &[INPUT] {
        &self.items[..self.len]
    }
    fn push(&mut self, record: INPUT) -> Option<()> {
        *self.items.get_mut(self.len)? = record;
        self.len += 1;
        Some(())
    }
}

fn ordinary_key(k: Key) -> bool {
    scan(k).is_some() && k != Key::Alt
}

fn encode(events: &[Input], owned: &[Key]) -> Option<Records> {
    let valid = match events {
        [Input::Down(k)] => ordinary_key(*k) && owned.is_empty(),
        [Input::Up(k)] => ordinary_key(*k) && owned == [*k],
        [Input::Down(a), Input::Up(b)] => a == b && ordinary_key(*a) && owned.is_empty(),
        [Input::Move(x, y)] => {
            owned.is_empty()
                && (*x != 0 || *y != 0)
                && (*x == 0 || super::executor::safe_distance(*x))
                && (*y == 0 || super::executor::safe_distance(*y))
        }
        [Input::Wheel(-120 | 120)] => owned.is_empty(),
        // No key combination is ever sent: one key, one move or one wheel step.
        _ => false,
    };
    if !valid {
        return None;
    }
    let mut records = Records::new();
    for &event in events {
        records.push(match event {
            Input::Down(k) => key_record(k, false)?,
            Input::Up(k) => key_record(k, true)?,
            Input::Move(dx, dy) => INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx,
                        dy,
                        mouseData: 0,
                        dwFlags: MOUSEEVENTF_MOVE,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            Input::Wheel(delta) => INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: delta as u32,
                        dwFlags: MOUSEEVENTF_WHEEL,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        })?;
    }
    Some(records)
}

fn cleanup_records(owned: &[Key]) -> Option<Records> {
    if owned.is_empty() || owned.len() > 2 {
        return None;
    }
    let mut records = Records::new();
    for (i, key) in owned.iter().enumerate() {
        if owned[..i].contains(key) {
            return None;
        }
        records.push(key_record(*key, true)?)?;
    }
    Some(records)
}

trait Keys {
    fn mapped(&self, scan: Scan) -> Option<u8>;
    fn pressed(&self, vk: u8) -> Option<bool>;
}

fn sides(key: Key) -> Option<[u8; 3]> {
    match key {
        Key::Shift => Some([0x10, 0xa0, 0xa1]),
        Key::Control => Some([0x11, 0xa2, 0xa3]),
        Key::Alt => Some([0x12, 0xa4, 0xa5]),
        _ => None,
    }
}

fn physical_vk(keys: &impl Keys, key: Key) -> Option<u8> {
    if key == Key::LeftWin {
        return Some(0x5b);
    }
    if key == Key::RightWin {
        return Some(0x5c);
    }
    let vk = keys.mapped(scan(key)?)?;
    let safe = match key {
        // Other layouts can put a printable OEM key on a US letter position.
        Key::Character(_) => {
            vk.is_ascii_uppercase()
                || vk.is_ascii_digit()
                || matches!(vk,0xba..=0xc0|0xdb..=0xde|0xe2)
        }
        Key::Up => vk == 0x26,
        Key::Down => vk == 0x28,
        Key::Left => vk == 0x25,
        Key::Right => vk == 0x27,
        Key::Space => vk == 0x20,
        Key::Tab => vk == 0x09,
        Key::Escape => vk == 0x1b,
        Key::Shift | Key::Alt | Key::Control => {
            sides(key).is_some_and(|[generic, left, _]| vk == generic || vk == left)
        }
        Key::LeftWin | Key::RightWin => false,
    };
    safe.then_some(vk)
}

fn down_with(keys: &impl Keys, key: Key) -> Option<bool> {
    let vk = physical_vk(keys, key)?;
    if let Some(aliases) = sides(key) {
        for alias in aliases {
            if keys.pressed(alias)? {
                return Some(true);
            }
        }
        Some(false)
    } else {
        keys.pressed(vk)
    }
}

fn other_with(keys: &impl Keys, owned: &[Key]) -> Option<bool> {
    if owned.len() > 2 {
        return None;
    }
    let mut exempt = [0; 4];
    let mut len = 0;
    for &key in owned {
        let vk = physical_vk(keys, key)?;
        if let Some([generic, left, _]) = sides(key) {
            // Only a left modifier was synthesized. Its generic alias also reads down.
            exempt[len] = generic;
            exempt[len + 1] = left;
            len += 2;
        } else {
            exempt[len] = vk;
            len += 1;
        }
    }
    // A boolean safety check only when a modifier is involved. No key history is retained.
    // From 3: the streamer's held left or right mouse button (aim, fire) is play, not a key.
    for vk in 3..=254u8 {
        if !exempt[..len].contains(&vk) && keys.pressed(vk)? {
            return Some(true);
        }
    }
    Some(false)
}

fn state_allows(keys: &impl Keys, events: &[Input], owned: &[Key]) -> Option<bool> {
    // A relative move presses no key, so a Shift, Ctrl or Alt the streamer holds while playing
    // (sprint, crouch) cannot turn it into a shortcut: the executor admits it the same way.
    if events.iter().all(|event| matches!(event, Input::Move(..))) {
        return Some(true);
    }
    for m in [
        Key::Shift,
        Key::Control,
        Key::Alt,
        Key::LeftWin,
        Key::RightWin,
    ] {
        if owned.contains(&m) {
            if let Some([_, _, right]) = sides(m)
                && keys.pressed(right)?
            {
                return Some(false);
            }
        } else if down_with(keys, m)? {
            return Some(false);
        }
    }
    for event in events {
        if let Input::Down(k) = *event {
            if down_with(keys, k)? {
                return Some(false);
            }
            if sides(k).is_some() && other_with(keys, owned)? {
                return Some(false);
            }
        }
    }
    Some(true)
}

fn reported_state(raw: i16, last_error: u32) -> Option<bool> {
    if raw == 0 && last_error != 0 {
        None
    } else {
        Some(raw < 0)
    }
}

fn stable_read<C: Copy + Eq, T>(
    mut capture: impl FnMut() -> Option<C>,
    read: impl FnOnce(&C) -> Option<T>,
) -> Option<T> {
    let context = capture()?;
    let result = read(&context)?;
    (capture() == Some(context)).then_some(result)
}

fn allowed_desktop(
    caller_active: bool,
    foreground_active: bool,
    foreign: bool,
    granted: Option<u32>,
) -> bool {
    const KEY_STATE_RIGHTS: u32 = 0x8 | 0x10; // DESKTOP_HOOKCONTROL or DESKTOP_JOURNALRECORD
    caller_active
        && foreground_active
        && (!foreign || granted.is_some_and(|access| access & KEY_STATE_RIGHTS != 0))
}

// All preparation precedes the call. Even a failed post-check must preserve inserted downs for cleanup.
fn guarded_send(
    events: &[Input],
    owned: &[Key],
    safe: impl FnOnce() -> bool,
    mut same_target: impl FnMut() -> bool,
    active: impl FnOnce() -> bool,
    mut current_window: impl FnMut() -> bool,
    submit: impl FnOnce(&[INPUT]) -> usize,
) -> Dispatch {
    let Some(records) = encode(events, owned) else {
        return Dispatch {
            accepted: 0,
            target_unchanged: true,
        };
    };
    if !safe() {
        return Dispatch {
            accepted: 0,
            target_unchanged: same_target(),
        };
    }
    if !same_target() {
        return Dispatch {
            accepted: 0,
            target_unchanged: false,
        };
    }
    if !active() {
        return Dispatch {
            accepted: 0,
            target_unchanged: true,
        };
    }
    if !current_window() {
        return Dispatch {
            accepted: 0,
            target_unchanged: false,
        };
    }
    let accepted = submit(records.slice()).min(records.len);
    let target_unchanged = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        current_window() && same_target()
    }))
    .unwrap_or(false);
    Dispatch {
        accepted,
        target_unchanged,
    }
}

fn release_with(owned: &[Key], submit: impl FnOnce(&[INPUT]) -> usize) -> usize {
    cleanup_records(owned).map_or(0, |records| submit(records.slice()).min(records.len))
}

#[cfg(not(test))]
pub(super) use live::{capable, down, other_down, release, send};

#[cfg(not(test))]
mod live {
    use super::*;
    use crate::game_troll::platform::{NativeDevice, Target, executor::Device, windows_target};
    use std::{ffi::c_void, mem::size_of, sync::OnceLock};
    use windows::{
        Win32::{
            Foundation::{GetLastError, SetLastError, WIN32_ERROR},
            System::{
                LibraryLoader::{GetModuleHandleW, GetProcAddress},
                Threading::GetCurrentThreadId,
            },
            UI::{
                Input::KeyboardAndMouse::{
                    GetAsyncKeyState, GetKeyboardLayout, HKL, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW,
                    SendInput,
                },
                WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
            },
        },
        core::{s, w},
    };

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetThreadDesktop(thread: u32) -> *mut c_void;
        fn GetUserObjectInformationW(
            object: *mut c_void,
            field: i32,
            info: *mut c_void,
            size: u32,
            needed: *mut u32,
        ) -> i32;
    }

    fn active_desktop(handle: *mut c_void) -> bool {
        const UOI_IO: i32 = 6;
        let mut active = 0i32;
        let mut written = 0;
        !handle.is_null()
            && (unsafe {
                GetUserObjectInformationW(
                    handle,
                    UOI_IO,
                    (&mut active as *mut i32).cast(),
                    4,
                    &mut written,
                )
            }) != 0
            && written == 4
            && active != 0
    }

    fn granted_access(handle: *mut c_void) -> Option<u32> {
        // ObjectBasicInformation reads the rights already granted on the thread's borrowed
        // desktop handle. Do not open a more privileged desktop, install a hook or switch desktops.
        type QueryObject =
            unsafe extern "system" fn(*mut c_void, i32, *mut c_void, u32, *mut u32) -> i32;
        static QUERY: OnceLock<Option<QueryObject>> = OnceLock::new();
        let query = (*QUERY.get_or_init(|| unsafe {
            let module = GetModuleHandleW(w!("ntdll.dll")).ok()?;
            let address = GetProcAddress(module, s!("NtQueryObject"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                QueryObject,
            >(address))
        }))?;
        // PUBLIC_OBJECT_BASIC_INFORMATION: attributes, granted access, counts and ten reserved DWORDs.
        let mut basic = [0u32; 14];
        let mut written = 0;
        let status = unsafe {
            query(
                handle,
                0,
                basic.as_mut_ptr().cast(),
                size_of::<[u32; 14]>() as u32,
                &mut written,
            )
        };
        (status >= 0 && written >= 8 && written <= size_of::<[u32; 14]>() as u32)
            .then_some(basic[1])
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Access {
        foreground: (isize, u32, u32, u64),
        handle: usize,
    }

    impl Access {
        fn capture() -> Option<Self> {
            let fg = windows_target::ordinary_input_foreground()?;
            unsafe {
                let handle = GetThreadDesktop(GetCurrentThreadId());
                let other = GetThreadDesktop(fg.2);
                let foreign = fg.1 != std::process::id();
                let access = if foreign && !handle.is_null() {
                    granted_access(handle)
                } else {
                    None
                };
                if !allowed_desktop(
                    active_desktop(handle),
                    active_desktop(other),
                    foreign,
                    access,
                ) {
                    return None;
                }
                let now = GetForegroundWindow();
                let mut pid = 0;
                if now.0 as isize != fg.0
                    || GetWindowThreadProcessId(now, Some(&mut pid)) != fg.2
                    || pid != fg.1
                {
                    return None;
                }
                Some(Self {
                    foreground: fg,
                    handle: handle as usize,
                })
            }
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Desktop {
        access: Access,
        route: windows_target::InputRoute,
        layout: isize,
    }

    impl Desktop {
        fn capture() -> Option<Self> {
            let access = Access::capture()?;
            let (root, pid, thread, _) = access.foreground;
            let route = windows_target::input_route(root, pid, thread)?;
            if !active_desktop(unsafe { GetThreadDesktop(route.focus_thread) }) {
                return None;
            }
            // Attached input queues can focus a child on a different game thread.
            let layout = unsafe { GetKeyboardLayout(route.focus_thread) };
            let snapshot = Self {
                access,
                route,
                layout: layout.0 as isize,
            };
            (!layout.0.is_null() && snapshot.route_current()).then_some(snapshot)
        }

        fn route_current(self) -> bool {
            let (root, pid, thread, _) = self.access.foreground;
            self.route.current(root, pid, thread)
                && unsafe { GetKeyboardLayout(self.route.focus_thread) }.0 as isize == self.layout
        }

        fn for_target(self, target: &Target) -> bool {
            let (root, pid, _, born) = self.access.foreground;
            (root, pid, born) == (target.hwnd, target.pid, target.started)
        }
    }

    impl Keys for Desktop {
        fn mapped(&self, scan: Scan) -> Option<u8> {
            let code = u32::from(scan.code) | if scan.extended { 0xe000 } else { 0 };
            let vk = unsafe {
                MapVirtualKeyExW(
                    code,
                    MAPVK_VSC_TO_VK_EX,
                    Some(HKL(self.layout as *mut c_void)),
                )
            };
            u8::try_from(vk).ok().filter(|v| *v != 0)
        }
        fn pressed(&self, vk: u8) -> Option<bool> {
            // The documented desktop/UIPI checks establish readability; LastError is only an extra
            // fail-closed signal on zero. The unreliable "recent press" bit is never used.
            unsafe {
                SetLastError(WIN32_ERROR(0));
                let bits = GetAsyncKeyState(i32::from(vk));
                reported_state(bits, if bits == 0 { GetLastError().0 } else { 0 })
            }
        }
    }

    pub(in crate::game_troll::platform) fn capable() -> bool {
        Access::capture().is_some()
    }

    fn with_keys<T>(query: impl FnOnce(&Desktop) -> Option<T>) -> Option<T> {
        stable_read(Desktop::capture, query)
    }

    pub(in crate::game_troll::platform) fn down(key: Key) -> Option<bool> {
        with_keys(|keys| down_with(keys, key))
    }
    pub(in crate::game_troll::platform) fn other_down(owned: &[Key]) -> Option<bool> {
        with_keys(|keys| other_with(keys, owned))
    }

    fn submit(records: &[INPUT]) -> usize {
        // Sole native synthesis site. Unit builds contain no call to the OS input API.
        unsafe { SendInput(records, size_of::<INPUT>() as i32) as usize }
    }

    pub(in crate::game_troll::platform) fn send(
        device: &NativeDevice,
        target: &Target,
        events: &[Input],
        owned: &[Key],
        active: &dyn Fn() -> bool,
        commit: &super::super::executor::Submit<'_>,
    ) -> Dispatch {
        let Some(context) = Desktop::capture().filter(|desktop| desktop.for_target(target)) else {
            windows_target::noted(false, "the input desktop is not the game's");
            return Dispatch {
                accepted: 0,
                target_unchanged: false,
            };
        };
        let pointer = match events {
            [Input::Move(x, y)] => Some((*x, *y)),
            [Input::Wheel(_)] => Some((0, 0)),
            _ => None,
        };
        // Recheck from the new position if the cursor leaves the verified paths before dispatch.
        let mut widen = false;
        windows_target::until_passes(
            std::time::Duration::from_millis(windows_target::RECHECK_MS),
            std::time::Duration::from_millis(2),
            || {
                if !active() {
                    return Ok(Dispatch {
                        accepted: 0,
                        target_unchanged: true,
                    });
                }
                let origin = std::cell::Cell::new(None);
                // Set when the pointer proof itself fails, as opposed to the game or the desktop.
                let stale = std::cell::Cell::new(false);
                let fresh = |ok: bool| {
                    stale.set(stale.get() || !ok);
                    ok
                };
                let safe = || {
                    if let Some((x, y)) = pointer {
                        let Some(point) = windows_target::checked_pointer(target, x, y, widen)
                        else {
                            return false;
                        };
                        origin.set(Some(point));
                    }
                    true
                };
                let mut first_full = true;
                let unchanged = || {
                    let preparing = std::mem::take(&mut first_full);
                    windows_target::noted(device.on_target(target), "the game left the foreground")
                        && if preparing {
                            origin
                                .get()
                                .is_none_or(|proof| fresh(proof.current(target)))
                        } else {
                            pointer.is_none_or(|_| windows_target::pointer_allows(target, 0, 0))
                        }
                        && windows_target::noted(
                            Desktop::capture() == Some(context),
                            "the input desktop changed",
                        )
                };
                let mut before = true;
                let dispatch = guarded_send(
                    events,
                    owned,
                    safe,
                    unchanged,
                    || state_allows(&context, events, owned) == Some(true) && active(),
                    || {
                        let window = || {
                            windows_target::noted(
                                windows_target::current_window(target),
                                "the game window changed",
                            )
                        };
                        let route = || {
                            windows_target::noted(
                                context.route_current(),
                                "the input route changed",
                            )
                        };
                        if std::mem::take(&mut before) {
                            route()
                                && active()
                                && origin
                                    .get()
                                    .is_none_or(|proof| fresh(proof.still_over(target)))
                                && window()
                        } else {
                            window() && route()
                        }
                    },
                    |records| commit(&|| submit(records)),
                );
                match origin.get() {
                    Some(proof) if dispatch.accepted == 0 && stale.get() && proof.moved() => {
                        widen = true;
                        Err(dispatch)
                    }
                    _ => Ok(dispatch),
                }
            },
        )
        .unwrap_or_else(|dispatch| {
            windows_target::noted(
                false,
                "the cursor kept moving between the check and the input",
            );
            dispatch
        })
    }

    pub(in crate::game_troll::platform) fn release(owned: &[Key]) -> usize {
        // A best-effort key-up for the recorded prefix only, even after focus or desktop loss.
        release_with(owned, submit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        collections::BTreeMap,
    };

    fn assert_key(input: &INPUT, scan: u16, extended: bool, up: bool) {
        assert_eq!(input.r#type, INPUT_KEYBOARD);
        let k = unsafe { input.Anonymous.ki };
        let flags = KEYEVENTF_SCANCODE.0
            | if extended { KEYEVENTF_EXTENDEDKEY.0 } else { 0 }
            | if up { KEYEVENTF_KEYUP.0 } else { 0 };
        assert_eq!(
            (k.wVk.0, k.wScan, k.dwFlags.0, k.time, k.dwExtraInfo),
            (0, scan, flags, 0, 0)
        );
    }

    #[test]
    fn wire_keys_match_every_physical_us_position_without_virtual_keys_unicode_or_tags() {
        let mut keys = vec![];
        for (row, start) in [
            (&b"1234567890"[..], 0x02u16),
            (&b"QWERTYUIOP"[..], 0x10),
            (&b"ASDFGHJKL"[..], 0x1e),
            (&b"ZXCVBNM"[..], 0x2c),
        ] {
            keys.extend(
                row.iter()
                    .enumerate()
                    .map(|(i, &c)| (Key::Character(c), start + i as u16, false)),
            );
        }
        keys.extend([
            (Key::Up, 0x48, true),
            (Key::Down, 0x50, true),
            (Key::Left, 0x4b, true),
            (Key::Right, 0x4d, true),
            (Key::Space, 0x39, false),
            (Key::Shift, 0x2a, false),
            (Key::Control, 0x1d, false),
            (Key::Tab, 0x0f, false),
            (Key::Escape, 0x01, false),
        ]);
        for (key, code, extended) in keys {
            let pair = encode(&[Input::Down(key), Input::Up(key)], &[]).unwrap();
            assert_eq!(pair.len, 2);
            assert_key(&pair.slice()[0], code, extended, false);
            assert_key(&pair.slice()[1], code, extended, true);
            assert_key(
                &encode(&[Input::Down(key)], &[]).unwrap().slice()[0],
                code,
                extended,
                false,
            );
            assert_key(
                &encode(&[Input::Up(key)], &[key]).unwrap().slice()[0],
                code,
                extended,
                true,
            );
            assert!(encode(&[Input::Up(key)], &[]).is_none());
        }
    }

    #[test]
    fn mouse_wire_keeps_signed_relative_motion_and_wheel_without_buttons_or_absolute_flags() {
        for (event, dx, dy, wheel, flags) in [
            (Input::Move(-43, 97), -43, 97, 0, MOUSEEVENTF_MOVE),
            (Input::Move(2000, -2000), 2000, -2000, 0, MOUSEEVENTF_MOVE),
            (Input::Wheel(-120), 0, 0, -120, MOUSEEVENTF_WHEEL),
            (Input::Wheel(120), 0, 0, 120, MOUSEEVENTF_WHEEL),
        ] {
            let record = encode(&[event], &[]).unwrap();
            let input = &record.slice()[0];
            assert_eq!(input.r#type, INPUT_MOUSE);
            let mouse = unsafe { input.Anonymous.mi };
            assert_eq!(
                (
                    mouse.dx,
                    mouse.dy,
                    mouse.mouseData as i32,
                    mouse.dwFlags,
                    mouse.time,
                    mouse.dwExtraInfo
                ),
                (dx, dy, wheel, flags, 0, 0)
            );
        }
    }

    #[test]
    fn the_wire_rejects_unpaired_unowned_keys_arbitrary_chords_and_out_of_range_motion() {
        use Input::*;
        use Key::{Alt, Character, Control, LeftWin, RightWin, Tab};
        for batch in [
            vec![],
            vec![Down(LeftWin)],
            vec![Up(RightWin)],
            vec![Down(Alt)],
            vec![Down(Character(0xff))],
            vec![Down(Character(b'a'))],
            vec![Down(Alt), Down(Tab), Up(Tab), Up(Alt)],
            vec![Down(Control), Down(Character(b'R'))],
            vec![Down(Tab), Up(Character(b'A'))],
            vec![Move(0, 0)],
            vec![Move(2001, 0)],
            vec![Move(0, -2001)],
            vec![Move(i32::MIN, 0)],
            vec![Wheel(0)],
            vec![Wheel(-1)],
            vec![Wheel(240)],
            vec![Move(1, 0), Wheel(120)],
            vec![Down(Tab); 5],
        ] {
            assert!(encode(&batch, &[]).is_none(), "{batch:?}");
        }
        assert!(encode(&[Down(Tab)], &[Alt]).is_none());
        assert!(encode(&[Up(Tab)], &[Character(b'Q')]).is_none());
    }

    #[derive(Default)]
    struct Layout {
        mapping: BTreeMap<u16, u8>,
        pressed: Vec<u8>,
        unreadable: Option<u8>,
    }
    impl Layout {
        fn us() -> Self {
            Self {
                mapping: BTreeMap::from([
                    (0x2a, 0xa0),
                    (0x1d, 0xa2),
                    (0x38, 0xa4),
                    (0x3e, 0x73),
                    (0x1e, 0x41),
                    (0x0f, 9),
                    (0xe04b, 0x25),
                ]),
                ..Self::default()
            }
        }
    }
    impl Keys for Layout {
        fn mapped(&self, scan: Scan) -> Option<u8> {
            self.mapping
                .get(&(scan.code | if scan.extended { 0xe000 } else { 0 }))
                .copied()
        }
        fn pressed(&self, vk: u8) -> Option<bool> {
            (self.unreadable != Some(vk)).then(|| self.pressed.contains(&vk))
        }
    }

    #[test]
    fn held_checks_use_foreground_layout_and_distinguish_left_owned_from_right_physically_held() {
        let mut layout = Layout::us();
        layout.mapping.insert(0x1e, 0x51); // The physical US A position on French AZERTY is Q.
        layout.pressed = vec![0x51];
        assert_eq!(down_with(&layout, Key::Character(b'A')), Some(true));
        assert_eq!(
            state_allows(&layout, &[Input::Down(Key::Character(b'A'))], &[]),
            Some(false)
        );
        layout.pressed = vec![0x41];
        assert_eq!(down_with(&layout, Key::Character(b'A')), Some(false));
        layout.mapping.insert(0x1e, 0x5b);
        assert_eq!(down_with(&layout, Key::Character(b'A')), None);
        layout.mapping.remove(&0x1e);
        assert_eq!(down_with(&layout, Key::Character(b'A')), None);
        layout.pressed = vec![0x25];
        assert_eq!(down_with(&layout, Key::Left), Some(true));
        for (key, generic, left, right) in [
            (Key::Shift, 0x10, 0xa0, 0xa1),
            (Key::Control, 0x11, 0xa2, 0xa3),
            (Key::Alt, 0x12, 0xa4, 0xa5),
        ] {
            for alias in [generic, left, right] {
                layout.pressed = vec![alias];
                assert_eq!(down_with(&layout, key), Some(true));
            }
            layout.pressed = vec![generic, left];
            assert_eq!(other_with(&layout, &[key]), Some(false));
            layout.pressed.push(right);
            assert_eq!(other_with(&layout, &[key]), Some(true));
            assert_eq!(
                state_allows(&layout, &[Input::Up(key)], &[key]),
                Some(false)
            );
        }
        layout.pressed = vec![0x5c];
        assert_eq!(
            state_allows(&layout, &[Input::Down(Key::Tab)], &[]),
            Some(false)
        );
        layout.pressed.clear();
        layout.unreadable = Some(0xa3);
        assert_eq!(state_allows(&layout, &[Input::Down(Key::Tab)], &[]), None);
    }

    #[test]
    fn a_held_modifier_lets_mouse_moves_through_but_not_the_wheel_or_keys() {
        let mut layout = Layout::us();
        for modifier in [0x10, 0xa2, 0xa4] {
            layout.pressed = vec![modifier];
            assert_eq!(
                state_allows(&layout, &[Input::Move(0, 40)], &[]),
                Some(true)
            );
            assert_eq!(
                state_allows(&layout, &[Input::Wheel(120)], &[]),
                Some(false)
            );
            assert_eq!(
                state_allows(&layout, &[Input::Down(Key::Space)], &[]),
                Some(false)
            );
        }
    }

    #[test]
    fn a_held_left_or_right_mouse_button_does_not_refuse_a_modifier_effect() {
        let mut layout = Layout::us();
        for button in [0x01, 0x02] {
            layout.pressed = vec![button];
            assert_eq!(other_with(&layout, &[Key::Shift]), Some(false));
            assert_eq!(
                state_allows(&layout, &[Input::Down(Key::Shift)], &[Key::Shift]),
                Some(true)
            );
        }
        // Every other held key or button still refuses.
        layout.pressed = vec![0x04];
        assert_eq!(other_with(&layout, &[Key::Shift]), Some(true));
    }

    #[test]
    fn zero_can_mean_key_up_only_in_a_verified_readable_context() {
        assert_eq!(reported_state(0, 0), Some(false));
        assert_eq!(reported_state(0, 5), None);
        assert_eq!(reported_state(1, 0), Some(false));
        assert_eq!(reported_state(i16::MIN, 0), Some(true));
        assert!(allowed_desktop(true, true, false, None));
        for mask in [8, 16, 24, 0x1ff] {
            assert!(allowed_desktop(true, true, true, Some(mask)));
        }
        for mask in [None, Some(0), Some(1)] {
            assert!(!allowed_desktop(true, true, true, mask));
        }
        assert!(!allowed_desktop(false, true, false, Some(0xffff)));
        assert!(!allowed_desktop(true, false, true, Some(0xffff)));
        let query = |seq: [Option<u8>; 2]| {
            let mut context = seq.into_iter();
            stable_read(|| context.next().flatten(), |_| reported_state(0, 0))
        };
        assert_eq!(query([Some(8), Some(8)]), Some(false));
        for sequence in [[None, None], [Some(8), None], [Some(8), Some(9)]] {
            assert_eq!(query(sequence), None);
        }
        assert!(
            !super::super::input_available(),
            "test builds must not probe or enable real input"
        );
    }

    #[test]
    fn failed_precheck_skips_the_raw_call_and_post_loss_or_unwind_preserves_its_count() {
        let pair = [Input::Down(Key::Tab), Input::Up(Key::Tab)];
        let log = RefCell::new(Vec::new());
        let reached = Cell::new(0);
        let result = guarded_send(
            &pair,
            &[],
            || {
                log.borrow_mut().push("keys");
                true
            },
            || {
                let n = reached.get();
                reached.set(n + 1);
                log.borrow_mut()
                    .push(if n == 0 { "before" } else { "after" });
                n == 0
            },
            || {
                log.borrow_mut().push("cancel");
                true
            },
            || {
                log.borrow_mut().push("hwnd");
                true
            },
            |raw| {
                assert_eq!(raw.len(), 2);
                log.borrow_mut().push("submit");
                1
            },
        );
        assert_eq!(
            result,
            Dispatch {
                accepted: 1,
                target_unchanged: false
            }
        );
        assert_eq!(
            *log.borrow(),
            [
                "keys", "before", "cancel", "hwnd", "submit", "hwnd", "after"
            ]
        );

        let calls = Cell::new(0);
        let submit = |_: &[INPUT]| {
            calls.set(calls.get() + 1);
            2
        };
        assert_eq!(
            guarded_send(&pair, &[], || true, || false, || true, || true, submit),
            Dispatch {
                accepted: 0,
                target_unchanged: false
            }
        );
        assert_eq!(
            guarded_send(&pair, &[], || true, || true, || true, || false, submit),
            Dispatch {
                accepted: 0,
                target_unchanged: false
            }
        );
        assert_eq!(
            guarded_send(&pair, &[], || true, || true, || false, || true, submit),
            Dispatch {
                accepted: 0,
                target_unchanged: true
            }
        );
        assert_eq!(
            guarded_send(&pair, &[], || false, || true, || true, || true, submit),
            Dispatch {
                accepted: 0,
                target_unchanged: true
            }
        );
        assert_eq!(calls.get(), 0);

        let mut first = true;
        let result = guarded_send(
            &pair,
            &[],
            || true,
            || {
                if std::mem::take(&mut first) {
                    true
                } else {
                    panic!("unreadable post-check fixture")
                }
            },
            || true,
            || true,
            |raw| {
                assert_eq!(raw.len(), 2);
                1
            },
        );
        assert_eq!(
            result,
            Dispatch {
                accepted: 1,
                target_unchanged: false
            }
        );
        let mut before = true;
        assert_eq!(
            guarded_send(
                &pair,
                &[],
                || true,
                || true,
                || true,
                || std::mem::take(&mut before),
                submit
            ),
            Dispatch {
                accepted: 2,
                target_unchanged: false
            }
        );
        assert_eq!(
            guarded_send(&pair, &[], || true, || true, || true, || true, submit),
            Dispatch {
                accepted: 2,
                target_unchanged: true
            }
        );
    }

    #[test]
    fn a_late_pointer_refusal_does_not_submit_a_prepared_move() {
        let dispatch = guarded_send(
            &[Input::Move(20, 0)],
            &[],
            || true,
            || true,
            || true,
            || false,
            |_| panic!("a failed final pointer check must prevent submission"),
        );
        assert_eq!(dispatch.accepted, 0);
        assert!(!dispatch.target_unchanged);
    }

    #[test]
    fn emergency_raw_submission_contains_only_balancing_key_ups_and_has_no_focus_dependency() {
        let called = Cell::new(0);
        assert_eq!(
            release_with(&[Key::Tab, Key::Alt], |batch| {
                called.set(called.get() + 1);
                assert_eq!(batch.len(), 2);
                assert_key(&batch[0], 0x0f, false, true);
                assert_key(&batch[1], 0x38, false, true);
                1
            }),
            1
        );
        assert_eq!(
            release_with(&[Key::Left], |batch| {
                assert_key(&batch[0], 0x4b, true, true);
                1
            }),
            1
        );
        for bad in [
            vec![],
            vec![Key::RightWin],
            vec![Key::Character(b'a')],
            vec![Key::Tab, Key::Tab],
            vec![Key::Alt, Key::Tab, Key::Control],
        ] {
            assert_eq!(
                release_with(&bad, |_| {
                    called.set(100);
                    0
                }),
                0
            );
        }
        assert_eq!(called.get(), 1);
    }
}
