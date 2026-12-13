use crate::error::{PlatformError, PlatformResult};
use crate::traits::HotkeyService;

#[derive(Clone, Debug, Default)]
pub struct InMemoryHotkey {
    registered: Option<String>,
    activations: usize,
}

impl InMemoryHotkey {
    pub fn activate(&mut self) {
        if self.registered.is_some() {
            self.activations += 1;
        }
    }

    pub fn set_activations(&mut self, activations: usize) {
        self.activations = activations;
    }
}

impl HotkeyService for InMemoryHotkey {
    fn register(&mut self, chord: &str) -> PlatformResult<()> {
        if chord.trim().is_empty() {
            return Err(PlatformError::message("hotkey must not be empty"));
        }
        self.registered = Some(chord.to_owned());
        Ok(())
    }

    fn unregister(&mut self) -> PlatformResult<()> {
        self.registered = None;
        Ok(())
    }

    fn registered(&self) -> Option<&str> {
        self.registered.as_deref()
    }

    fn poll_activation(&mut self) -> bool {
        if self.activations > 0 {
            self.activations -= 1;
            true
        } else {
            false
        }
    }

    fn backend_name(&self) -> &'static str {
        "in-memory"
    }
}

#[derive(Clone, Debug, Default)]
pub struct UnsupportedHotkey {
    registered: Option<String>,
}

impl HotkeyService for UnsupportedHotkey {
    fn register(&mut self, _chord: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("global hotkeys"))
    }

    fn unregister(&mut self) -> PlatformResult<()> {
        Ok(())
    }

    fn registered(&self) -> Option<&str> {
        self.registered.as_deref()
    }

    fn poll_activation(&mut self) -> bool {
        false
    }

    fn backend_name(&self) -> &'static str {
        "unsupported"
    }
}

/// Native global hotkey adapter.
///
/// macOS uses Carbon `RegisterEventHotKey`; Windows uses `RegisterHotKey`.
/// Other platforms report [`PlatformError::Unsupported`].
#[derive(Clone, Debug, Default)]
pub struct NativeHotkey {
    registered: Option<String>,
    registration: Registration,
}

impl NativeHotkey {
    pub fn new() -> Self {
        Self::default()
    }
}

impl HotkeyService for NativeHotkey {
    fn register(&mut self, chord: &str) -> PlatformResult<()> {
        let parsed = ParsedChord::parse(chord)
            .ok_or_else(|| PlatformError::message(format!("invalid hotkey {chord:?}")))?;
        if self.registered.is_some() {
            self.unregister()?;
        }

        #[cfg(windows)]
        {
            let ok = unsafe {
                RegisterHotKey(
                    std::ptr::null_mut(),
                    HOTKEY_ID,
                    parsed.windows_modifiers(),
                    parsed.windows_vk()?,
                )
            };
            if ok == 0 {
                return Err(PlatformError::Conflict(format!(
                    "{chord} is already registered by another application"
                )));
            }
            self.registration = Registration::Windows;
        }

        #[cfg(target_os = "macos")]
        {
            self.registration = register_carbon(&parsed)?;
        }

        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = parsed;
            Err(PlatformError::Unsupported("global hotkeys"))
        }

        #[cfg(any(windows, target_os = "macos"))]
        {
            self.registered = Some(chord.to_owned());
            Ok(())
        }
    }

    fn unregister(&mut self) -> PlatformResult<()> {
        if self.registered.take().is_none() {
            return Ok(());
        }
        let registration = std::mem::take(&mut self.registration);
        registration.unregister()
    }

    fn registered(&self) -> Option<&str> {
        self.registered.as_deref()
    }

    fn poll_activation(&mut self) -> bool {
        #[cfg(target_os = "macos")]
        {
            return MAC_ACTIVATION.swap(false, std::sync::atomic::Ordering::AcqRel);
        }
        #[cfg(windows)]
        {
            unsafe {
                let mut message = MSG::default();
                PeekMessageW(
                    &mut message,
                    std::ptr::null_mut(),
                    WM_HOTKEY,
                    WM_HOTKEY,
                    PM_REMOVE,
                ) != 0
            }
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            false
        }
    }

    fn backend_name(&self) -> &'static str {
        #[cfg(target_os = "macos")]
        {
            "carbon"
        }
        #[cfg(windows)]
        {
            "win32"
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            "unsupported"
        }
    }
}

impl Drop for NativeHotkey {
    fn drop(&mut self) {
        let _ = self.unregister();
    }
}

#[derive(Clone, Debug, Default)]
enum Registration {
    #[default]
    None,
    #[cfg(windows)]
    Windows,
    #[cfg(target_os = "macos")]
    Carbon(CarbonHotkey),
}

impl Registration {
    fn unregister(self) -> PlatformResult<()> {
        match self {
            Self::None => Ok(()),
            #[cfg(windows)]
            Self::Windows => {
                unsafe {
                    UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
                }
                Ok(())
            }
            #[cfg(target_os = "macos")]
            Self::Carbon(hotkey) => {
                let status = unsafe { UnregisterEventHotKey(hotkey.reference) };
                if status == 0 {
                    Ok(())
                } else {
                    Err(PlatformError::message(format!(
                        "Carbon hotkey unregister failed ({status})"
                    )))
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ParsedChord {
    ctrl: bool,
    alt: bool,
    shift: bool,
    cmd: bool,
    key: Key,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Key {
    Space,
    Enter,
    Escape,
    Tab,
    Up,
    Down,
    PageUp,
    PageDown,
    Char(char),
    #[default]
    SpaceAlias,
}

impl ParsedChord {
    fn parse(raw: &str) -> Option<Self> {
        let mut parsed = Self::default();
        let mut key = None;
        for part in raw
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => parsed.ctrl = true,
                "alt" | "option" | "opt" => parsed.alt = true,
                "shift" => parsed.shift = true,
                "cmd" | "command" | "meta" | "super" | "win" => parsed.cmd = true,
                other => {
                    if key.is_some() {
                        return None;
                    }
                    key = Some(match other {
                        "space" | "spacebar" => Key::Space,
                        "enter" | "return" => Key::Enter,
                        "escape" | "esc" => Key::Escape,
                        "tab" => Key::Tab,
                        "up" | "arrowup" => Key::Up,
                        "down" | "arrowdown" => Key::Down,
                        "pageup" => Key::PageUp,
                        "pagedown" => Key::PageDown,
                        value if value.chars().count() == 1 => Key::Char(value.chars().next()?),
                        _ => return None,
                    });
                }
            }
        }
        parsed.key = key?;
        Some(parsed)
    }

    #[cfg(windows)]
    fn windows_modifiers(self) -> u32 {
        let mut modifiers = 0;
        if self.alt {
            modifiers |= 0x0001;
        }
        if self.ctrl {
            modifiers |= 0x0002;
        }
        if self.shift {
            modifiers |= 0x0004;
        }
        if self.cmd {
            modifiers |= 0x0008;
        }
        modifiers
    }

    #[cfg(windows)]
    fn windows_vk(self) -> PlatformResult<u32> {
        Ok(match self.key {
            Key::Space | Key::SpaceAlias => 0x20,
            Key::Enter => 0x0D,
            Key::Escape => 0x1B,
            Key::Tab => 0x09,
            Key::Up => 0x26,
            Key::Down => 0x28,
            Key::PageUp => 0x21,
            Key::PageDown => 0x22,
            Key::Char(ch) if ch.is_ascii_alphanumeric() => ch.to_ascii_uppercase() as u32,
            Key::Char(_) => return Err(PlatformError::Unsupported("that hotkey key")),
        })
    }

    #[cfg(target_os = "macos")]
    fn carbon_modifiers(self) -> u32 {
        let mut modifiers = 0;
        if self.cmd {
            modifiers |= 0x0100;
        }
        if self.shift {
            modifiers |= 0x0200;
        }
        if self.alt {
            modifiers |= 0x0800;
        }
        if self.ctrl {
            modifiers |= 0x1000;
        }
        modifiers
    }

    #[cfg(target_os = "macos")]
    fn carbon_keycode(self) -> PlatformResult<u32> {
        Ok(match self.key {
            Key::Space | Key::SpaceAlias => 49,
            Key::Enter => 36,
            Key::Escape => 53,
            Key::Tab => 48,
            Key::Up => 126,
            Key::Down => 125,
            Key::PageUp => 116,
            Key::PageDown => 121,
            Key::Char(ch) if ch.is_ascii_alphanumeric() => {
                carbon_keycode(ch).ok_or_else(|| PlatformError::Unsupported("that hotkey key"))?
            }
            Key::Char(_) => return Err(PlatformError::Unsupported("that hotkey key")),
        })
    }
}

#[cfg(windows)]
const HOTKEY_ID: i32 = 0x4c58;
#[cfg(windows)]
const WM_HOTKEY: u32 = 0x0312;
#[cfg(windows)]
const PM_REMOVE: u32 = 0x0001;

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
#[allow(dead_code)]
struct POINT {
    x: i32,
    y: i32,
}

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
#[allow(dead_code)]
struct MSG {
    hwnd: *mut std::ffi::c_void,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    point: POINT,
    private: u32,
}

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterHotKey(window: *mut std::ffi::c_void, id: i32, modifiers: u32, vk: u32) -> i32;
    fn UnregisterHotKey(window: *mut std::ffi::c_void, id: i32) -> i32;
    fn PeekMessageW(
        message: *mut MSG,
        window: *mut std::ffi::c_void,
        min: u32,
        max: u32,
        remove: u32,
    ) -> i32;
}

#[cfg(target_os = "macos")]
static MAC_ACTIVATION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug)]
struct CarbonHotkey {
    reference: *mut std::ffi::c_void,
}

#[cfg(target_os = "macos")]
unsafe impl Send for CarbonHotkey {}
#[cfg(target_os = "macos")]
unsafe impl Sync for CarbonHotkey {}

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct EventHotKeyID {
    signature: u32,
    id: u32,
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[cfg(target_os = "macos")]
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut std::ffi::c_void;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        hotkey_id: EventHotKeyID,
        target: *mut std::ffi::c_void,
        options: u32,
        out: *mut *mut std::ffi::c_void,
    ) -> i32;
    fn UnregisterEventHotKey(reference: *mut std::ffi::c_void) -> i32;
    fn InstallEventHandler(
        target: *mut std::ffi::c_void,
        handler: extern "C" fn(
            *mut std::ffi::c_void,
            *mut std::ffi::c_void,
            *mut std::ffi::c_void,
        ) -> i32,
        count: usize,
        specs: *const EventTypeSpec,
        user_data: *mut std::ffi::c_void,
        out_ref: *mut *mut std::ffi::c_void,
    ) -> i32;
}

#[cfg(target_os = "macos")]
extern "C" fn carbon_handler(
    _call: *mut std::ffi::c_void,
    _event: *mut std::ffi::c_void,
    _user_data: *mut std::ffi::c_void,
) -> i32 {
    MAC_ACTIVATION.store(true, std::sync::atomic::Ordering::Release);
    0
}

#[cfg(target_os = "macos")]
fn register_carbon(parsed: &ParsedChord) -> PlatformResult<Registration> {
    const K_EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
    const K_EVENT_HOT_KEY_PRESSED: u32 = 5;
    let specs = EventTypeSpec {
        event_class: K_EVENT_CLASS_KEYBOARD,
        event_kind: K_EVENT_HOT_KEY_PRESSED,
    };
    let mut handler_ref = std::ptr::null_mut();
    let status = unsafe {
        InstallEventHandler(
            GetApplicationEventTarget(),
            carbon_handler,
            1,
            &specs,
            std::ptr::null_mut(),
            &mut handler_ref,
        )
    };
    if status != 0 {
        return Err(PlatformError::message(format!(
            "Carbon event handler install failed ({status})"
        )));
    }
    let id = EventHotKeyID {
        signature: u32::from_be_bytes(*b"LMNX"),
        id: 1,
    };
    let mut reference = std::ptr::null_mut();
    let status = unsafe {
        RegisterEventHotKey(
            parsed.carbon_keycode()?,
            parsed.carbon_modifiers(),
            id,
            GetApplicationEventTarget(),
            0,
            &mut reference,
        )
    };
    if status == -9878 {
        return Err(PlatformError::Conflict(
            "the hotkey is already registered".to_owned(),
        ));
    }
    if status != 0 || reference.is_null() {
        return Err(PlatformError::message(format!(
            "Carbon hotkey registration failed ({status})"
        )));
    }
    Ok(Registration::Carbon(CarbonHotkey { reference }))
}

#[cfg(target_os = "macos")]
fn carbon_keycode(ch: char) -> Option<u32> {
    const LETTERS: [(char, u32); 27] = [
        ('a', 0),
        ('s', 1),
        ('d', 2),
        ('f', 3),
        ('h', 4),
        ('g', 5),
        ('z', 6),
        ('x', 7),
        ('c', 8),
        ('v', 9),
        ('b', 11),
        ('q', 12),
        ('w', 13),
        ('e', 14),
        ('r', 15),
        ('y', 16),
        ('t', 17),
        ('1', 18),
        ('2', 19),
        ('3', 20),
        ('4', 21),
        ('6', 22),
        ('5', 23),
        ('9', 25),
        ('7', 26),
        ('8', 28),
        ('0', 29),
    ];
    LETTERS
        .iter()
        .find(|(letter, _)| letter.eq_ignore_ascii_case(&ch))
        .map(|(_, code)| *code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_hotkey_registers_and_reports_activation() {
        let mut hotkey = InMemoryHotkey::default();
        hotkey.register("alt+space").unwrap();
        assert_eq!(hotkey.registered(), Some("alt+space"));
        hotkey.activate();
        assert!(hotkey.poll_activation());
        assert!(!hotkey.poll_activation());
        hotkey.unregister().unwrap();
        assert_eq!(hotkey.registered(), None);
    }

    #[test]
    fn chord_parser_rejects_ambiguous_keys() {
        assert!(ParsedChord::parse("alt+space").is_some());
        assert!(ParsedChord::parse("alt+space+enter").is_none());
        assert!(ParsedChord::parse("hyper+space").is_none());
    }
}
